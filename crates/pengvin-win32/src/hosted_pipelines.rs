//! Keeps the compute pipelines of the DLLs we host (AMD's upscaler and frame generation), in memory and in a file.
//!
//! Why: the Windows driver has no shader files of its own, and these DLLs hand over no pipeline cache, so all their
//! shaders were compiled again at each start and at each change of the upscaler's quality, with the title standing still.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

type Find = unsafe extern "C" fn(usize, *const std::ffi::c_char) -> *const c_void;
type Create = unsafe extern "C" fn(usize, *const Info, *const c_void, *mut u64) -> i32;
type Data = unsafe extern "C" fn(usize, u64, *mut usize, *mut c_void) -> i32;

/// `VkPipelineCacheCreateInfo`.
#[repr(C)]
struct Info {
    kind: i32,
    next: *const c_void,
    flags: u32,
    size: usize,
    data: *const c_void,
}

struct Kept {
    device: usize,
    cache: u64,
    data: Data,
    /// Bytes the file held; a cache that did not grow is not written again.
    held: AtomicU64,
}

static KEPT: OnceLock<Option<Kept>> = OnceLock::new();
static MADE: AtomicU64 = AtomicU64::new(0);
static SAVING: AtomicBool = AtomicBool::new(false);

fn file() -> PathBuf {
    pengvin_core::paths::cache_home().join("upscaler-pipelines.bin")
}

/// The file's content, if it is whole. The driver itself passes over what another driver or card wrote.
fn whole(file: &[u8]) -> Option<&[u8]> {
    let (sum, data) = file.split_at_checked(32)?;
    (Sha256::digest(data).as_slice() == sum).then_some(data)
}

/// The cache for `device`'s pipelines; `None` where it could not be made or for a second device.
///
/// # Safety
/// `find` is the driver's `vkGetDeviceProcAddr` and `device` its live device, which lives as long as the program.
pub(crate) unsafe fn cache(device: usize, find: Find) -> Option<u64> {
    let kept = KEPT
        .get_or_init(|| {
            // SAFETY: names of core commands; the caller's `find` and `device`.
            let (create, data) = unsafe { (find(device, c"vkCreatePipelineCache".as_ptr()), find(device, c"vkGetPipelineCacheData".as_ptr())) };
            if create.is_null() || data.is_null() {
                return None;
            }
            // SAFETY: the signatures of the commands asked for.
            let (create, data) = unsafe { (std::mem::transmute::<*const c_void, Create>(create), std::mem::transmute::<*const c_void, Data>(data)) };
            let file = std::fs::read(file()).unwrap_or_default();
            let old = whole(&file).unwrap_or_default();
            let info = Info { kind: 17, next: std::ptr::null(), flags: 0, size: old.len(), data: old.as_ptr().cast() };
            let mut cache = 0;
            // SAFETY: `info` and `old` live through the call.
            let result = unsafe { create(device, &info, std::ptr::null(), &mut cache) };
            if result != 0 || cache == 0 {
                tracing::warn!(result, "upscaler: its finished shaders are not kept between starts");
                return None;
            }
            // What the driver took of the file, not the file's size: another driver's content is passed over, and measured
            // against that the new shaders were never written, so each start made them all again.
            let mut taken = 0;
            // SAFETY: the live device's cache; a null pointer asks for the size.
            if unsafe { data(device, cache, &mut taken, std::ptr::null_mut()) } != 0 {
                taken = 0;
            }
            tracing::info!(file_kib = old.len() / 1024, taken_kib = taken / 1024, "upscaler and frame generation: their finished shaders are kept between starts");
            Some(Kept { device, cache, data, held: AtomicU64::new(taken as u64) })
        })
        .as_ref()?;
    (kept.device == device).then_some(kept.cache)
}

/// Pipelines went into the cache: they are written to the file once no more came for a while.
pub(crate) fn made() {
    MADE.fetch_add(1, Ordering::AcqRel);
    if SAVING.swap(true, Ordering::AcqRel) {
        return;
    }
    let saver = std::thread::Builder::new().name("upscaler-shaders".into()).spawn(|| {
        let mut seen = 0;
        loop {
            let now = MADE.load(Ordering::Acquire);
            if now == seen {
                break;
            }
            seen = now;
            std::thread::sleep(Duration::from_secs(1));
        }
        // What comes from here on starts a saver of its own.
        SAVING.store(false, Ordering::Release);
        if let Err(error) = save() {
            tracing::warn!(%error, "upscaler: its finished shaders could not be kept for the next start");
        }
    });
    if saver.is_err() {
        SAVING.store(false, Ordering::Release);
    }
}

fn save() -> std::io::Result<()> {
    let Some(kept) = KEPT.get().and_then(Option::as_ref) else { return Ok(()) };
    let mut size = 0;
    // SAFETY: the live device's cache; a null pointer asks for the size.
    if unsafe { (kept.data)(kept.device, kept.cache, &mut size, std::ptr::null_mut()) } != 0 || size as u64 <= kept.held.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut data = vec![0u8; size];
    // SAFETY: `data` holds `size` bytes.
    if unsafe { (kept.data)(kept.device, kept.cache, &mut size, data.as_mut_ptr().cast()) } != 0 {
        return Ok(());
    }
    data.truncate(size);
    let path = file();
    let folder = path.parent().unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    std::io::Write::write_all(&mut new, &Sha256::digest(&data))?;
    std::io::Write::write_all(&mut new, &data)?;
    new.persist(&path).map_err(|error| error.error)?;
    kept.held.store(size as u64, Ordering::Release);
    Ok(())
}
