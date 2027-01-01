//! Opt-in, bit-exact guest-CPU micro-optimizations (retail `1.0.2.1`), ported from
//! `recompdev/tequila` (`apps/larp/src/title_opt.rs`, GPL-3.0-or-later) and adapted to
//! PocketVIn's cross-platform `pengvin_loader::detour` layer with explicit `extern "win64"` ABI
//! so both Linux (Steam Deck) and Windows (ROG Ally Z1 Extreme) share one implementation.
//!
//! Both levers are strictly opt-in (`POCKETVIN_TITLE_OPT=1` or individual flags) and remain OFF
//! under default `POCKETVIN_PROFILE=auto` and handheld bundles until hardware-measured:
//!
//! 1. **`div4_patch`** (`POCKETVIN_TITLE_OPT_DIV4=1`): replaces the constant `div rcx` (divisor 4,
//!    proven by surrounding windows, helper `+0x4d9f3c0`, and `table[0x26] == 32`) with `shr eax, 2`.
//! 2. **`fast_scan_4da9ec0`** (`POCKETVIN_TITLE_OPT_FAST_SCAN=1`): replaces the two scalar qword
//!    scan loops over `[0xdb40..0x12180)` with an AVX2 128-byte `vptest` sparse scan preserving
//!    exact callback order and slot zeroing.
//!
//! Zero RVA overlap with `spin_fixes.rs` (`+0x4B40`, `+0x4D9_DA60`, `+0x3_1E30`) or `hooks/bvh.rs`
//! (`+0x248_2C70`). Every site checks image bounds and exact retail bytes before writing.

use std::sync::atomic::{AtomicUsize, Ordering};

const SCAN_4DA9EC0_RVA: usize = 0x04da_9ec0;
const SCAN_4DA9EC0_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];
/// Exact full 129-byte body of retail `0x4da9ec0..0x4da9f41`.
const SCAN_4DA9EC0_FULL_BODY: [u8; 129] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0xE8, 0x42, 0x0B, 0x0E, 0x00, 0xBF, 0x40,
    0xDB, 0x00, 0x00, 0x66, 0x66, 0x66, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x48, 0x8B, 0x14, 0x3E, 0x48, 0x85, 0xD2, 0x75, 0x0F, 0x48, 0x83, 0xC7, 0x08, 0x48, 0x81, 0xFF,
    0x00, 0xE8, 0x00, 0x00, 0x75, 0xEA, 0xEB, 0x12, 0x48, 0x89, 0xF1, 0xE8, 0x50, 0x00, 0x00, 0x00,
    0x48, 0xC7, 0x04, 0x3E, 0x00, 0x00, 0x00, 0x00, 0xEB, 0xDF, 0xBF, 0x00, 0xE8, 0x00, 0x00, 0x90,
    0x48, 0x8B, 0x14, 0x3E, 0x48, 0x85, 0xD2, 0x75, 0x0F, 0x48, 0x83, 0xC7, 0x08, 0x48, 0x81, 0xFF,
    0x80, 0x21, 0x01, 0x00, 0x75, 0xEA, 0xEB, 0x12, 0x48, 0x89, 0xF1, 0xE8, 0x20, 0x00, 0x00, 0x00,
    0x48, 0xC7, 0x04, 0x3E, 0x00, 0x00, 0x00, 0x00, 0xEB, 0xDF, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E,
    0xC3,
];
const SCAN_4DA9EC0_SETUP_RVA: usize = 0x04e8_aa10;
const SCAN_4DA9EC0_CB_RVA: usize = 0x04da_9f50;
static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SCAN_4DA9EC0: AtomicUsize = AtomicUsize::new(0);

const DIV4_CL_RVA: usize = 0x04d9_f28e;
const DIV4_CL_BYTES: [u8; 2] = [0xB1, 0x27];
const DIV4_HELPER_RVA: usize = 0x04d9_f3c0;
const DIV4_HELPER_4D9F3C0: [u8; 23] = [
    0x84, 0xC9, 0x7E, 0x10, 0xFE, 0xC9, 0x48, 0x8D, 0x15, 0xEB, 0xE1, 0x44, 0x01,
    0x0F, 0xB6, 0xC1, 0x8B, 0x04, 0x82, 0xC3, 0x31, 0xC0, 0xC3,
];
const DIV4_PRE_DIV_RVA: usize = 0x04d9_f2da;
const DIV4_PRE_DIV_WINDOW: [u8; 30] = [
    0x4C, 0x89, 0xF0, 0x31, 0xD2, 0xC1, 0xE9, 0x03,
    0x4C, 0x89, 0x44, 0x24, 0x20,
    0xC7, 0x44, 0x24, 0x28, 0x88, 0x16, 0x00, 0x00,
    0x48, 0xC7, 0x44, 0x24, 0x30, 0x00, 0x00, 0x00, 0x00,
];
const DIV4_POST_DIV_RVA: usize = 0x04d9_f2fb;
const DIV4_POST_DIV_WINDOW: [u8; 26] = [
    0x48, 0xB9, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
    0x89, 0x44, 0x24, 0x38,
    0x48, 0x8B, 0x05, 0xB0, 0xE7, 0x07, 0x05,
    0x48, 0x89, 0x4C, 0x24, 0x3C,
];
const DIV4_TABLE_ENTRY_RVA: usize = 0x061e_d5b8 + 0x26 * 4;
const DIV4_SITES: [(usize, &[u8], &[u8]); 4] = [
    (0x04d9_f2c9, &[0xE8, 0xF2, 0x00, 0x00, 0x00], &[0x0F, 0x1F, 0x44, 0x00, 0x00]), // call 0x4d9f3c0 -> nop5
    (0x04d9_f2ce, &[0x89, 0xC1], &[0x66, 0x90]),                                     // mov ecx, eax -> nop2
    (0x04d9_f2df, &[0xC1, 0xE9, 0x03], &[0x0F, 0x1F, 0x00]),                         // shr ecx, 3 -> nop3
    (0x04d9_f2f8, &[0x48, 0xF7, 0xF1], &[0xC1, 0xE8, 0x02]),                         // div rcx -> shr eax, 2
];

/// # Safety
/// The caller promises `base..base + size` is the mapped retail title image.
unsafe fn holds(base: usize, size: usize, rva: usize, expected: &[u8]) -> bool {
    let Some(end) = rva.checked_add(expected.len()) else {
        return false;
    };
    if end > size {
        return false;
    }
    // SAFETY: bounds checked against the mapped image span.
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) == expected }
}

/// # Safety
/// The caller promises `base..base + size` is the mapped retail title image and no title thread
/// runs yet.
pub unsafe fn install(base: usize, size: usize) {
    let div4 = pengvin_apu::title_opt_div4_enabled();
    let fast_scan = pengvin_apu::title_opt_fast_scan_enabled();
    if !div4 && !fast_scan {
        return;
    }
    TITLE_BASE.store(base, Ordering::Release);
    if div4 {
        // SAFETY: forwarded from caller.
        unsafe { install_div4_patch(base, size) };
    }
    if fast_scan {
        // SAFETY: forwarded from caller.
        unsafe { install_fast_scan_4da9ec0(base, size) };
    }
}

/// # Safety
/// As [`install`].
unsafe fn install_div4_patch(base: usize, size: usize) {
    let table_end = DIV4_TABLE_ENTRY_RVA.saturating_add(4);
    let ok = unsafe {
        table_end <= size
            && holds(base, size, DIV4_CL_RVA, &DIV4_CL_BYTES)
            && holds(base, size, DIV4_PRE_DIV_RVA, &DIV4_PRE_DIV_WINDOW)
            && holds(base, size, DIV4_POST_DIV_RVA, &DIV4_POST_DIV_WINDOW)
            && holds(base, size, DIV4_HELPER_RVA, &DIV4_HELPER_4D9F3C0)
            && ((base + DIV4_TABLE_ENTRY_RVA) as *const u32).read_unaligned() == 32
            && DIV4_SITES.iter().all(|&(rva, old, _)| holds(base, size, rva, old))
    };
    if !ok {
        tracing::warn!("title_opt: div4 patch skipped (bounds/context/helper/table/byte mismatch)");
        return;
    }
    let mut applied = 0usize;
    for &(rva, old, new) in &DIV4_SITES {
        // SAFETY: verified whole instructions of the retail image; no title thread runs yet.
        if let Err(err) = unsafe { pengvin_loader::detour::patch(base + rva, old, new) } {
            tracing::warn!(rva = format_args!("{rva:#x}"), error = %err, "title_opt: div4 patch failed; rolling back");
            for &(rb_rva, rb_old, rb_new) in DIV4_SITES[..applied].iter().rev() {
                // SAFETY: restoring the exact verified bytes written above.
                let _ = unsafe { pengvin_loader::detour::patch(base + rb_rva, rb_new, rb_old) };
            }
            return;
        }
        applied += 1;
    }
    tracing::info!("title_opt: 0x4d9f2f8 div-by-4 patched to shr eax, 2 (POCKETVIN_TITLE_OPT_DIV4=1)");
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn scan_sparse_qwords_avx2(gctx: *mut u8, cb: unsafe extern "win64" fn(*mut u8, usize)) {
    use std::arch::x86_64::*;
    // Exact byte range `[0xdb40 .. 0x12180)` = 17,984 bytes = 2,248 qwords (140 * 128 + 64).
    let mut ptr = unsafe { gctx.add(0xdb40) as *mut usize };
    let end128 = unsafe { gctx.add(0xdb40 + 140 * 128) as *mut usize };
    while ptr < end128 {
        let v0 = unsafe { _mm256_loadu_si256(ptr as *const __m256i) };
        let v1 = unsafe { _mm256_loadu_si256(ptr.add(4) as *const __m256i) };
        let v2 = unsafe { _mm256_loadu_si256(ptr.add(8) as *const __m256i) };
        let v3 = unsafe { _mm256_loadu_si256(ptr.add(12) as *const __m256i) };
        let any = _mm256_or_si256(_mm256_or_si256(v0, v1), _mm256_or_si256(v2, v3));
        if _mm256_testz_si256(any, any) == 0 {
            for k in 0..16usize {
                let slot = unsafe { ptr.add(k) };
                let val = unsafe { slot.read_unaligned() };
                if val != 0 {
                    unsafe {
                        cb(gctx, val);
                        slot.write_unaligned(0);
                    }
                }
            }
        }
        ptr = unsafe { ptr.add(16) };
    }
    let v0 = unsafe { _mm256_loadu_si256(ptr as *const __m256i) };
    let v1 = unsafe { _mm256_loadu_si256(ptr.add(4) as *const __m256i) };
    let any = _mm256_or_si256(v0, v1);
    if _mm256_testz_si256(any, any) == 0 {
        for k in 0..8usize {
            let slot = unsafe { ptr.add(k) };
            let val = unsafe { slot.read_unaligned() };
            if val != 0 {
                unsafe {
                    cb(gctx, val);
                    slot.write_unaligned(0);
                }
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
unsafe extern "win64" fn hook_scan_4da9ec0(gctx: *mut u8) {
    let base = TITLE_BASE.load(Ordering::Acquire);
    // SAFETY: verified retail function addresses with win64 ABI on both Linux and Windows.
    let setup: unsafe extern "win64" fn(*mut u8) = unsafe { std::mem::transmute(base + SCAN_4DA9EC0_SETUP_RVA) };
    let cb: unsafe extern "win64" fn(*mut u8, usize) = unsafe { std::mem::transmute(base + SCAN_4DA9EC0_CB_RVA) };
    // SAFETY: the guest's context; AVX2 was verified at install time.
    unsafe {
        setup(gctx);
        scan_sparse_qwords_avx2(gctx, cb);
    }
}

/// # Safety
/// As [`install`].
#[cfg(target_arch = "x86_64")]
unsafe fn install_fast_scan_4da9ec0(base: usize, size: usize) {
    if !std::arch::is_x86_feature_detected!("avx2") {
        tracing::warn!("title_opt: 0x4da9ec0 AVX2 scan skipped (no AVX2)");
        return;
    }
    let ok = unsafe {
        SCAN_4DA9EC0_SETUP_RVA < size
            && SCAN_4DA9EC0_CB_RVA < size
            && holds(base, size, SCAN_4DA9EC0_RVA, &SCAN_4DA9EC0_FULL_BODY)
    };
    if !ok {
        tracing::warn!("title_opt: 0x4da9ec0 AVX2 scan skipped (bounds or 129-byte body mismatch)");
        return;
    }
    // SAFETY: verified prologue of whole instructions without RIP-relative operands or branches;
    // hook uses explicit `extern "win64"` ABI on both Linux and Windows.
    match unsafe {
        pengvin_loader::detour::detour(
            base + SCAN_4DA9EC0_RVA,
            &SCAN_4DA9EC0_PROLOGUE,
            &[],
            hook_scan_4da9ec0 as *const () as usize,
            &ORIG_SCAN_4DA9EC0,
        )
    } {
        Ok(()) => tracing::info!(
            target = format_args!("{SCAN_4DA9EC0_RVA:#x}"),
            "title_opt: AVX2 128B vptest sparse scan installed (POCKETVIN_TITLE_OPT_FAST_SCAN=1)"
        ),
        Err(err) => tracing::warn!(error = %err, "title_opt: 0x4da9ec0 AVX2 scan skipped"),
    }
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn install_fast_scan_4da9ec0(_base: usize, _size: usize) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn div4_sites_are_equal_length_and_disjoint() {
        let mut ranges: Vec<(usize, usize)> = DIV4_SITES
            .iter()
            .map(|&(rva, old, new)| {
                assert_eq!(old.len(), new.len(), "{rva:#x}");
                assert!(!old.is_empty());
                (rva, rva + old.len())
            })
            .collect();
        ranges.sort_unstable();
        for pair in ranges.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "overlapping div4 sites: {pair:?}");
        }
    }

    #[test]
    fn defaults_stay_off() {
        assert!(!pengvin_apu::title_opt_enabled());
        assert!(!pengvin_apu::title_opt_div4_enabled());
        assert!(!pengvin_apu::title_opt_fast_scan_enabled());
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn avx2_sparse_scan_matches_scalar_order_and_zeroing() {
        if !std::arch::is_x86_feature_detected!("avx2") {
            return;
        }
        use std::sync::Mutex;
        static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        unsafe extern "win64" fn record(_gctx: *mut u8, val: usize) {
            SEEN.lock().unwrap().push(val);
        }

        let mut buf_avx = vec![0u8; 0x12200];
        let mut buf_ref = vec![0u8; 0x12200];
        let marks: &[(usize, usize)] = &[
            (0xdb40, 11),
            (0xdb48, 22),
            (0xe7f8, 33),
            (0xe800, 44),
            (0xdb40 + 140 * 128 - 8, 55),
            (0xdb40 + 140 * 128, 66),
            (0x12178, 77),
            // Sentinel just past the scanned range must stay untouched.
            (0x12180, 99),
        ];
        for &(off, val) in marks {
            buf_avx[off..off + 8].copy_from_slice(&val.to_le_bytes());
            buf_ref[off..off + 8].copy_from_slice(&val.to_le_bytes());
        }

        let mut expected = Vec::new();
        for off in (0xdb40..0x12180).step_by(8) {
            let val = usize::from_le_bytes(buf_ref[off..off + 8].try_into().unwrap());
            if val != 0 {
                expected.push(val);
                buf_ref[off..off + 8].fill(0);
            }
        }

        SEEN.lock().unwrap().clear();
        // SAFETY: `buf_avx` spans past `0x12180`, and AVX2 was checked above.
        unsafe { scan_sparse_qwords_avx2(buf_avx.as_mut_ptr(), record) };
        let got = SEEN.lock().unwrap().clone();
        assert_eq!(got, expected);
        assert_eq!(buf_avx, buf_ref);
        assert_eq!(usize::from_le_bytes(buf_avx[0x12180..0x12188].try_into().unwrap()), 99);
    }
}
