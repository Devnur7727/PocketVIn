//! Apex NR on Windows is loaded by Windows and takes Vulkan's functions from Windows' `vulkan-1.dll` itself, past
//! `vk_thunk`: its shaders were compiled again at each start. Its `GetProcAddress` is ours here, which gives it
//! Windows' answers but for the function that makes compute shaders; that one goes through the shaders kept on disk.

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

use pengvin_linux::winapi;

type Lookup = unsafe extern "system" fn(usize, *const c_char) -> *const c_void;

static INSTANCE: AtomicUsize = AtomicUsize::new(0);
static DEVICE: AtomicUsize = AtomicUsize::new(0);

/// Windows' answer for `name`, or ours in its place.
unsafe fn ours(name: *const c_char, found: *const c_void) -> *const c_void {
    if found.is_null() {
        return found;
    }
    // SAFETY: a name ending in a zero, as Vulkan's lookups take it.
    match unsafe { CStr::from_ptr(name) }.to_bytes() {
        b"vkGetInstanceProcAddr" => {
            let _ = INSTANCE.compare_exchange(0, found as usize, Ordering::AcqRel, Ordering::Acquire);
            instance as *const c_void
        }
        b"vkGetDeviceProcAddr" => {
            let _ = DEVICE.compare_exchange(0, found as usize, Ordering::AcqRel, Ordering::Acquire);
            device as *const c_void
        }
        b"vkCreateComputePipelines" => crate::vk_thunk::kept_compute_pipelines(found as usize) as *const c_void,
        b"vkCreateShaderModule" => crate::float_sums::in_front_of(found as usize).map_or(found, |ours| ours as *const c_void),
        _ => found,
    }
}

unsafe extern "system" fn instance(handle: usize, name: *const c_char) -> *const c_void {
    // SAFETY: stored from Windows' own answer before this is handed out; the DLL's arguments.
    unsafe { ours(name, std::mem::transmute::<usize, Lookup>(INSTANCE.load(Ordering::Acquire))(handle, name)) }
}

unsafe extern "system" fn device(handle: usize, name: *const c_char) -> *const c_void {
    // SAFETY: as `instance`.
    unsafe { ours(name, std::mem::transmute::<usize, Lookup>(DEVICE.load(Ordering::Acquire))(handle, name)) }
}

unsafe extern "system" fn proc_address(module: *mut c_void, name: *const c_char) -> *const c_void {
    // SAFETY: the DLL's arguments. A name below 64 KiB is a number.
    unsafe {
        let found = winapi::GetProcAddress(module.cast(), name.cast()) as *const c_void;
        if (name as usize) < 0x1_0000 || !CStr::from_ptr(name).to_bytes().starts_with(b"vk") {
            return found;
        }
        ours(name, found)
    }
}

/// Puts [`proc_address`] in the place of `GetProcAddress` in what `module` imports; `false` where it imports none.
///
/// # Safety
///
/// `module` was loaded by Windows and stays loaded; none of its code but its start has run.
pub unsafe fn keep(module: usize) -> bool {
    // SAFETY: the headers and import tables of a loaded image, as Windows itself has just read them.
    unsafe {
        let u32_at = |at: usize| (at as *const u32).read_unaligned() as usize;
        let optional = module + u32_at(module + 0x3c) + 24;
        let mut entry = module + u32_at(optional + 120);
        while u32_at(entry + 12) != 0 {
            let (names, slots) = (u32_at(entry), u32_at(entry + 16));
            let mut i = 0;
            while names != 0 {
                let name = ((module + names + 8 * i) as *const usize).read_unaligned();
                if name == 0 {
                    break;
                }
                if name >> 63 == 0 && CStr::from_ptr((module + name + 2) as *const c_char) == c"GetProcAddress" {
                    let slot = (module + slots + 8 * i) as *mut usize;
                    let mut before = 0;
                    if winapi::VirtualProtect(slot.cast(), 8, winapi::PAGE_READWRITE, &mut before) == 0 {
                        return false;
                    }
                    slot.write(proc_address as *const () as usize);
                    winapi::VirtualProtect(slot.cast(), 8, before, &mut before);
                    return true;
                }
                i += 1;
            }
            entry += 20;
        }
        false
    }
}
