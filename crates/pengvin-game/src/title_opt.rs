//! Opt-in, bit-exact guest-CPU micro-optimizations (retail `1.0.2.1`), ported from
//! `recompdev/tequila` (`apps/larp/src/title_opt.rs`, GPL-3.0-or-later) and adapted to
//! PocketVIn's cross-platform `pengvin_loader::detour` layer with explicit `extern "win64"` ABI
//! so both Linux (Steam Deck) and Windows (ROG Ally Z1 Extreme) share one implementation.
//!
//! All five levers are strictly opt-in (`POCKETVIN_TITLE_OPT=1` or individual flags) and remain OFF
//! under default `POCKETVIN_PROFILE=auto` and handheld bundles until hardware-measured:
//!
//! 1. **`div4_patch`** (`POCKETVIN_TITLE_OPT_DIV4=1`): replaces the constant `div rcx` (divisor 4,
//!    proven by surrounding windows, helper `+0x4d9f3c0`, and `table[0x26] == 32`) with `shr eax, 2`.
//! 2. **`fast_scan_4da9ec0`** (`POCKETVIN_TITLE_OPT_FAST_SCAN=1`): replaces the two scalar qword
//!    scan loops over `[0xdb40..0x12180)` with an AVX2 128-byte `vptest` sparse scan preserving
//!    exact callback order and slot zeroing.
//! 3. **`cas_to_lock_add`** (`POCKETVIN_TITLE_OPT_CAS_ADD=1`): transactionally replaces all 44
//!    verified `[gfxContext + 0x12198]` `lock cmpxchg` retry loops with `lock add` (12 sites where
//!    all four outputs are locally dead) or `lock xadd` (31 full-preservation + 1 `XaddNoCmp` site),
//!    guarded by full-image `.pdata`/unwind/branch interior-target proof and rollback.
//! 4. **`pso_cache`** (`POCKETVIN_TITLE_OPT_PSO_CACHE=1`, parity check `POCKETVIN_TITLE_OPT_PSO_VERIFY=1`):
//!    per-thread content-keyed 128x2 L1 cache over `+0xb5a5d0` with teardown generation tracking on
//!    the 6-byte function entry at `+0x2482c70` (`extern "win64"`). Distinct from `hooks/bvh.rs`,
//!    which hooks only the internal call at `+0x248_3991` inside `+0x248_2C70`.
//! 5. **`rt_collector_prefetch`** (`POCKETVIN_TITLE_OPT_RT_PREFETCH=1`): bounded 4-record
//!    `prefetcht0` lookahead in the serial RT scene collector at `+0x3262703` (bit-exact hint).
//! 6. **`stale_job`** (`POCKETVIN_TITLE_OPT_STALE_JOB=1`): skips queued worker jobs (`+0x27EFAC`)
//!    whose object vtable pointer lies outside `.rdata`, preventing `+0x27EFBE` crashes; coexists
//!    with `spin_fixes.rs` (`+0x4B40` entry untouched / jump-friendly).
//! 7. **`script_rate`** (`POCKETVIN_TITLE_OPT_SCRIPT_RATE=1`): caps the FPS returned to scripts
//!    (`+0x3E87E6E` -> `+0x3EAF5D0`) at `60` without altering actual rendering FPS.
//!
//! Intentionally NOT ported: `priority_scan` (`+0x4d9_d9f0..+0x4d9_daa1` overlaps
//! `spin_fixes.rs::MPMC_POP_AT` at `+0x4D9_DA60`) and `fast_tanf` (not bit-exact).
//!
//! Zero byte overlap with `spin_fixes.rs` (`+0x4B40`, `+0x4D9_DA60`, `+0x3_1E30`) or `hooks/bvh.rs`
//! (`+0x248_3991` call site). Every site checks image bounds and exact retail bytes before writing.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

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
pub unsafe fn install(base: usize, size: usize, info: &pengvin_pe::ImageInfo) {
    let div4 = pengvin_apu::title_opt_div4_enabled();
    let fast_scan = pengvin_apu::title_opt_fast_scan_enabled();
    let cas_add = pengvin_apu::title_opt_cas_add_enabled();
    let pso_cache = pengvin_apu::title_opt_pso_cache_enabled();
    let rt_prefetch = pengvin_apu::title_opt_rt_prefetch_enabled();
    let stale_job = pengvin_apu::title_opt_stale_job_enabled();
    let script_rate = pengvin_apu::title_opt_script_rate_enabled();
    if !div4 && !fast_scan && !cas_add && !pso_cache && !rt_prefetch && !stale_job && !script_rate {
        return;
    }
    TITLE_BASE.store(base, Ordering::Release);
    if pso_cache {
        PSO_CACHE_VERIFY.store(pengvin_apu::title_opt_pso_verify_enabled(), Ordering::Release);
        // SAFETY: forwarded from caller.
        unsafe { install_pso_cache(base, size) };
    }
    if div4 {
        // SAFETY: forwarded from caller.
        unsafe { install_div4_patch(base, size) };
    }
    if fast_scan {
        // SAFETY: forwarded from caller.
        unsafe { install_fast_scan_4da9ec0(base, size) };
    }
    if cas_add {
        // SAFETY: forwarded from caller.
        unsafe { install_cas_to_lock_add(base, size, info) };
    }
    if rt_prefetch {
        // SAFETY: forwarded from caller.
        unsafe { rt_collector::install(base, size, info) };
    }
    if stale_job {
        // SAFETY: forwarded from caller.
        unsafe { stale_job::install(base, size, info) };
    }
    if script_rate {
        // SAFETY: forwarded from caller.
        unsafe { script_rate::install(base, size) };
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


// ---------------------------------------------------------------------------
// Content-keyed lock-free PSO L1 cache (`0xb5a5d0` + teardown `0x2482c70`)
// ---------------------------------------------------------------------------

const PSO_LOOKUP_RVA: usize = 0x00b5_a5d0;
/// `push r15; push r14; push r13` (6 bytes, 0 RIP-relative operands).
const PSO_LOOKUP_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];

const PSO_TEARDOWN_RVA: usize = 0x0248_2c70;
/// `push r14; push rsi; push rdi; push rbp; push rbx` (6 bytes, 0 RIP-relative operands).
/// Entry-only detour; distinct from `hooks/bvh.rs`'s `teardown_call` at `+0x248_3991`.
const PSO_TEARDOWN_PROLOGUE: [u8; 6] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53];

/// Global PSO hash table capacity (`u32`) and entries pointer (`usize`).
const PSO_TABLE_CAP_RVA: usize = 0x075d_5ad8;
const PSO_TABLE_PTR_RVA: usize = 0x075d_5ae0;
/// Inline pointer arrays for Blend (`u16`), Depth-Stencil (`u16`), and Rasterizer (`u8`) states.
const BLEND_TBL_RVA: usize = 0x075a_7ee0;
const DS_TBL_RVA: usize = 0x075a_58d0;
const RS_TBL_RVA: usize = 0x075a_5080;
/// Global fallback Depth-Stencil `u16` slot read when `desc[0x1f] == 0`.
const DS_FALLBACK_RVA: usize = 0x09dd_6f40;

/// State-table slot capacities proven from disposal loops `0x2475ac0`, `0x2475b00`, `0x2475b40`.
const BLEND_TBL_CAP: usize = 512;
const DS_TBL_CAP: usize = 270;
const RS_TBL_CAP: usize = 78;

const PSO_SETS: usize = 128;
const PSO_GEN_MASK: u64 = (1u64 << 40) - 1;

static ORIG_PSO_LOOKUP: AtomicUsize = AtomicUsize::new(0);
static ORIG_PSO_TEARDOWN: AtomicUsize = AtomicUsize::new(0);
static PSO_GEN: AtomicU64 = AtomicU64::new(1);
static TABLE_WAS_NONEMPTY: AtomicBool = AtomicBool::new(false);
static PSO_CACHE_VERIFY: AtomicBool = AtomicBool::new(false);
static PSO_PARITY_OK: AtomicU64 = AtomicU64::new(0);
static PSO_PARITY_MISMATCH: AtomicU64 = AtomicU64::new(0);

#[inline(always)]
fn bump_pso_gen(counter: &AtomicU64) -> u64 {
    let mut cur = counter.load(Ordering::Acquire);
    loop {
        let mut next = cur.wrapping_add(1) & PSO_GEN_MASK;
        if next == 0 {
            next = 1;
        }
        match counter.compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return next,
            Err(actual) => cur = actual,
        }
    }
}

#[inline(always)]
fn load_pso_gen(counter: &AtomicU64) -> u64 {
    let g = counter.load(Ordering::Acquire) & PSO_GEN_MASK;
    if g == 0 { 1 } else { g }
}

/// 64-byte cache-line-aligned content-keyed PSO cache entry.
#[repr(C, align(64))]
#[derive(Clone, Copy, Default)]
struct PsoEntry {
    prog_hash: u64,   // *(u64*)(prog + 0x68)
    blend_hash: u64,  // *(u64*)(BLEND_TBL[u16@(desc+0x10)] + 8)
    ds_hash: u64,     // *(u64*)(DS_TBL[eff_ds_u16] + 8)
    rs_hash: u64,     // *(u64*)(RS_TBL[u8@(desc+0x14)] + 8)
    tail_hi: u64,     // *(u64*)(desc + 0x18) [bytes 0x18..0x20, incl. 0x1f DSVFormat]
    tail_lo_gen: u64, // low 24b = (desc[0x15]&0x7f)|(desc[0x16]<<8)|(desc[0x17]<<16); high 40b = pso_gen
    pso: usize,
    _pad: usize,
}

const _: () = {
    assert!(std::mem::size_of::<PsoEntry>() == 64);
    assert!(std::mem::align_of::<PsoEntry>() == 64);
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct PsoKey {
    prog_hash: u64,
    blend_hash: u64,
    ds_hash: u64,
    rs_hash: u64,
    tail_hi: u64,
    tail_lo_gen: u64,
}

impl PsoKey {
    #[inline(always)]
    fn set_index(&self) -> usize {
        let mut h = self.prog_hash
            ^ self.blend_hash.wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ self.ds_hash.wrapping_mul(0xbf58_476d_1ce4_e5b9)
            ^ self.rs_hash.wrapping_mul(0x94d0_49bb_1331_11eb)
            ^ self.tail_hi.wrapping_mul(0x517c_c1b7_2722_0a95)
            ^ (self.tail_lo_gen & 0x00FF_FFFF).wrapping_mul(0x2545_f491_4f6c_dd1d);
        h ^= h >> 32;
        h ^= h >> 16;
        (h as usize) & (PSO_SETS - 1)
    }

    #[inline(always)]
    fn matches(&self, e: &PsoEntry) -> bool {
        e.tail_lo_gen == self.tail_lo_gen
            && e.prog_hash == self.prog_hash
            && e.blend_hash == self.blend_hash
            && e.ds_hash == self.ds_hash
            && e.rs_hash == self.rs_hash
            && e.tail_hi == self.tail_hi
    }
}

struct PsoCache {
    sets: [[PsoEntry; 2]; PSO_SETS],
    lru: [u8; PSO_SETS],
}

impl PsoCache {
    fn new() -> Self {
        Self {
            sets: [[PsoEntry::default(); 2]; PSO_SETS],
            lru: [0; PSO_SETS],
        }
    }

    #[inline(always)]
    fn lookup(&mut self, set_idx: usize, key: &PsoKey) -> usize {
        let set = &self.sets[set_idx];
        let lru = self.lru[set_idx] as usize;
        let recent = &set[lru ^ 1];
        if key.matches(recent) {
            return recent.pso;
        }
        if key.matches(&set[lru]) {
            self.lru[set_idx] ^= 1;
            return set[lru].pso;
        }
        0
    }

    #[inline(always)]
    fn insert(&mut self, set_idx: usize, key: &PsoKey, pso: usize) {
        let way = if key.matches(&self.sets[set_idx][0]) {
            0
        } else if key.matches(&self.sets[set_idx][1]) {
            1
        } else {
            (self.lru[set_idx] & 1) as usize
        };
        self.sets[set_idx][way] = PsoEntry {
            prog_hash: key.prog_hash,
            blend_hash: key.blend_hash,
            ds_hash: key.ds_hash,
            rs_hash: key.rs_hash,
            tail_hi: key.tail_hi,
            tail_lo_gen: key.tail_lo_gen,
            pso,
            _pad: 0,
        };
        self.lru[set_idx] = (way ^ 1) as u8;
    }
}

thread_local! {
    /// Heap-allocated per-thread PSO L1 cache (`Box` keeps 16 KiB off the guest stack, and
    /// `RefCell::try_borrow_mut` lets re-entrant lookups bypass the cache safely).
    static TL_PSO_CACHE: RefCell<Option<Box<PsoCache>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
struct GuestPsoTables {
    table_cap: *const u32,
    table_ptr: *const usize,
    blend_tbl: *const *const u8,
    ds_tbl: *const *const u8,
    rs_tbl: *const *const u8,
    ds_fallback: *const u16,
}

impl GuestPsoTables {
    #[inline(always)]
    fn from_base(base: usize) -> Self {
        Self {
            table_cap: (base + PSO_TABLE_CAP_RVA) as *const u32,
            table_ptr: (base + PSO_TABLE_PTR_RVA) as *const usize,
            blend_tbl: (base + BLEND_TBL_RVA) as *const *const u8,
            ds_tbl: (base + DS_TBL_RVA) as *const *const u8,
            rs_tbl: (base + RS_TBL_RVA) as *const *const u8,
            ds_fallback: (base + DS_FALLBACK_RVA) as *const u16,
        }
    }

    #[inline(always)]
    unsafe fn table_live(&self) -> bool {
        // SAFETY: caller guarantees mapped title globals for the live process.
        let cap = unsafe { self.table_cap.read_volatile() };
        let ptr = unsafe { self.table_ptr.read_volatile() };
        cap != 0 && ptr != 0
    }

    /// Computes the content-hash `PsoKey` matching `0xb5a5d0`, enforcing state-table slot bounds
    /// (`blend < 512`, `ds < 270`, `rs < 78`, including DS fallback) before any table read.
    #[inline(always)]
    unsafe fn extract_key(&self, desc: *const u8, pso_gen: u64) -> Option<PsoKey> {
        if desc.is_null() {
            return None;
        }
        // SAFETY: valid 32-byte guest PSO descriptor from `0xb5a5d0` caller.
        let prog = unsafe { (desc as *const *const u8).read() };
        if prog.is_null() {
            return None;
        }
        let extra = unsafe { (desc.add(8) as *const *const u8).read() };
        if !extra.is_null() {
            let prog8 = unsafe { (prog.add(8) as *const *const u8).read() };
            if !prog8.is_null() && unsafe { (*prog8.add(0x56) & 0x10) == 0 } {
                return None;
            }
        }

        let blend_slot = usize::from(unsafe { (desc.add(0x10) as *const u16).read_unaligned() });
        if blend_slot >= BLEND_TBL_CAP {
            return None;
        }
        let tail_hi = unsafe { (desc.add(0x18) as *const u64).read_unaligned() };
        let dsv_format = (tail_hi >> 56) as u8;
        let ds_slot = if dsv_format == 0 {
            usize::from(unsafe { self.ds_fallback.read_volatile() })
        } else {
            usize::from(unsafe { (desc.add(0x12) as *const u16).read_unaligned() })
        };
        if ds_slot >= DS_TBL_CAP {
            return None;
        }
        let rs_slot = usize::from(unsafe { *desc.add(0x14) });
        if rs_slot >= RS_TBL_CAP {
            return None;
        }

        let blend_ptr = unsafe { self.blend_tbl.add(blend_slot).read_volatile() };
        if blend_ptr.is_null() {
            return None;
        }
        let ds_ptr = unsafe { self.ds_tbl.add(ds_slot).read_volatile() };
        if ds_ptr.is_null() {
            return None;
        }
        let rs_ptr = unsafe { self.rs_tbl.add(rs_slot).read_volatile() };
        if rs_ptr.is_null() {
            return None;
        }

        let prog_hash = unsafe { (prog.add(0x68) as *const u64).read() };
        let blend_hash = unsafe { (blend_ptr.add(8) as *const u64).read() };
        let ds_hash = unsafe { (ds_ptr.add(8) as *const u64).read() };
        let rs_hash = unsafe { (rs_ptr.add(8) as *const u64).read() };

        let b15 = u64::from(unsafe { *desc.add(0x15) & 0x7f });
        let b16 = u64::from(unsafe { *desc.add(0x16) });
        let b17 = u64::from(unsafe { *desc.add(0x17) });
        let tail_lo_gen = b15 | (b16 << 8) | (b17 << 16) | (pso_gen << 24);

        Some(PsoKey {
            prog_hash,
            blend_hash,
            ds_hash,
            rs_hash,
            tail_hi,
            tail_lo_gen,
        })
    }
}

trait PsoCacheAccess {
    fn try_with_cache<R>(&mut self, f: impl FnOnce(&mut PsoCache) -> R) -> Option<R>;
}

struct TlsPsoCache;

impl PsoCacheAccess for TlsPsoCache {
    #[inline(always)]
    fn try_with_cache<R>(&mut self, f: impl FnOnce(&mut PsoCache) -> R) -> Option<R> {
        TL_PSO_CACHE
            .try_with(|cell| {
                let mut guard = cell.try_borrow_mut().ok()?;
                let cache = guard.get_or_insert_with(|| Box::new(PsoCache::new()));
                Some(f(cache))
            })
            .ok()
            .flatten()
    }
}

#[cfg(test)]
impl PsoCacheAccess for &mut PsoCache {
    #[inline(always)]
    fn try_with_cache<R>(&mut self, f: impl FnOnce(&mut PsoCache) -> R) -> Option<R> {
        Some(f(self))
    }
}

/// Shared PSO lookup decision path used by `hook_pso_lookup` and pure-software tests.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
unsafe fn pso_lookup_with<C, FO>(
    tables: &GuestPsoTables,
    pso_gen: &AtomicU64,
    was_nonempty: &AtomicBool,
    verify_parity: bool,
    cache: &mut C,
    desc: *const u8,
    sync_compile: u8,
    orig: FO,
) -> usize
where
    C: PsoCacheAccess,
    FO: FnOnce(*const u8, u8) -> usize,
{
    if !unsafe { tables.table_live() } {
        if was_nonempty.swap(false, Ordering::AcqRel) {
            bump_pso_gen(pso_gen);
        }
        return orig(desc, sync_compile);
    }
    // Synchronous compilation callers bypass the async L1 cache — checked after `!table_live()`
    // so non-empty -> empty transitions still bump `pso_gen`.
    if sync_compile != 0 {
        return orig(desc, sync_compile);
    }
    if !was_nonempty.load(Ordering::Relaxed) {
        was_nonempty.store(true, Ordering::Relaxed);
    }

    let gen_before = load_pso_gen(pso_gen);
    let Some(key) = (unsafe { tables.extract_key(desc, gen_before) }) else {
        return orig(desc, sync_compile);
    };

    let set = key.set_index();
    let hit = cache.try_with_cache(|c| c.lookup(set, &key)).unwrap_or(0);
    if hit != 0 && load_pso_gen(pso_gen) == gen_before {
        if !verify_parity {
            return hit;
        }
        let actual = orig(desc, sync_compile);
        if actual == hit {
            PSO_PARITY_OK.fetch_add(1, Ordering::Relaxed);
        } else {
            let n = PSO_PARITY_MISMATCH.fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 16 {
                tracing::warn!(
                    cached = format_args!("{hit:#x}"),
                    actual = format_args!("{actual:#x}"),
                    mismatches = n,
                    "title_opt: POCKETVIN_TITLE_OPT_PSO_VERIFY mismatch"
                );
            }
        }
        return actual;
    }

    let pso = orig(desc, sync_compile);
    if pso != 0 && unsafe { tables.table_live() } {
        let gen_after = load_pso_gen(pso_gen);
        if gen_after == gen_before
            && let Some(key_after) = (unsafe { tables.extract_key(desc, gen_after) })
            && key_after == key
        {
            let _ = cache.try_with_cache(|c| c.insert(set, &key, pso));
        }
    }
    pso
}

unsafe extern "win64" fn hook_pso_lookup(desc: *const u8, sync_compile: u8) -> usize {
    // SAFETY: detour trampoline for `0xb5a5d0` using Win64 ABI on both Linux and Windows.
    let orig: unsafe extern "win64" fn(*const u8, u8) -> usize =
        unsafe { std::mem::transmute(ORIG_PSO_LOOKUP.load(Ordering::Acquire)) };
    let base = TITLE_BASE.load(Ordering::Acquire);
    let tables = GuestPsoTables::from_base(base);

    // SAFETY: forwarded from retail caller on verified image.
    unsafe {
        pso_lookup_with(
            &tables,
            &PSO_GEN,
            &TABLE_WAS_NONEMPTY,
            PSO_CACHE_VERIFY.load(Ordering::Relaxed),
            &mut TlsPsoCache,
            desc,
            sync_compile,
            |d, sc| orig(d, sc),
        )
    }
}

unsafe extern "win64" fn hook_pso_teardown() {
    bump_pso_gen(&PSO_GEN);
    TABLE_WAS_NONEMPTY.store(false, Ordering::Release);
    // SAFETY: detour trampoline for `0x2482c70` (`void(void)`, Win64 ABI on both Linux and Windows).
    let orig: unsafe extern "win64" fn() =
        unsafe { std::mem::transmute(ORIG_PSO_TEARDOWN.load(Ordering::Acquire)) };
    unsafe { orig() };
    bump_pso_gen(&PSO_GEN);
}

fn pso_tables_fit(size: usize) -> bool {
    let fits = |rva: usize, len: usize| rva.checked_add(len).is_some_and(|end| end <= size);
    fits(PSO_TABLE_CAP_RVA, std::mem::size_of::<u32>())
        && fits(PSO_TABLE_PTR_RVA, std::mem::size_of::<usize>())
        && fits(BLEND_TBL_RVA, BLEND_TBL_CAP * std::mem::size_of::<usize>())
        && fits(DS_TBL_RVA, DS_TBL_CAP * std::mem::size_of::<usize>())
        && fits(RS_TBL_RVA, RS_TBL_CAP * std::mem::size_of::<usize>())
        && fits(DS_FALLBACK_RVA, std::mem::size_of::<u16>())
}

/// # Safety
/// `base..base + size` is the mapped retail title image and no title thread runs yet.
unsafe fn install_pso_cache(base: usize, size: usize) {
    let tables_ok = pso_tables_fit(size);
    // SAFETY: bounds checked by `holds`.
    let lookup_ok = unsafe { holds(base, size, PSO_LOOKUP_RVA, &PSO_LOOKUP_PROLOGUE) };
    let teardown_ok = unsafe { holds(base, size, PSO_TEARDOWN_RVA, &PSO_TEARDOWN_PROLOGUE) };
    if !tables_ok || !lookup_ok || !teardown_ok {
        tracing::warn!(
            tables_ok,
            lookup_ok,
            teardown_ok,
            "title_opt: PSO cache skipped (bounds or prologue mismatch)"
        );
        return;
    }
    // SAFETY: verified 6-byte prologue with no RIP-relative operands or branches; Win64 ABI.
    if let Err(err) = unsafe {
        pengvin_loader::detour::detour(
            base + PSO_TEARDOWN_RVA,
            &PSO_TEARDOWN_PROLOGUE,
            &[],
            hook_pso_teardown as *const () as usize,
            &ORIG_PSO_TEARDOWN,
        )
    } {
        tracing::warn!(error = %err, "title_opt: PSO teardown hook skipped; leaving PSO cache off");
        return;
    }
    // SAFETY: as above, for the lookup entry.
    match unsafe {
        pengvin_loader::detour::detour(
            base + PSO_LOOKUP_RVA,
            &PSO_LOOKUP_PROLOGUE,
            &[],
            hook_pso_lookup as *const () as usize,
            &ORIG_PSO_LOOKUP,
        )
    } {
        Ok(()) => tracing::info!(
            lookup = format_args!("{PSO_LOOKUP_RVA:#x}"),
            teardown = format_args!("{PSO_TEARDOWN_RVA:#x}"),
            sets = PSO_SETS,
            ways = 2,
            entry_bytes = std::mem::size_of::<PsoEntry>(),
            verify = PSO_CACHE_VERIFY.load(Ordering::Relaxed),
            "title_opt: content-keyed lock-free PSO L1 cache active (POCKETVIN_TITLE_OPT_PSO_CACHE=1)"
        ),
        // The teardown hook alone only bumps the generation counter: harmless.
        Err(err) => tracing::warn!(error = %err, "title_opt: PSO lookup hook skipped"),
    }
}

// ---------------------------------------------------------------------------
// 44-site verified `[gfxContext + 0x12198]` CAS -> LOCK ADD / LOCK XADD
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CasPatchKind {
    /// All four outputs (`eax`, `ecx`, `rN32`, `EFLAGS`) proven locally dead -> `lock add dword ptr [base], delta`.
    DirectAdd,
    /// Full observable-result & flags preservation:
    /// `mov eax, delta; lock xadd dword ptr [base], eax; mov ecx, eax; lea rN32, [rcx + delta]; cmp ecx, eax`.
    XaddFull,
    /// Site `0x325b229` only: leaves intervening `lea rdi, [rbx + 0x12a8]` untouched and omits
    /// trailing `cmp ecx, eax` (1 byte over span; `0x325b257` overwrites flags before any use).
    XaddNoCmp,
}

struct CasSite {
    lea_rva: usize,
    span_rva: usize,
    kind: CasPatchKind,
    #[cfg_attr(not(test), allow(dead_code))]
    delta: i32,
    expected: &'static [u8],
    patch: &'static [u8],
}

static CAS_SITES: [CasSite; 44] = [
    CasSite {
        lea_rva: 0x0056ABA,
        span_rva: 0x0056AB7,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x0056AE0,
        span_rva: 0x0056ADD,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x0093323,
        span_rva: 0x0093321,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00943C7,
        span_rva: 0x00943C4,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0F, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x45, 0x0F, 0xB1, 0x07, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x00943EB,
        span_rva: 0x00943E8,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0F, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x17, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFB42,
        span_rva: 0x00BFB40,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x03, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFB66,
        span_rva: 0x00BFB64,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xF0, 0x81, 0x03, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x40, 0x00],
    },
    CasSite {
        lea_rva: 0x00BFC3F,
        span_rva: 0x00BFC3D,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x03, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFC63,
        span_rva: 0x00BFC61,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xF0, 0x81, 0x03, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x40, 0x00],
    },
    CasSite {
        lea_rva: 0x00BFD16,
        span_rva: 0x00BFD14,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x03, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFD3A,
        span_rva: 0x00BFD38,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xF0, 0x81, 0x03, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x40, 0x00],
    },
    CasSite {
        lea_rva: 0x0139B5B,
        span_rva: 0x0139B59,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0F, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x17, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x013E3A1,
        span_rva: 0x013E39D,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x45, 0x0F, 0xB1, 0x04, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEB],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x013E3C7,
        span_rva: 0x013E3C3,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x01406B0,
        span_rva: 0x01406AE,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0F, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x17, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x02747E5,
        span_rva: 0x02747E2,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x027480B,
        span_rva: 0x0274808,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xF0, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248CB28,
        span_rva: 0x248CB24,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CB50,
        span_rva: 0x248CB4C,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CC78,
        span_rva: 0x248CC74,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CCA0,
        span_rva: 0x248CC9C,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CD77,
        span_rva: 0x248CD74,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0E, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x45, 0x0F, 0xB1, 0x06, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x248CD9B,
        span_rva: 0x248CD98,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x248CE95,
        span_rva: 0x248CE92,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x248CEBB,
        span_rva: 0x248CEB8,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xF0, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D093,
        span_rva: 0x248D08F,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D0BB,
        span_rva: 0x248D0B7,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D23C,
        span_rva: 0x248D238,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D264,
        span_rva: 0x248D260,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x04, 0x24, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D3E3,
        span_rva: 0x248D3DF,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D40B,
        span_rva: 0x248D407,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D58C,
        span_rva: 0x248D588,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D5B4,
        span_rva: 0x248D5B0,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x04, 0x24, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x2490E46,
        span_rva: 0x2490E44,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x2490E9F,
        span_rva: 0x2490E9D,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x24921C9,
        span_rva: 0x24921C7,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x24921DF,
        span_rva: 0x24921DD,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x325B229,
        span_rva: 0x325B229,
        kind: CasPatchKind::XaddNoCmp,
        delta: 67108864,
        expected: &[0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x90],
    },
    CasSite {
        lea_rva: 0x4E33EA0,
        span_rva: 0x4E33E94,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x4E33ED0,
        span_rva: 0x4E33EC4,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x555E6B0,
        span_rva: 0x555E6A4,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x66, 0x66, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x555E6E0,
        span_rva: 0x555E6D3,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0E, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xF0, 0x41, 0x81, 0x06, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x555E890,
        span_rva: 0x555E881,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x555E8C0,
        span_rva: 0x555E8B4,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x04, 0x24, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
];

/// Checks whether any `.pdata` function boundary, chained unwind entry, or direct
/// branch/call target across `code_sections` lands strictly inside `(span_start, span_end)`
/// for any of the 44 CAS sites (excluding each site's own trailing `jne -> lea_rva` edge).
fn verify_cas_spans_no_interior_targets(
    code_sections: &[(u32, &[u8])],
    pdata_entries: &[(u32, u32, u32)],
    chained_entries: &[(u32, u32)],
    sites: &[CasSite],
) -> Result<(), String> {
    let mut spans: Vec<PatchSpan> = sites
        .iter()
        .map(|s| {
            let start = s.span_rva as u64;
            let end = (s.span_rva + s.expected.len()) as u64;
            let own_jne_ip = end.saturating_sub(2);
            (start, end, Some((own_jne_ip, s.lea_rva as u64)))
        })
        .collect();
    verify_spans_no_interior_targets(code_sections, pdata_entries, chained_entries, &mut spans)
}

/// `[start, end)` of a patched span, and the one `(branch ip, target)` edge
/// of its own allowed to land inside it.
type PatchSpan = (u64, u64, Option<(u64, u64)>);

fn verify_spans_no_interior_targets(
    code_sections: &[(u32, &[u8])],
    pdata_entries: &[(u32, u32, u32)],
    chained_entries: &[(u32, u32)],
    spans: &mut [PatchSpan],
) -> Result<(), String> {
    spans.sort_unstable_by_key(|s| s.0);

    let hits_interior = |target: u64, src_ip: Option<u64>| -> Option<(u64, u64)> {
        let idx = spans.partition_point(|s| s.1 <= target);
        if idx < spans.len() {
            let (s0, s1, own_edge) = spans[idx];
            if target > s0 && target < s1 {
                if src_ip.is_some_and(|source| own_edge == Some((source, target))) {
                    return None;
                }
                return Some((s0, s1));
            }
        }
        None
    };

    for &(b, e, _) in pdata_entries {
        if let Some((s0, s1)) = hits_interior(b as u64, None) {
            return Err(format!(".pdata begin {b:#x} lands inside patch span [{s0:#x}, {s1:#x})"));
        }
        if let Some((s0, s1)) = hits_interior(e as u64, None) {
            return Err(format!(".pdata end {e:#x} splits patch span [{s0:#x}, {s1:#x})"));
        }
    }
    for &(cb, ce) in chained_entries {
        if let Some((s0, s1)) = hits_interior(cb as u64, None) {
            return Err(format!("chained unwind begin {cb:#x} lands inside patch span [{s0:#x}, {s1:#x})"));
        }
        if let Some((s0, s1)) = hits_interior(ce as u64, None) {
            return Err(format!("chained unwind end {ce:#x} splits patch span [{s0:#x}, {s1:#x})"));
        }
    }

    for &(sec_rva, bytes) in code_sections {
        let sec_start = sec_rva as usize;
        let sec_end = sec_start + bytes.len();
        check_in_parts(pdata_entries, |functions| {
            for &(fb, fe, _) in functions {
                let fb_u = fb as usize;
                let fe_u = fe as usize;
                if fb_u < sec_start || fe_u > sec_end || fe_u <= fb_u {
                    continue;
                }
                // Linear sweep of the function: stop at the first invalid or truncated instruction.
                let slice = &bytes[(fb_u - sec_start)..(fe_u - sec_start)];
                let mut pos = 0usize;
                while pos < slice.len() {
                    let ip = (fb_u + pos) as u64;
                    let Some(ins) = x86::decode(&slice[pos..], ip) else {
                        break;
                    };
                    if let Some(tgt) = ins.target {
                        if let Some((s0, s1)) = hits_interior(tgt, Some(ip)) {
                            return Err(format!(
                                "branch at {ip:#x} targets {tgt:#x} inside patch span [{s0:#x}, {s1:#x})"
                            ));
                        }
                    }
                    pos += ins.len;
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Fewer entries than this for each thread are not worth starting one.
const CHECK_PART: usize = 8192;

/// Runs `check` across all `entries` on up to eight scoped threads, preserving first-finding order.
fn check_in_parts<T: Sync>(
    entries: &[T],
    check: impl Fn(&[T]) -> Result<(), String> + Sync,
) -> Result<(), String> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8)
        .min(entries.len() / CHECK_PART);
    if threads < 2 {
        return check(entries);
    }
    let check = &check;
    std::thread::scope(|scope| {
        let runs: Vec<_> = entries
            .chunks(entries.len().div_ceil(threads))
            .map(|run| {
                let thread = std::thread::Builder::new().name("pocketvin-patch-check".into());
                thread.spawn_scoped(scope, move || check(run)).map_err(|_| run)
            })
            .collect();
        runs.into_iter()
            .map(|run| match run {
                Ok(thread) => thread.join().unwrap_or_else(|_| Err("the check stopped with a panic".into())),
                Err(run) => check(run),
            })
            .collect()
    })
}

/// # Safety
/// `base..base + size` is the mapped retail title image before title threads start.
unsafe fn verify_image_spans(
    base: usize,
    size: usize,
    info: &pengvin_pe::ImageInfo,
    spans: &mut [PatchSpan],
) -> Result<(), String> {
    // SAFETY: forwarded from caller.
    unsafe {
        verify_image_patch_targets(base, size, info, |code, pdata, chained| {
            verify_spans_no_interior_targets(code, pdata, chained, spans)
        })
    }
}

/// # Safety
/// `base..base + size` is the mapped retail title image before title threads start.
unsafe fn verify_image_cas_targets(
    base: usize,
    size: usize,
    info: &pengvin_pe::ImageInfo,
) -> Result<(), String> {
    // SAFETY: forwarded from caller.
    unsafe {
        verify_image_patch_targets(base, size, info, |code, pdata, chained| {
            verify_cas_spans_no_interior_targets(code, pdata, chained, &CAS_SITES)
        })
    }
}

/// # Safety
/// `base..base + size` is the mapped retail title image before title threads start.
unsafe fn verify_image_patch_targets(
    base: usize,
    size: usize,
    info: &pengvin_pe::ImageInfo,
    verify: impl FnOnce(&[(u32, &[u8])], &[(u32, u32, u32)], &[(u32, u32)]) -> Result<(), String>,
) -> Result<(), String> {
    const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
    const UNW_FLAG_CHAININFO: u8 = 0x04;

    let mapped_end = info
        .sections
        .iter()
        .filter_map(|s| (s.rva as usize).checked_add(s.virtual_size as usize))
        .max()
        .unwrap_or(0)
        .min(size);
    let mut pdata_entries: Vec<(u32, u32, u32)> = Vec::new();
    let mut chained_entries: Vec<(u32, u32)> = Vec::new();
    if let Some(psec) = info.sections.iter().find(|s| s.name == ".pdata") {
        let len = psec.virtual_size as usize;
        let end = (psec.rva as usize)
            .checked_add(len)
            .ok_or_else(|| ".pdata section overflows address space".to_owned())?;
        if end > size {
            return Err(".pdata section lies outside mapped image".to_owned());
        }
        // SAFETY: `.pdata` bounds verified against `base..base + size` before title threads start.
        let bytes = unsafe { std::slice::from_raw_parts((base + psec.rva as usize) as *const u8, len) };
        for chunk in bytes.chunks_exact(12) {
            let b = u32::from_le_bytes(chunk[0..4].try_into().unwrap());
            let e = u32::from_le_bytes(chunk[4..8].try_into().unwrap());
            let u = u32::from_le_bytes(chunk[8..12].try_into().unwrap());
            if b == 0 && e == 0 {
                break;
            }
            if e > b {
                pdata_entries.push((b, e, u));
                if u != 0 && (u as usize).checked_add(16).is_some_and(|uend| uend <= mapped_end) {
                    // SAFETY: `u..u + 16` lies inside `mapped_end <= size`.
                    let hdr = unsafe { std::slice::from_raw_parts((base + u as usize) as *const u8, 4) };
                    let flags = hdr[0] >> 3;
                    if flags & UNW_FLAG_CHAININFO != 0 {
                        let code_count = hdr[2] as usize;
                        let aligned_codes = (code_count + 1) & !1;
                        if let Some(chain_off) = (u as usize).checked_add(4 + aligned_codes * 2) {
                            if chain_off.checked_add(12).is_some_and(|cend| cend <= mapped_end) {
                                // SAFETY: `chain_off..chain_off + 12` lies inside `mapped_end <= size`.
                                let cbytes = unsafe {
                                    std::slice::from_raw_parts((base + chain_off) as *const u8, 12)
                                };
                                let cb = u32::from_le_bytes(cbytes[0..4].try_into().unwrap());
                                let ce = u32::from_le_bytes(cbytes[4..8].try_into().unwrap());
                                if ce > cb {
                                    chained_entries.push((cb, ce));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut code_sections: Vec<(u32, &[u8])> = Vec::new();
    for s in info.sections.iter().filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0) {
        let len = s.virtual_size as usize;
        let end = (s.rva as usize)
            .checked_add(len)
            .ok_or_else(|| format!("section {} overflows address space", s.name))?;
        if end > size {
            return Err(format!("executable section {} lies outside mapped image", s.name));
        }
        // SAFETY: executable section bounds verified against `base..base + size`.
        let slice = unsafe { std::slice::from_raw_parts((base + s.rva as usize) as *const u8, len) };
        code_sections.push((s.rva, slice));
    }

    verify(&code_sections, &pdata_entries, &chained_entries)
}

/// Phase 1 of the CAS patch: verify bounds and exact retail bytes for all 44 spans.
///
/// # Safety
/// `base..base + size` is the mapped retail title image before title threads start.
unsafe fn cas_sites_match(base: usize, size: usize) -> Result<(), usize> {
    for site in &CAS_SITES {
        if site.expected.len() != site.patch.len() {
            return Err(site.lea_rva);
        }
        if !site.span_rva.checked_add(site.expected.len()).is_some_and(|end| end <= size) {
            return Err(site.lea_rva);
        }
        // SAFETY: bounds verified against `base..base + size`.
        let current = unsafe {
            std::slice::from_raw_parts((base + site.span_rva) as *const u8, site.expected.len())
        };
        if current != site.expected {
            return Err(site.lea_rva);
        }
    }
    Ok(())
}

/// # Safety
/// `base..base + size` is the mapped retail title image and no title thread runs yet.
unsafe fn install_cas_to_lock_add(base: usize, size: usize, info: &pengvin_pe::ImageInfo) {
    // Phase 0: full-image `.pdata` + unwind chains + executable sections interior-target proof.
    // SAFETY: forwarded from caller.
    if let Err(reason) = unsafe { verify_image_cas_targets(base, size, info) } {
        tracing::warn!(
            reason = %reason,
            "title_opt: CAS interior-branch/unwind check failed; aborting all 44 patches"
        );
        return;
    }

    // Phase 1: transactionally verify every span before mutating a single byte.
    // SAFETY: forwarded from caller.
    if let Err(lea_rva) = unsafe { cas_sites_match(base, size) } {
        tracing::warn!(
            lea_rva = format_args!("{lea_rva:#x}"),
            "title_opt: CAS site byte mismatch; aborting all 44 patches transactionally"
        );
        return;
    }

    // Phase 2: commit all 44 patches, rolling back every prior write on any failure.
    let mut applied: Vec<&CasSite> = Vec::with_capacity(CAS_SITES.len());
    let mut direct_add = 0usize;
    let mut xadd_full = 0usize;
    let mut xadd_nocmp = 0usize;
    for site in &CAS_SITES {
        // SAFETY: verified whole-instruction spans with zero external interior branches or unwind
        // entries, written before title threads start.
        match unsafe { pengvin_loader::detour::patch(base + site.span_rva, site.expected, site.patch) } {
            Ok(()) => {
                applied.push(site);
                match site.kind {
                    CasPatchKind::DirectAdd => direct_add += 1,
                    CasPatchKind::XaddFull => xadd_full += 1,
                    CasPatchKind::XaddNoCmp => xadd_nocmp += 1,
                }
            }
            Err(e) => {
                tracing::warn!(
                    lea_rva = format_args!("{:#x}", site.lea_rva),
                    error = %e,
                    "title_opt: CAS patch failed; rolling back {} sites",
                    applied.len()
                );
                for prev in applied.into_iter().rev() {
                    // SAFETY: restoring verified bytes written above.
                    let _ = unsafe {
                        pengvin_loader::detour::patch(base + prev.span_rva, prev.patch, prev.expected)
                    };
                }
                return;
            }
        }
    }

    tracing::info!(
        total = applied.len(),
        direct_add,
        xadd_full,
        xadd_nocmp,
        "title_opt: 44-site [gfxContext+0x12198] CAS -> LOCK ADD/XADD active (POCKETVIN_TITLE_OPT_CAS_ADD=1)"
    );
}

// x86-decoder-begin
/// Minimal x86-64 (64-bit mode) instruction length decoder.
///
/// Kept self-contained (zero extra crate calls in the linear sweep) so the interior-branch proof the
/// patches above rely on decodes with this instead: lengths, the lock and
/// REX prefixes, the opcode map and byte, where the ModRM byte and the
/// immediate lie, and the target of a direct near branch or call
/// (`jcc`/`jmp`/`call` rel8/rel32, `loop*`/`jrcxz`). Byte-for-byte parity
/// with `iced-x86` 1.22 on every `.pdata` function of the retail image was
/// checked offline (Wave 9I). `None` is an invalid or truncated instruction.
#[cfg_attr(not(test), allow(dead_code))]
mod x86 {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Insn {
        pub len: usize,
        pub lock: bool,
        /// The REX byte in effect (0 without one).
        pub rex: u8,
        /// 0: one-byte map, 1: `0F`, 2: `0F 38`, 3: `0F 3A` (also the VEX/EVEX map).
        pub map: u8,
        pub vex: bool,
        pub opcode: u8,
        /// Offset of the ModRM byte, if the instruction has one.
        pub modrm_at: Option<usize>,
        /// Offset and size of the immediate (or relative displacement).
        pub imm_at: usize,
        pub imm_len: usize,
        /// Target of a direct near branch or call.
        pub target: Option<u64>,
    }

    impl Insn {
        pub fn modrm(&self, code: &[u8]) -> Option<u8> {
            self.modrm_at.map(|at| code[at])
        }

        /// The memory operand as `(base, index, scale, disp)` register
        /// numbers (`0..16`, `None` for none; base 16 means RIP).
        pub fn memory(&self, code: &[u8]) -> Option<(Option<u8>, Option<u8>, u8, i64)> {
            let at = self.modrm_at?;
            let modrm = code[at];
            let (md, rm) = (modrm >> 6, modrm & 7);
            if md == 3 {
                return None;
            }
            let rex_b = (self.rex & 1) << 3;
            let rex_x = (self.rex & 2) << 2;
            let mut p = at + 1;
            let (mut base, mut index, mut scale) = (Some(rm | rex_b), None, 1u8);
            if rm == 4 {
                let sib = code[p];
                p += 1;
                scale = 1 << (sib >> 6);
                let idx = ((sib >> 3) & 7) | rex_x;
                index = (idx != 4).then_some(idx);
                base = if sib & 7 == 5 && md == 0 { None } else { Some((sib & 7) | rex_b) };
            } else if rm == 5 && md == 0 {
                base = Some(16);
            }
            let disp = match md {
                1 => i64::from(code[p] as i8),
                2 => i64::from(i32::from_le_bytes(code[p..p + 4].try_into().ok()?)),
                _ if base.is_none() || base == Some(16) => i64::from(i32::from_le_bytes(code[p..p + 4].try_into().ok()?)),
                _ => 0,
            };
            Some((base, index, scale, disp))
        }

        /// The immediate, sign-extended.
        pub fn imm(&self, code: &[u8]) -> i64 {
            let b = &code[self.imm_at..self.imm_at + self.imm_len];
            match self.imm_len {
                1 => i64::from(b[0] as i8),
                2 => i64::from(i16::from_le_bytes([b[0], b[1]])),
                4 => i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                8 => i64::from_le_bytes(b.try_into().unwrap_or([0; 8])),
                _ => 0,
            }
        }
    }

    /// Size of the ModRM operand bytes (ModRM, SIB, displacement) at `at`.
    fn modrm_len(code: &[u8], at: usize) -> Option<usize> {
        let modrm = *code.get(at)?;
        let (md, rm) = (modrm >> 6, modrm & 7);
        if md == 3 {
            return Some(1);
        }
        let mut n = 1;
        if rm == 4 {
            let sib = *code.get(at + 1)?;
            n += 1;
            if md == 0 && sib & 7 == 5 {
                n += 4;
            }
        } else if md == 0 && rm == 5 {
            n += 4;
        }
        n += match md {
            1 => 1,
            2 => 4,
            _ => 0,
        };
        Some(n)
    }

    /// One-byte map: (has ModRM, immediate kind). Immediate kinds:
    /// 0 none, 1 imm8, 2 imm16/32 (by operand size), 3 imm16, 4 rel8,
    /// 5 rel32, 6 moffs, 7 imm16+imm8, 8 imm16/32/64 (`mov r, imm`),
    /// 9 group-dependent (F6/F7: imm only for /0 and /1), 255 invalid.
    fn one_byte(op: u8) -> (bool, u8) {
        match op {
            0x00..=0x3f => match op & 7 {
                0..=3 => (true, 0),
                4 => (false, 1),
                5 => (false, 2),
                // 06/07/0E/16/17/1E/1F/27/2F/37/3F: invalid in 64-bit mode
                // (the prefixes and 0F never get here).
                _ => (false, 255),
            },
            0x50..=0x5f => (false, 0),
            0x60..=0x62 => (false, 255),
            0x63 => (true, 0),
            0x68 => (false, 2),
            0x69 => (true, 2),
            0x6a => (false, 1),
            0x6b => (true, 1),
            0x6c..=0x6f => (false, 0),
            0x70..=0x7f => (false, 4),
            0x80 | 0x83 => (true, 1),
            0x81 => (true, 2),
            0x82 => (false, 255),
            0x84..=0x8f => (true, 0),
            0x90..=0x99 | 0x9b..=0x9f => (false, 0),
            0x9a => (false, 255),
            0xa0..=0xa3 => (false, 6),
            0xa4..=0xa7 | 0xaa..=0xaf => (false, 0),
            0xa8 => (false, 1),
            0xa9 => (false, 2),
            0xb0..=0xb7 => (false, 1),
            0xb8..=0xbf => (false, 8),
            0xc0 | 0xc1 => (true, 1),
            0xc2 => (false, 3),
            0xc3 => (false, 0),
            0xc6 => (true, 1),
            0xc7 => (true, 2),
            0xc8 => (false, 7),
            0xc9 | 0xcb | 0xcc | 0xcf => (false, 0),
            0xca => (false, 3),
            0xcd => (false, 1),
            0xd0..=0xd3 => (true, 0),
            0xd7 => (false, 0),
            0xd8..=0xdf => (true, 0),
            0xe0..=0xe3 => (false, 4),
            0xe4..=0xe7 => (false, 1),
            0xe8 | 0xe9 => (false, 5),
            0xeb => (false, 4),
            0xec..=0xef => (false, 0),
            0xf1 | 0xf4 | 0xf5 | 0xf8..=0xfd => (false, 0),
            0xf6 | 0xf7 => (true, 9),
            0xfe | 0xff => (true, 0),
            _ => (false, 255),
        }
    }

    /// `0F` map: (has ModRM, immediate kind) as [`one_byte`].
    fn two_byte(op: u8) -> (bool, u8) {
        match op {
            0x00..=0x03 | 0x0d | 0x10..=0x1f | 0x20..=0x23 | 0x28..=0x2f => (true, 0),
            0x05..=0x09 | 0x0b | 0x0e | 0x30..=0x35 | 0x37 | 0x77 => (false, 0),
            0x0f => (true, 1),
            0x40..=0x6f | 0x74..=0x76 | 0x78..=0x79 | 0x7c..=0x7f => (true, 0),
            0x70..=0x73 => (true, 1),
            0x80..=0x8f => (false, 5),
            0x90..=0x9f => (true, 0),
            0xa0..=0xa2 | 0xa8..=0xaa => (false, 0),
            0xa3 | 0xa5 | 0xab | 0xad..=0xaf => (true, 0),
            0xa4 | 0xac | 0xba => (true, 1),
            0xb0..=0xb9 | 0xbb..=0xbf => (true, 0),
            0xc0 | 0xc1 | 0xc3 | 0xc7 => (true, 0),
            0xc2 | 0xc4..=0xc6 => (true, 1),
            0xc8..=0xcf => (false, 0),
            0xd0..=0xff => (true, 0),
            _ => (false, 255),
        }
    }

    fn is_legacy_prefix(b: u8) -> bool {
        matches!(b, 0xf0 | 0xf2 | 0xf3 | 0x2e | 0x36 | 0x3e | 0x26 | 0x64 | 0x65 | 0x66 | 0x67)
    }

    /// Decodes the instruction at the start of `code`, which lies at `ip`.
    pub fn decode(code: &[u8], ip: u64) -> Option<Insn> {
        let code = &code[..code.len().min(15)];
        let mut p = 0usize;
        let (mut lock, mut opsize, mut addr32, mut rep) = (false, false, false, 0u8);
        let mut rex = 0u8;
        loop {
            let b = *code.get(p)?;
            if is_legacy_prefix(b) {
                match b {
                    0xf0 => lock = true,
                    0x66 => opsize = true,
                    0x67 => addr32 = true,
                    0xf2 | 0xf3 => rep = b,
                    _ => {}
                }
                // A REX before a legacy prefix is ignored.
                rex = 0;
                p += 1;
            } else if b & 0xf0 == 0x40 {
                rex = b;
                p += 1;
            } else {
                break;
            }
        }
        let rex_w = rex & 8 != 0;
        let op0 = *code.get(p)?;
        p += 1;
        let mut insn = Insn {
            len: 0,
            lock,
            rex,
            map: 0,
            vex: false,
            opcode: op0,
            modrm_at: None,
            imm_at: 0,
            imm_len: 0,
            target: None,
        };

        // VEX (C4/C5), EVEX (62) and XOP (8F with map >= 8).
        let xop = op0 == 0x8f && code.get(p).is_some_and(|&b| b & 0x1f >= 8);
        if matches!(op0, 0xc4 | 0xc5 | 0x62) || xop {
            if lock || opsize || rep != 0 || rex != 0 {
                return None;
            }
            let map = match op0 {
                0xc5 => {
                    p += 1;
                    1u8
                }
                0x62 => {
                    let p0 = *code.get(p)?;
                    let p1 = *code.get(p + 1)?;
                    if p1 & 4 == 0 {
                        return None;
                    }
                    p += 3;
                    let map = p0 & 7;
                    // Maps 5/6 (AVX512-FP16) are not decoded: no console CPU has them.
                    if !matches!(map, 1..=3) || p0 & 8 != 0 {
                        return None;
                    }
                    map
                }
                0xc4 => {
                    let map = *code.get(p)? & 0x1f;
                    if !(1..=3).contains(&map) {
                        return None;
                    }
                    p += 2;
                    map
                }
                _ => {
                    let map = *code.get(p)? & 0x1f;
                    if !(8..=10).contains(&map) {
                        return None;
                    }
                    p += 2;
                    map
                }
            };
            let op = *code.get(p)?;
            p += 1;
            insn.vex = true;
            insn.map = map;
            insn.opcode = op;
            let has_modrm = !(map == 1 && op == 0x77);
            if has_modrm {
                insn.modrm_at = Some(p);
                p += modrm_len(code, p)?;
            }
            let imm = match map {
                1 if matches!(op, 0x70..=0x73 | 0xc2 | 0xc4..=0xc6) => 1,
                3 | 8 => 1,
                10 => 4,
                _ => 0,
            };
            insn.imm_at = p;
            insn.imm_len = imm;
            p += imm;
            if p > code.len() {
                return None;
            }
            insn.len = p;
            return Some(insn);
        }

        let (has_modrm, kind) = if op0 == 0x0f {
            let op1 = *code.get(p)?;
            p += 1;
            match op1 {
                0x38 => {
                    insn.map = 2;
                    insn.opcode = *code.get(p)?;
                    p += 1;
                    (true, 0)
                }
                0x3a => {
                    insn.map = 3;
                    insn.opcode = *code.get(p)?;
                    p += 1;
                    (true, 1)
                }
                _ => {
                    insn.map = 1;
                    insn.opcode = op1;
                    let (m, mut k) = two_byte(op1);
                    // SSE4a `extrq`/`insertq` with immediates.
                    if op1 == 0x78 && (opsize || rep == 0xf2) {
                        k = 10;
                    }
                    (m, k)
                }
            }
        } else {
            one_byte(op0)
        };
        if kind == 255 {
            return None;
        }
        if has_modrm {
            insn.modrm_at = Some(p);
            // `mov Sreg` names only six segment registers.
            if insn.map == 0 && matches!(op0, 0x8c | 0x8e) && (*code.get(p)? >> 3) & 7 > 5 {
                return None;
            }
            p += modrm_len(code, p)?;
        }
        let imm = match kind {
            0 => 0,
            1 | 4 => 1,
            2 => {
                if opsize && !rex_w { 2 } else { 4 }
            }
            3 => 2,
            5 => 4,
            6 => {
                if addr32 { 4 } else { 8 }
            }
            7 => 3,
            8 => {
                if rex_w {
                    8
                } else if opsize {
                    2
                } else {
                    4
                }
            }
            9 => {
                let reg = (code.get(insn.modrm_at?)? >> 3) & 7;
                match (reg, op0) {
                    (0 | 1, 0xf6) => 1,
                    (0 | 1, _) => {
                        if opsize && !rex_w { 2 } else { 4 }
                    }
                    _ => 0,
                }
            }
            10 => 2,
            _ => return None,
        };
        insn.imm_at = p;
        insn.imm_len = imm;
        p += imm;
        if p > code.len() {
            return None;
        }
        insn.len = p;
        if kind == 4 || kind == 5 {
            insn.target = Some(ip.wrapping_add(p as u64).wrapping_add(insn.imm(code) as u64));
        }
        Some(insn)
    }
}
// x86-decoder-end

#[cfg(target_arch = "x86_64")]
mod rt_collector {
    //! Bounded 4-record `prefetcht0` lookahead in the serial RT scene collector (`+0x3262703`,
    //! `POCKETVIN_TITLE_OPT_RT_PREFETCH=1`, default off). Ported from `recompdev/tequila`
    //! (GPL-3.0-or-later).

    use super::{holds, verify_image_spans};

    const SELECT_RVA: usize = 0x0326_26dd;
    const INDEX_RVA: usize = 0x0326_26fb;
    const SITE: usize = 0x0326_2703;
    const LOOKAHEAD: usize = 4;
    const RECORD_BYTES: usize = 24;

    const COUNTS: [u8; 16] = [
        0x8b, 0xae, 0xac, 0, 0, 0, 0x44, 0x8b, 0xbe, 0x9c, 0, 0, 0, 0x41, 0x01, 0xef,
    ];
    const SELECT: [u8; 30] = [
        0x31, 0xc0, 0x41, 0x39, 0xed, 0x89, 0xe9, 0x44, 0x89, 0xea, 0x0f, 0x92, 0xc0, 0x41, 0x0f,
        0x42, 0xca, 0xc1, 0xe0, 0x04, 0x29, 0xca, 0x48, 0x8b, 0xbc, 0x06, 0xa0, 0, 0, 0,
    ];
    const INDEX_LOAD: [u8; 8] = [0x4c, 0x8d, 0x34, 0x52, 0x4a, 0x8b, 0x0c, 0xf7];
    const ADVANCE: [u8; 12] = [
        0x41, 0xff, 0xc5, 0x45, 0x39, 0xfd, 0x0f, 0x85, 0xd6, 0xfd, 0xff, 0xff,
    ];
    const ORIGINAL: [u8; 11] = [
        0x48, 0x89, 0x8c, 0x24, 0xa0, 0, 0, 0, 0x48, 0x85, 0xc9,
    ];

    core::arch::global_asm!(
        r"
        .text
        .globl pocketvin_rt_collector_prefetch_begin
        .globl pocketvin_rt_collector_prefetch_end
pocketvin_rt_collector_prefetch_begin:
        mov [rsp + 0xa8], rcx
        mov ecx, r15d
        sub ecx, ebp
        test eax, eax
        cmovne ecx, ebp
        sub ecx, edx
        jbe 2f
        cmp ecx, {lookahead}
        jbe 2f
        prefetcht0 [rdi + r14*8 + {lookahead_bytes}]
2:
        mov rcx, [rsp + 0xa8]
        test rcx, rcx
        ret
pocketvin_rt_collector_prefetch_end:
        ",
        lookahead = const LOOKAHEAD,
        lookahead_bytes = const LOOKAHEAD * RECORD_BYTES,
    );

    unsafe extern "C" {
        static pocketvin_rt_collector_prefetch_begin: u8;
        static pocketvin_rt_collector_prefetch_end: u8;
    }

    pub(super) fn stub() -> &'static [u8] {
        let begin = &raw const pocketvin_rt_collector_prefetch_begin;
        let end = &raw const pocketvin_rt_collector_prefetch_end;
        // SAFETY: both symbols delimit the immutable assembly routine above.
        unsafe { std::slice::from_raw_parts(begin, end.addr() - begin.addr()) }
    }

    /// # Safety
    /// `base..base + size` is the mapped retail title image before title threads start.
    unsafe fn verify_loop(
        base: usize,
        size: usize,
        info: &pengvin_pe::ImageInfo,
    ) -> Result<(), String> {
        let guards: [(usize, &[u8]); 5] = [
            (0x0326_25eb, &COUNTS),
            (SELECT_RVA, &SELECT),
            (INDEX_RVA, &INDEX_LOAD),
            (SITE, &ORIGINAL),
            (0x0326_28fb, &ADVANCE),
        ];
        for (rva, expected) in guards {
            let in_exec = info.sections.iter().any(|section| {
                section.characteristics & 0x2000_0000 != 0
                    && rva >= section.rva as usize
                    && rva
                        .checked_add(expected.len())
                        .is_some_and(|end| {
                            end <= (section.rva as usize).saturating_add(section.virtual_size as usize)
                                && end <= size
                        })
            });
            // SAFETY: checked executable section bounds against `size`.
            if !in_exec || !unsafe { holds(base, size, rva, expected) } {
                return Err(format!("loop guard mismatch at {rva:#x}"));
            }
        }
        let mut spans = [(SELECT_RVA as u64, (SITE + ORIGINAL.len()) as u64, None)];
        // SAFETY: forwarded from caller.
        unsafe { verify_image_spans(base, size, info, &mut spans) }
    }

    /// # Safety
    /// `base..base + size` is the mapped retail title image and no title thread runs yet.
    pub(super) unsafe fn install(base: usize, size: usize, info: &pengvin_pe::ImageInfo) {
        // SAFETY: forwarded from caller.
        if let Err(err) = unsafe { verify_loop(base, size, info) } {
            tracing::warn!(error = %err, "title_opt: RT collector prefetch skipped");
            return;
        }
        // SAFETY: verified whole instructions with no external interior branch; no title thread runs yet.
        match unsafe { pengvin_loader::detour::call_stub(base + SITE, &ORIGINAL, stub()) } {
            Ok(()) => tracing::info!(
                lookahead = LOOKAHEAD,
                "title_opt: RT collector prefetch installed (POCKETVIN_TITLE_OPT_RT_PREFETCH=1)"
            ),
            Err(err) => tracing::warn!(error = %err, "title_opt: RT collector prefetch skipped"),
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
mod rt_collector {
    pub(super) unsafe fn install(_base: usize, _size: usize, _info: &pengvin_pe::ImageInfo) {}
}

mod stale_job {
    //! Opt-in stale-object guard for the retail job worker (`+0x27_EFA9`, call `+0x27_EFAC`).
    //! Ported from `recompdev/tequila` v2.0.0 (`stale_job.rs`, GPL-3.0-or-later) with explicit
    //! `extern "win64"` ABI for both Linux (Steam Deck) and Windows (ROG Ally Z1E).

    #[cfg(target_arch = "x86_64")]
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::holds;

    pub(super) const WORKER: usize = 0x27_EFA9;
    #[rustfmt::skip]
    pub(super) const WORKER_CODE: [u8; 32] = [
        0x4C, 0x89, 0xE9,             // mov rcx, r13 (object + 0x10)
        0xE8, 0x8F, 0x5B, 0xD8, 0xFF, // call lock
        0x41, 0x83, 0x7F, 0x0C, 0x03, // cmp dword [r15+0x0c], 3
        0x74, 0x09,                   // je behind method
        0x49, 0x8B, 0x07,             // mov rax, [r15]
        0x4C, 0x89, 0xF9,             // mov rcx, r15
        0xFF, 0x50, 0x08,             // call [rax+8]
        0x4C, 0x89, 0xE9,             // mov rcx, r13
        0xE8, 0xE7, 0xEA, 0xB1, 0x04, // call unlock
    ];
    pub(super) const CALL_AT: usize = 3;
    pub(super) const CALL: [u8; 5] = [0xE8, 0x8F, 0x5B, 0xD8, 0xFF];
    pub(super) const LOCK: usize = 0x4B40;
    pub(super) const LOCK_ENTRY: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
    const CONSTANTS: (usize, usize) = (0x5F4_1000, 0x8A_0C0C);

    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    static TABLES: AtomicUsize = AtomicUsize::new(0);
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    static TABLES_LEN: AtomicUsize = AtomicUsize::new(0);
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    static TITLES_LOCK: AtomicUsize = AtomicUsize::new(0);
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    static BEHIND: AtomicUsize = AtomicUsize::new(0);

    pub(super) fn is_a_lock(entry: &[u8; 8]) -> bool {
        *entry == LOCK_ENTRY || entry[0] == 0xE9 || entry[..2] == [0xFF, 0x25]
    }

    #[cfg(target_arch = "x86_64")]
    extern "win64" fn left_out(lock: usize, table: u64) {
        static LEFT_OUT: AtomicU64 = AtomicU64::new(0);
        let n = LEFT_OUT.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!(
                object = format_args!("{:#x}", lock.wrapping_sub(0x10)),
                table = format_args!("{table:#x}"),
                count = n,
                "title_opt: stale job skipped (object vtable outside .rdata)"
            );
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[unsafe(naked)]
    extern "win64" fn take_lock(_lock: usize) {
        core::arch::naked_asm!(
            "mov rax, [rcx - 0x10]",
            "sub rax, [rip + {tables}]",
            "cmp rax, [rip + {len}]",
            "jae 2f",
            "jmp [rip + {lock}]",
            "2:",
            "mov rdx, [rcx - 0x10]",
            "sub rsp, 0x28",
            "call {said}",
            "add rsp, 0x30",
            "jmp [rip + {behind}]",
            tables = sym TABLES,
            len = sym TABLES_LEN,
            lock = sym TITLES_LOCK,
            said = sym left_out,
            behind = sym BEHIND,
        )
    }

    /// # Safety
    /// `base..base + size` is the mapped retail title image and no title thread runs yet.
    #[cfg(target_arch = "x86_64")]
    pub(super) unsafe fn install(base: usize, size: usize, info: &pengvin_pe::ImageInfo) {
        let rdata_ok = info
            .sections
            .iter()
            .find(|s| s.name == ".rdata")
            .is_some_and(|s| s.rva as usize == CONSTANTS.0 && s.virtual_size as usize == CONSTANTS.1)
            && CONSTANTS.0.checked_add(CONSTANTS.1).is_some_and(|end| end <= size);
        // SAFETY: bounds checked by `holds`.
        let worker_ok = unsafe { holds(base, size, WORKER, &WORKER_CODE) };
        let lock_ok = LOCK.checked_add(LOCK_ENTRY.len()).is_some_and(|end| end <= size)
            && {
                // SAFETY: bounds verified above.
                let slice = unsafe { std::slice::from_raw_parts((base + LOCK) as *const u8, LOCK_ENTRY.len()) };
                let entry: [u8; 8] = slice.try_into().expect("8 bytes");
                is_a_lock(&entry)
            };
        if !rdata_ok || !worker_ok || !lock_ok {
            tracing::warn!(rdata_ok, worker_ok, lock_ok, "title_opt: stale_job guard skipped");
            return;
        }
        TABLES.store(base + CONSTANTS.0, Ordering::Release);
        TABLES_LEN.store(CONSTANTS.1, Ordering::Release);
        TITLES_LOCK.store(base + LOCK, Ordering::Release);
        BEHIND.store(base + WORKER + WORKER_CODE.len(), Ordering::Release);
        // SAFETY: verified direct call; `take_lock` preserves the Win64 frame or skips past unlock.
        match unsafe {
            pengvin_loader::detour::call_site(base + WORKER + CALL_AT, &CALL, take_lock as *const () as usize)
        } {
            Ok(()) => tracing::info!("title_opt: stale_job guard installed (POCKETVIN_TITLE_OPT_STALE_JOB=1)"),
            Err(err) => tracing::warn!(error = %err, "title_opt: stale_job guard skipped"),
        }
    }

    #[cfg(not(target_arch = "x86_64"))]
    pub(super) unsafe fn install(_base: usize, _size: usize, _info: &pengvin_pe::ImageInfo) {}
}

mod script_rate {
    //! Opt-in script-reported frame-rate cap (`+0x3E8_7E6E` -> `+0x3EA_F5D0`, max `60`).
    //! Ported from `recompdev/tequila` v2.0.0 (`script_rate.rs`, GPL-3.0-or-later) with explicit
    //! `extern "win64"` ABI for both Linux (Steam Deck) and Windows (ROG Ally Z1E).

    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::holds;

    pub(super) const ASK_RVA: usize = 0x3E8_7E6E;
    pub(super) const ASK_CALL: [u8; 5] = [0xE8, 0x5D, 0x77, 0x02, 0x00];
    pub(super) const ASK_BYTES: [u8; 14] = [
        0xE8, 0x5D, 0x77, 0x02, 0x00, 0x48, 0x8B, 0x4E, 0x08, 0x48, 0x98, 0x48, 0x89, 0x01,
    ];
    pub(super) const RATE_RVA: usize = 0x3EA_F5D0;
    const RATE_BYTES: [u8; 14] = [
        0x8B, 0x05, 0xD6, 0x8E, 0xA4, 0x05, 0xC5, 0xFA, 0x10, 0x0D, 0x36, 0xA8, 0x2A, 0x02,
    ];
    const FASTEST_MODE: i32 = 60;

    static OWN: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "win64" fn rate() -> i32 {
        static SAID: AtomicBool = AtomicBool::new(false);
        // SAFETY: verified retail function returning `i32` with no arguments (Win64 ABI).
        let asked = unsafe { std::mem::transmute::<usize, unsafe extern "win64" fn() -> i32>(OWN.load(Ordering::Acquire))() };
        let told = asked.min(FASTEST_MODE);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!(told, asked, "title_opt: script_rate capped script-visible FPS");
        }
        told
    }

    /// # Safety
    /// `base..base + size` is the mapped retail title image and no title thread runs yet.
    pub(super) unsafe fn install(base: usize, size: usize) {
        // SAFETY: bounds checked by `holds`.
        let ask_ok = unsafe { holds(base, size, ASK_RVA, &ASK_BYTES) };
        let rate_ok = unsafe { holds(base, size, RATE_RVA, &RATE_BYTES) };
        if !ask_ok || !rate_ok {
            tracing::warn!(ask_ok, rate_ok, "title_opt: script_rate skipped (bounds or byte mismatch)");
            return;
        }
        OWN.store(base + RATE_RVA, Ordering::Release);
        // SAFETY: verified direct call with matching Win64 signature.
        match unsafe { pengvin_loader::detour::call_site(base + ASK_RVA, &ASK_CALL, rate as *const () as usize) } {
            Ok(()) => tracing::info!("title_opt: script_rate cap installed (POCKETVIN_TITLE_OPT_SCRIPT_RATE=1)"),
            Err(err) => tracing::warn!(error = %err, "title_opt: script_rate skipped"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicPtr, AtomicU16, AtomicU32};

    #[repr(C)]
    struct MockProg {
        _pad0: u64,
        prog8: *const u8,
        _pad1: [u8; 0x58],
        hash: u64,
    }

    #[repr(C)]
    struct MockState {
        _hdr: u64,
        content_hash: u64,
    }

    #[repr(C)]
    struct MockDesc {
        prog: *const u8,
        extra: *const u8,
        blend_slot: u16,
        ds_slot: u16,
        rs_slot: u8,
        b15: u8,
        b16: u8,
        b17: u8,
        rtv_and_dsv: [u8; 8],
    }

    const _: () = {
        assert!(std::mem::offset_of!(MockProg, prog8) == 0x08);
        assert!(std::mem::offset_of!(MockProg, hash) == 0x68);
        assert!(std::mem::offset_of!(MockState, content_hash) == 0x08);
        assert!(std::mem::offset_of!(MockDesc, blend_slot) == 0x10);
        assert!(std::mem::offset_of!(MockDesc, ds_slot) == 0x12);
        assert!(std::mem::offset_of!(MockDesc, rs_slot) == 0x14);
        assert!(std::mem::offset_of!(MockDesc, rtv_and_dsv) == 0x18);
        assert!(std::mem::size_of::<MockDesc>() == 0x20);
    };

    fn run_prod_lookup(
        tables: &GuestPsoTables,
        pso_gen: &AtomicU64,
        was_nonempty: &AtomicBool,
        cache: &mut PsoCache,
        desc: &MockDesc,
        orig: impl FnOnce(*const u8, u8) -> usize,
    ) -> usize {
        run_prod_lookup_opts(tables, pso_gen, was_nonempty, false, cache, desc, 0, orig)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_prod_lookup_opts(
        tables: &GuestPsoTables,
        pso_gen: &AtomicU64,
        was_nonempty: &AtomicBool,
        verify_parity: bool,
        cache: &mut PsoCache,
        desc: &MockDesc,
        sync_compile: u8,
        orig: impl FnOnce(*const u8, u8) -> usize,
    ) -> usize {
        let desc_ptr = (desc as *const MockDesc).cast::<u8>();
        let mut access = cache;
        // SAFETY: valid mock tables and descriptor for pure-software unit tests.
        unsafe {
            pso_lookup_with(
                tables,
                pso_gen,
                was_nonempty,
                verify_parity,
                &mut access,
                desc_ptr,
                sync_compile,
                orig,
            )
        }
    }

    #[test]
    fn repeated_pso_hits_protect_the_recent_way_and_check_generation() {
        let mut cache = PsoCache::new();
        let key = PsoKey {
            prog_hash: 1,
            blend_hash: 2,
            ds_hash: 3,
            rs_hash: 4,
            tail_hi: 5,
            tail_lo_gen: 1 << 24,
        };
        let newer = PsoKey { tail_lo_gen: 2 << 24, ..key };
        let newest = PsoKey { tail_lo_gen: 3 << 24, ..key };
        let set = key.set_index();
        assert_eq!(set, newer.set_index());
        cache.insert(set, &key, 11);
        cache.insert(set, &newer, 22);
        assert_eq!(cache.lookup(set, &newer), 22);
        assert_eq!(cache.lookup(set, &key), 11);
        assert_eq!(cache.lookup(set, &key), 11);
        cache.insert(set, &newest, 33);
        assert_eq!(cache.lookup(set, &newer), 0);
        assert_eq!(cache.lookup(set, &newest), 33);
        assert_eq!(cache.lookup(set, &key), 11);
    }

    #[test]
    fn pso_tables_fit_checks_all_ranges() {
        assert!(!pso_tables_fit(0));
        assert!(!pso_tables_fit(DS_FALLBACK_RVA + 1));
        assert!(pso_tables_fit(DS_FALLBACK_RVA + 2));
    }

    #[test]
    fn lifo_state_slot_recycle_misses_and_returns_new_pso() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0xDEAD_BEE0);
        let ds_fallback = AtomicU16::new(0);
        let blend_a = MockState { _hdr: 0, content_hash: 0x1111_2222_3333_4444 };
        let blend_b = MockState { _hdr: 0, content_hash: 0xAAAA_BBBB_CCCC_DDDD };
        let ds_a = MockState { _hdr: 0, content_hash: 0x5555_6666_7777_8888 };
        let rs_a = MockState { _hdr: 0, content_hash: 0x9999_0000_1111_2222 };
        let rs_b = MockState { _hdr: 0, content_hash: 0xCAFE_BABE_DEAD_F00D };
        let blend_tbl: [AtomicPtr<u8>; 4] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 4];
        let ds_tbl: [AtomicPtr<u8>; 4] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 4];
        let rs_tbl: [AtomicPtr<u8>; 4] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 4];
        blend_tbl[1].store((&blend_a as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        ds_tbl[2].store((&ds_a as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        rs_tbl[3].store((&rs_a as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x7777_8888_9999_AAAA };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 1,
            ds_slot: 2,
            rs_slot: 3,
            b15: 0x12,
            b16: 0x34,
            b17: 0x56,
            rtv_and_dsv: [1, 2, 3, 4, 5, 6, 7, 1],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr().cast(),
            ds_tbl: ds_tbl.as_ptr().cast(),
            rs_tbl: rs_tbl.as_ptr().cast(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();
        let calls = Cell::new(0usize);

        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| { calls.set(calls.get() + 1); 0x1000 }), 0x1000);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| { calls.set(calls.get() + 1); 0x9999 }), 0x1000);
        assert_eq!(calls.get(), 1);
        blend_tbl[1].store((&blend_b as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| { calls.set(calls.get() + 1); 0x2000 }), 0x2000);
        rs_tbl[3].store((&rs_b as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| { calls.set(calls.get() + 1); 0x3000 }), 0x3000);
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn exact_state_slot_bounds_delegate_without_oob_read() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0x1111_0000);
        let ds_fallback = AtomicU16::new((DS_TBL_CAP - 1) as u16);
        let blend = MockState { _hdr: 0, content_hash: 0x10 };
        let ds = MockState { _hdr: 0, content_hash: 0x20 };
        let rs = MockState { _hdr: 0, content_hash: 0x30 };
        let mut blend_tbl = vec![std::ptr::null::<u8>(); BLEND_TBL_CAP];
        let mut ds_tbl = vec![std::ptr::null::<u8>(); DS_TBL_CAP];
        let mut rs_tbl = vec![std::ptr::null::<u8>(); RS_TBL_CAP];
        blend_tbl[BLEND_TBL_CAP - 1] = (&blend as *const MockState).cast();
        ds_tbl[DS_TBL_CAP - 1] = (&ds as *const MockState).cast();
        rs_tbl[RS_TBL_CAP - 1] = (&rs as *const MockState).cast();
        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x40 };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();
        let max_valid = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: (BLEND_TBL_CAP - 1) as u16,
            ds_slot: (DS_TBL_CAP - 1) as u16,
            rs_slot: (RS_TBL_CAP - 1) as u8,
            b15: 0,
            b16: 0,
            b17: 0,
            rtv_and_dsv: [0, 0, 0, 0, 0, 0, 0, 1],
        };
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &max_valid, |_, _| 0x4200), 0x4200);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &max_valid, |_, _| 0x9999), 0x4200);
        for (i, d) in [
            MockDesc { blend_slot: BLEND_TBL_CAP as u16, ..max_valid },
            MockDesc { ds_slot: DS_TBL_CAP as u16, ..max_valid },
            MockDesc { rs_slot: RS_TBL_CAP as u8, ..max_valid },
        ]
        .iter()
        .enumerate()
        {
            assert!(unsafe { tables.extract_key((d as *const MockDesc).cast(), 1) }.is_none(), "case {i}");
            assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, d, |_, _| 0x5000 + i), 0x5000 + i);
        }
        ds_fallback.store(DS_TBL_CAP as u16, Ordering::Relaxed);
        let oob_fb = MockDesc { rtv_and_dsv: [0; 8], ..max_valid };
        assert!(unsafe { tables.extract_key((&oob_fb as *const MockDesc).cast(), 1) }.is_none());
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &oob_fb, |_, _| 0x6000), 0x6000);
    }

    #[test]
    fn teardown_generation_invalidates_even_under_table_address_aba_and_concurrent_miss() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0xABCD_0000);
        let ds_fallback = AtomicU16::new(0);
        let blend = MockState { _hdr: 0, content_hash: 0x101 };
        let ds = MockState { _hdr: 0, content_hash: 0x202 };
        let rs = MockState { _hdr: 0, content_hash: 0x303 };
        let blend_tbl = [(&blend as *const MockState).cast::<u8>()];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];
        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x404 };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 0,
            ds_slot: 0,
            rs_slot: 0,
            b15: 0x05,
            b16: 0x06,
            b17: 0x07,
            rtv_and_dsv: [0; 8],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();

        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xA001), 0xA001);
        bump_pso_gen(&pso_gen);
        bump_pso_gen(&pso_gen);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xB002), 0xB002);
        bump_pso_gen(&pso_gen);
        let p3 = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            bump_pso_gen(&pso_gen);
            0xDEAD_F001
        });
        assert_eq!(p3, 0xDEAD_F001);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xC003), 0xC003);
        table_cap.store(0, Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0), 0);
        table_cap.store(1024, Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xD004), 0xD004);
    }

    #[test]
    fn custom_vtx_decl_and_null_state_entries_delegate_without_caching() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0x1234_0000);
        let ds_fallback = AtomicU16::new(0);
        let blend = MockState { _hdr: 0, content_hash: 0x11 };
        let ds = MockState { _hdr: 0, content_hash: 0x22 };
        let rs = MockState { _hdr: 0, content_hash: 0x33 };
        let blend_tbl = [AtomicPtr::new((&blend as *const MockState).cast::<u8>().cast_mut())];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];
        let mut prog8_buf = [0u8; 0x60];
        prog8_buf[0x56] = 0x00;
        let prog = MockProg { _pad0: 0, prog8: prog8_buf.as_ptr(), _pad1: [0; 0x58], hash: 0x44 };
        let extra_dummy: u64 = 1;
        let mut desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: (&extra_dummy as *const u64).cast(),
            blend_slot: 0,
            ds_slot: 0,
            rs_slot: 0,
            b15: 0x81,
            b16: 0x02,
            b17: 0x03,
            rtv_and_dsv: [0, 0, 0, 0, 0, 0, 0, 1],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr().cast(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();
        let calls = Cell::new(0usize);

        for expected in [0x5001, 0x5002] {
            let p = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
                calls.set(calls.get() + 1);
                expected
            });
            assert_eq!(p, expected);
        }
        assert_eq!(calls.get(), 2);

        desc.extra = std::ptr::null();
        blend_tbl[0].store(std::ptr::null_mut(), Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| { calls.set(calls.get() + 1); 0x6001 }), 0x6001);
        blend_tbl[0].store((&blend as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| { calls.set(calls.get() + 1); 0x7001 }), 0x7001);
        desc.b15 = 0x01;
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| { calls.set(calls.get() + 1); 0x9999 }), 0x7001);
        assert_eq!(calls.get(), 4);
    }

    #[test]
    fn sync_compile_bypasses_pso_cache_and_verify_mode_detects_parity() {
        let table_cap = AtomicU32::new(64);
        let table_ptr = AtomicUsize::new(0x1000_0000);
        let ds_fallback = AtomicU16::new(0);
        let blend = MockState { _hdr: 0, content_hash: 0xAA };
        let ds = MockState { _hdr: 0, content_hash: 0xBB };
        let rs = MockState { _hdr: 0, content_hash: 0xCC };
        let blend_tbl = [(&blend as *const MockState).cast::<u8>()];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];
        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0xDD };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 0,
            ds_slot: 0,
            rs_slot: 0,
            b15: 0,
            b16: 0,
            b17: 0,
            rtv_and_dsv: [0; 8],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();
        let calls = Cell::new(0usize);

        assert_eq!(run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 1, |_, sc| { assert_eq!(sc, 1); calls.set(calls.get() + 1); 0x5501 }), 0x5501);
        assert_eq!(run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 0, |_, sc| { assert_eq!(sc, 0); calls.set(calls.get() + 1); 0x4401 }), 0x4401);
        assert_eq!(run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 1, |_, sc| { assert_eq!(sc, 1); calls.set(calls.get() + 1); 0x5502 }), 0x5502);
        assert_eq!(calls.get(), 3);

        let ok_before = PSO_PARITY_OK.load(Ordering::Relaxed);
        let mis_before = PSO_PARITY_MISMATCH.load(Ordering::Relaxed);
        assert_eq!(run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, true, &mut cache, &desc, 0, |_, _| 0x4401), 0x4401);
        assert_eq!(PSO_PARITY_OK.load(Ordering::Relaxed), ok_before + 1);
        assert_eq!(run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, true, &mut cache, &desc, 0, |_, _| 0x9999), 0x9999);
        assert_eq!(PSO_PARITY_MISMATCH.load(Ordering::Relaxed), mis_before + 1);

        let gen_before_empty = load_pso_gen(&pso_gen);
        table_cap.store(0, Ordering::Release);
        assert_eq!(run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 1, |_, sc| { assert_eq!(sc, 1); 0x5503 }), 0x5503);
        assert!(!was_nonempty.load(Ordering::Acquire));
        assert!(load_pso_gen(&pso_gen) > gen_before_empty);
        table_cap.store(64, Ordering::Release);
        assert_eq!(run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 0, |_, sc| { assert_eq!(sc, 0); 0x6601 }), 0x6601);
    }

    #[test]
    fn nested_lookup_and_concurrent_teardown_never_panic_or_return_stale() {
        let table_cap = AtomicU32::new(128);
        let table_ptr = AtomicUsize::new(0x2000_0000);
        let ds_fallback = AtomicU16::new(0);
        let blend = MockState { _hdr: 0, content_hash: 0x101 };
        let ds = MockState { _hdr: 0, content_hash: 0x202 };
        let rs = MockState { _hdr: 0, content_hash: 0x303 };
        let blend_tbl = [(&blend as *const MockState).cast::<u8>()];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];
        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x404 };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 0,
            ds_slot: 0,
            rs_slot: 0,
            b15: 0,
            b16: 0,
            b17: 0,
            rtv_and_dsv: [0; 8],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let desc_ptr = (&desc as *const MockDesc).cast::<u8>();

        let outer = unsafe {
            pso_lookup_with(&tables, &pso_gen, &was_nonempty, false, &mut TlsPsoCache, desc_ptr, 0, |d, sc| {
                // SAFETY: re-entrant call with the same valid mock tables and descriptor.
                let inner = unsafe {
                    pso_lookup_with(&tables, &pso_gen, &was_nonempty, false, &mut TlsPsoCache, d, sc, |_, _| 0x7777)
                };
                assert_eq!(inner, 0x7777);
                0x8888
            })
        };
        assert_eq!(outer, 0x8888);

        struct SyncPtr<T>(*const T);
        unsafe impl<T> Send for SyncPtr<T> {}
        unsafe impl<T> Sync for SyncPtr<T> {}
        let t_ptr = SyncPtr(&tables);
        let d_ptr = SyncPtr(desc_ptr);
        let g_ptr = SyncPtr(&pso_gen);
        let w_ptr = SyncPtr(&was_nonempty);
        let stop = AtomicBool::new(false);
        let s_ptr = SyncPtr(&stop);

        let start_barrier = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                let (t_ref, d_ref, g_ref, w_ref, s_ref, bar) = (&t_ptr, &d_ptr, &g_ptr, &w_ptr, &s_ptr, &start_barrier);
                scope.spawn(move || {
                    let tables = unsafe { &*t_ref.0 };
                    let pso_gen = unsafe { &*g_ref.0 };
                    let was_nonempty = unsafe { &*w_ref.0 };
                    let stop = unsafe { &*s_ref.0 };
                    bar.wait();
                    let mut iters = 0usize;
                    while iters == 0 || !stop.load(Ordering::Acquire) {
                        let gen_before = load_pso_gen(pso_gen);
                        let got = unsafe {
                            pso_lookup_with(tables, pso_gen, was_nonempty, false, &mut TlsPsoCache, d_ref.0, 0, |_, _| {
                                (load_pso_gen(pso_gen) as usize) | 0x1_0000
                            })
                        };
                        let returned_gen = (got & !0x1_0000) as u64;
                        assert!(returned_gen >= gen_before);
                        iters += 1;
                    }
                    assert!(iters > 0);
                });
            }
            start_barrier.wait();
            for _ in 0..500 {
                bump_pso_gen(&pso_gen);
                std::thread::yield_now();
            }
            stop.store(true, Ordering::Release);
        });
        let final_gen = load_pso_gen(&pso_gen);
        let post = unsafe {
            pso_lookup_with(&tables, &pso_gen, &was_nonempty, false, &mut TlsPsoCache, desc_ptr, 0, |_, _| {
                (load_pso_gen(&pso_gen) as usize) | 0x1_0000
            })
        };
        assert_eq!((post & !0x1_0000) as u64, final_gen);
    }

    fn decode_all(code: &[u8], ip: u64) -> Vec<(u64, x86::Insn)> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos < code.len() {
            let ins = x86::decode(&code[pos..], ip + pos as u64)
                .unwrap_or_else(|| panic!("invalid instruction at {:#x}: {:02x?}", ip + pos as u64, &code[pos..]));
            out.push((ip + pos as u64, ins));
            pos += ins.len;
        }
        out
    }

    /// `nop`, `xchg ax, ax` (`66 90`) or `nop r/m` (`0F 1F /0`).
    fn is_nop(ins: &x86::Insn) -> bool {
        (ins.map == 0 && ins.opcode == 0x90 && ins.rex & 1 == 0) || (ins.map == 1 && ins.opcode == 0x1f)
    }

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
    fn cas_sites_are_disjoint() {
        let mut ranges: Vec<(usize, usize)> = CAS_SITES
            .iter()
            .map(|s| {
                assert_eq!(s.expected.len(), s.patch.len(), "{:#x}", s.lea_rva);
                assert!(!s.expected.is_empty());
                (s.span_rva, s.span_rva + s.expected.len())
            })
            .collect();
        ranges.sort_unstable();
        for pair in ranges.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "overlapping CAS sites: {pair:?}");
        }
    }

    #[test]
    fn defaults_stay_off() {
        assert!(!pengvin_apu::title_opt_enabled());
        assert!(!pengvin_apu::title_opt_div4_enabled());
        assert!(!pengvin_apu::title_opt_fast_scan_enabled());
        assert!(!pengvin_apu::title_opt_cas_add_enabled());
        assert!(!pengvin_apu::title_opt_pso_cache_enabled());
        assert!(!pengvin_apu::title_opt_pso_verify_enabled());
        assert!(!pengvin_apu::title_opt_rt_prefetch_enabled());
        assert!(!pengvin_apu::title_opt_stale_job_enabled());
        assert!(!pengvin_apu::title_opt_script_rate_enabled());
    }

    #[test]
    fn decoder_reads_the_templates_it_guards() {
        let c = x86::decode(&[0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00], 0).unwrap();
        assert_eq!((c.len, c.lock, c.map, c.opcode), (6, true, 1, 0xB1));
        assert_eq!(c.memory(&[0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00]), Some((Some(13), None, 1, 0)));
        assert_eq!(x86::decode(&[0x75, 0xED], 0x100).unwrap().target, Some(0x100 + 2 - 0x13));
        assert_eq!(x86::decode(&[0xE8, 0x10, 0, 0, 0], 0x100).unwrap().target, Some(0x115));
        assert_eq!(x86::decode(&[0x0F, 0x86, 0xF0, 0xFF, 0xFF, 0xFF], 0x100).unwrap().target, Some(0xF6));
        assert_eq!(x86::decode(&[0xEB, 0x00], 0x10).unwrap().target, Some(0x12));
        assert_eq!(x86::decode(&[0xE2, 0xFE], 0x10).unwrap().target, Some(0x10));
        assert_eq!(x86::decode(&[0xFF, 0x25, 0, 0, 0, 0], 0).unwrap().target, None);
        assert_eq!(x86::decode(&[0xFF, 0x25, 0, 0, 0, 0], 0).unwrap().len, 6);
        assert_eq!(x86::decode(&[0x48, 0xB8, 1, 2, 3, 4, 5, 6, 7, 8], 0).unwrap().len, 10);
        assert_eq!(x86::decode(&[0x48, 0x8B, 0x44, 0x24, 0x20], 0).unwrap().len, 5);
        assert_eq!(x86::decode(&[0x48, 0x8B, 0x05, 0, 0, 0, 0], 0).unwrap().len, 7);
        assert_eq!(x86::decode(&[0x66, 0x81, 0xC1, 0x34, 0x12], 0).unwrap().len, 5);
        assert_eq!(x86::decode(&[0xF6, 0xC1, 0x01], 0).unwrap().len, 3);
        assert_eq!(x86::decode(&[0xF6, 0xD1], 0).unwrap().len, 2);
        assert_eq!(x86::decode(&[0xC5, 0xF8, 0x77], 0).unwrap().len, 3);
        assert_eq!(x86::decode(&[0xC4, 0xE3, 0x7D, 0x18, 0xC1, 0x01], 0).unwrap().len, 6);
        assert_eq!(x86::decode(&[0x62, 0xF1, 0x7C, 0x48, 0x10, 0x44, 0x24, 0x01], 0).unwrap().len, 8);
        assert_eq!(x86::decode(&[0x0F, 0x18, 0x4C, 0xF7, 0x60], 0).unwrap().len, 5);
        assert_eq!(x86::decode(&[0x06], 0), None);
        assert_eq!(x86::decode(&[0x8E, 0xB2], 0), None);
        assert_eq!(x86::decode(&[0xE8, 0x10, 0], 0), None);
        assert_eq!(x86::decode(&[0x66; 15], 0), None);
    }

    #[test]
    fn all_44_cas_sites_decode_cleanly_and_match_verified_templates() {
        assert_eq!(CAS_SITES.len(), 44);
        let (mut add_n, mut xadd_n, mut nocmp_n) = (0usize, 0usize, 0usize);
        for site in &CAS_SITES {
            let at = site.lea_rva;
            assert_eq!(site.expected.len(), site.patch.len(), "len mismatch at {at:#x}");
            assert!(site.delta == 0x0400_0000 || site.delta == -0x0400_0000);
            let span = site.span_rva as u64;
            let exp = decode_all(site.expected, span);
            let exp_bytes = |ip: u64| &site.expected[(ip - span) as usize..];
            let &(cmpxchg_ip, cmpxchg) = exp
                .iter()
                .find(|(_, i)| i.map == 1 && i.opcode == 0xB1 && i.lock)
                .expect("expected lock cmpxchg");
            let &(lea_ip, lea) = exp
                .iter()
                .find(|(ip, i)| i.map == 0 && i.opcode == 0x8D && *ip == site.lea_rva as u64)
                .expect("expected lea at lea_rva");
            let &(_, jne) = exp.last().unwrap();
            assert_eq!((jne.map, jne.opcode), (0, 0x75), "jne at {at:#x}");
            assert_eq!(jne.target, Some(site.lea_rva as u64), "jne must jump back to lea_rva at {at:#x}");
            let cmpxchg_mem = cmpxchg.memory(exp_bytes(cmpxchg_ip)).unwrap();
            let lea_mem = lea.memory(exp_bytes(lea_ip)).unwrap();
            let lea_dst = ((lea.modrm(exp_bytes(lea_ip)).unwrap() >> 3) & 7) | ((lea.rex & 4) << 1);

            let pat = decode_all(site.patch, span);
            let pat_bytes = |ip: u64| &site.patch[(ip - span) as usize..];
            let reg = |(ip, i): (u64, x86::Insn)| ((i.modrm(pat_bytes(ip)).unwrap() >> 3) & 7) | ((i.rex & 4) << 1);
            let atomic = match site.kind {
                CasPatchKind::DirectAdd => {
                    add_n += 1;
                    let (ip, add) = pat[0];
                    assert_eq!((add.map, add.opcode, add.lock), (0, 0x81, true), "lock add at {at:#x}");
                    assert_eq!(reg(pat[0]), 0, "/0 = add at {at:#x}");
                    assert_eq!(add.imm_len, 4);
                    assert_eq!(add.imm(pat_bytes(ip)) as i32, site.delta);
                    assert!(pat[1..].iter().all(|(_, i)| is_nop(i)), "trailing nops at {at:#x}");
                    pat[0]
                }
                CasPatchKind::XaddFull | CasPatchKind::XaddNoCmp => {
                    let (ip0, mov) = pat[0];
                    assert_eq!((mov.map, mov.opcode, mov.rex), (0, 0xB8, 0), "mov eax, imm32 at {at:#x}");
                    assert_eq!(mov.imm(pat_bytes(ip0)) as i32, site.delta);
                    let (_, xadd) = pat[1];
                    assert_eq!((xadd.map, xadd.opcode, xadd.lock), (1, 0xC1, true), "lock xadd at {at:#x}");
                    assert_eq!(reg(pat[1]), 0, "xadd source eax at {at:#x}");
                    let (ip2, mov_ecx) = pat[2];
                    assert_eq!((mov_ecx.map, mov_ecx.opcode, mov_ecx.rex), (0, 0x89, 0));
                    assert_eq!(mov_ecx.modrm(pat_bytes(ip2)), Some(0xC1), "mov ecx, eax at {at:#x}");
                    let (ip3, pat_lea) = pat[3];
                    assert_eq!((pat_lea.map, pat_lea.opcode), (0, 0x8D));
                    assert_eq!(reg(pat[3]), lea_dst, "lea dst reg mismatch at {at:#x}");
                    assert_eq!(pat_lea.memory(pat_bytes(ip3)), Some(lea_mem), "lea operand mismatch at {at:#x}");
                    let nops_from = if site.kind == CasPatchKind::XaddFull {
                        xadd_n += 1;
                        let (ip4, cmp) = pat[4];
                        assert_eq!((cmp.map, cmp.opcode, cmp.rex), (0, 0x39, 0));
                        assert_eq!(cmp.modrm(pat_bytes(ip4)), Some(0xC1), "cmp ecx, eax at {at:#x}");
                        5
                    } else {
                        nocmp_n += 1;
                        assert_eq!(site.lea_rva, 0x0325_B229);
                        4
                    };
                    assert!(pat[nops_from..].iter().all(|(_, i)| is_nop(i)), "trailing nops at {at:#x}");
                    pat[1]
                }
            };
            let (ip, ins) = atomic;
            assert_eq!(ins.memory(pat_bytes(ip)), Some(cmpxchg_mem), "mem operand mismatch at {at:#x}");
        }
        assert_eq!((add_n, xadd_n, nocmp_n), (12, 31, 1));
    }

    #[test]
    fn cas_interior_branch_checker_rejects_external_jump_into_span() {
        let site = &CAS_SITES[0];
        let sec_rva = site.span_rva as u32;
        let mut sec = site.expected.to_vec();
        let jmp_ip = site.span_rva + sec.len();
        let target = site.span_rva + 3;
        let rel32 = (target as isize - (jmp_ip as isize + 5)) as i32;
        sec.push(0xE9);
        sec.extend_from_slice(&rel32.to_le_bytes());

        let clean_end = sec_rva + site.expected.len() as u32;
        assert!(
            verify_cas_spans_no_interior_targets(
                &[(sec_rva, &sec)],
                &[(sec_rva, clean_end, 0)],
                &[],
                std::slice::from_ref(site),
            )
            .is_ok()
        );

        let full_end = sec_rva + sec.len() as u32;
        assert!(
            verify_cas_spans_no_interior_targets(
                &[(sec_rva, &sec)],
                &[(sec_rva, clean_end, 0), (clean_end, full_end, 0)],
                &[],
                std::slice::from_ref(site),
            )
            .is_err()
        );

        let inside = sec_rva + 4;
        assert!(
            verify_cas_spans_no_interior_targets(
                &[(sec_rva, &sec)],
                &[(inside, clean_end, 0)],
                &[],
                std::slice::from_ref(site),
            )
            .is_err()
        );
        assert!(
            verify_cas_spans_no_interior_targets(
                &[(sec_rva, &sec)],
                &[(sec_rva, clean_end, 0)],
                &[(inside, clean_end)],
                std::slice::from_ref(site),
            )
            .is_err()
        );
    }

    #[test]
    fn a_check_in_parts_covers_every_entry_and_returns_the_first_finding() {
        let entries: Vec<usize> = (0..CHECK_PART * 5 + 3).collect();
        let last = entries.len() - 1;
        let finds = |bad: &[usize]| {
            let seen = std::sync::atomic::AtomicUsize::new(0);
            let result = check_in_parts(&entries, |run| {
                for entry in run {
                    seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if bad.contains(entry) {
                        return Err(format!("{entry}"));
                    }
                }
                Ok(())
            });
            (result, seen.into_inner())
        };
        assert_eq!(finds(&[]), (Ok(()), entries.len()));
        assert_eq!(finds(&[last]).0, Err(format!("{last}")));
        assert_eq!(finds(&[last, CHECK_PART * 2, 7]).0, Err("7".into()));
        assert_eq!(finds(&[last, CHECK_PART * 2]).0, Err(format!("{}", CHECK_PART * 2)));
        assert_eq!(check_in_parts(&[] as &[usize], |_| Ok(())), Ok(()));
    }

    #[test]
    fn scan_4da9ec0_body_decodes_to_the_proven_loops() {
        let insns = decode_all(&SCAN_4DA9EC0_FULL_BODY, SCAN_4DA9EC0_RVA as u64);
        let mut displaced = 0;
        for (_, i) in insns.iter().take(3) {
            displaced += i.len;
            assert_eq!(i.target, None);
        }
        assert_eq!(displaced, SCAN_4DA9EC0_PROLOGUE.len());
        let calls: Vec<u64> = insns
            .iter()
            .filter(|(_, i)| i.map == 0 && i.opcode == 0xE8)
            .map(|(_, i)| i.target.unwrap())
            .collect();
        assert_eq!(calls, [SCAN_4DA9EC0_SETUP_RVA as u64, SCAN_4DA9EC0_CB_RVA as u64, SCAN_4DA9EC0_CB_RVA as u64]);
        let end = (SCAN_4DA9EC0_RVA + SCAN_4DA9EC0_FULL_BODY.len()) as u64;
        for (_, i) in &insns {
            if let Some(t) = i.target {
                if i.opcode != 0xE8 {
                    assert!(t >= (SCAN_4DA9EC0_RVA + SCAN_4DA9EC0_PROLOGUE.len()) as u64 && t < end);
                }
            }
        }
        assert_eq!(insns.last().unwrap().1.opcode, 0xC3);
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

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn rt_collector_prefetch_hint_stays_in_the_selected_segment() {
        const RSP: u8 = 4;
        const RCX: u8 = 1;
        const RDI: u8 = 7;
        const R14: u8 = 14;
        let code = rt_collector::stub();
        let instructions = decode_all(code, 0);
        let reg = |(at, ins): &(u64, x86::Insn)| {
            ((ins.modrm(&code[*at as usize..]).unwrap() >> 3) & 7) | ((ins.rex & 4) << 1)
        };
        let mem = |(at, ins): &(u64, x86::Insn)| ins.memory(&code[*at as usize..]);

        let store = instructions.first().unwrap();
        assert_eq!((store.1.map, store.1.opcode, store.1.rex & 8), (0, 0x89, 8));
        assert_eq!(mem(store), Some((Some(RSP), None, 1, 0xa8)));
        assert_eq!(reg(store), RCX);
        let (last_at, last) = instructions.last().unwrap();
        assert_eq!((last.map, last.opcode), (0, 0xc3), "ret");
        assert_eq!(*last_at as usize + last.len, code.len());

        let hint = instructions
            .iter()
            .find(|(at, ins)| {
                ins.map == 1
                    && ins.opcode == 0x18
                    && (ins.modrm(&code[*at as usize..]).unwrap() >> 3) & 7 == 1
            })
            .unwrap();
        assert_eq!(mem(hint), Some((Some(RDI), Some(R14), 8, 96)));
        let restore_at = hint.0 + hint.1.len as u64;
        let restore = instructions.iter().find(|i| i.0 == restore_at).unwrap();
        assert_eq!((restore.1.map, restore.1.opcode, restore.1.rex & 8), (0, 0x8b, 8));
        assert_eq!(mem(restore), Some((Some(RSP), None, 1, 0xa8)));
        assert_eq!(reg(restore), RCX);
        let guards: Vec<_> = instructions
            .iter()
            .filter(|(_, i)| (i.map == 0 && i.opcode == 0x76) || (i.map == 1 && i.opcode == 0x86))
            .collect();
        assert_eq!(guards.len(), 2);
        assert!(guards.iter().all(|(_, i)| i.target == Some(restore_at)));
        assert_eq!(instructions.iter().filter(|(_, i)| i.target.is_some()).count(), 2);
    }

    #[test]
    fn stale_job_and_script_rate_sites_match_retail_layout() {
        let rel = |from: usize, call: &[u8]| {
            assert_eq!(call[0], 0xE8);
            (from + 5).wrapping_add_signed(i32::from_le_bytes(call[1..5].try_into().unwrap()) as isize)
        };
        // stale_job call targets LOCK (+0x4B40), unlock targets +0x4D9_DAB0, state 3 skips method.
        assert_eq!(&stale_job::WORKER_CODE[stale_job::CALL_AT..][..5], &stale_job::CALL);
        assert_eq!(rel(stale_job::WORKER + stale_job::CALL_AT, &stale_job::CALL), stale_job::LOCK);
        assert_eq!(rel(stale_job::WORKER + 27, &stale_job::WORKER_CODE[27..]), 0x4D9_DAB0);
        assert_eq!(&stale_job::WORKER_CODE[13..15], &[0x74, 9]);
        assert_eq!(&stale_job::WORKER_CODE[15 + 9..][..3], &stale_job::WORKER_CODE[..3]);
        assert!(stale_job::is_a_lock(&stale_job::LOCK_ENTRY));
        assert!(stale_job::is_a_lock(&[0xE9, 1, 2, 3, 4, 0xCC, 0xCC, 0xCC]));
        assert!(stale_job::is_a_lock(&[0xFF, 0x25, 0, 0, 0, 0, 1, 2]));
        assert!(!stale_job::is_a_lock(&[0xFF, 0x15, 0, 0, 0, 0, 1, 2]));
        assert!(!stale_job::is_a_lock(&[0xCC; 8]));

        // script_rate call matches ASK_BYTES prefix and targets RATE_RVA (+0x3EA_F5D0).
        assert_eq!(&script_rate::ASK_BYTES[..5], &script_rate::ASK_CALL);
        assert_eq!(rel(script_rate::ASK_RVA, &script_rate::ASK_CALL), script_rate::RATE_RVA);
    }
}
