//! How the engine reaches the graphics chip off a Mac: through Vulkan's loader, a library that
//! comes with a graphics driver on Windows and with most desktops on Linux. No program that
//! names a library starts where it is missing, so this one names none: the functions of the
//! loader that the engine is linked to are here, and each asks the loader for its own when it is
//! first called. Without a loader the engine finds no Vulkan, and uses the processor.

use std::ffi::{c_char, c_void, CStr};
use std::ptr::null;
use std::sync::OnceLock;

/// The function `name` of the loader. Null where there is no loader, or it has none.
fn of_the_loader(name: &CStr) -> *const c_void {
    static LOADER: OnceLock<usize> = OnceLock::new();
    let loader = *LOADER.get_or_init(|| system::library() as usize) as *mut c_void;
    if loader.is_null() {
        return null();
    }
    // SAFETY: a library that stays loaded, and a name that ends in a zero.
    unsafe { system::function(loader, name.as_ptr()) }
}

/// A function the engine is linked to, passed on to the loader's own; `$without` one.
macro_rules! passed_on {
    ($name:ident($($given:ident: $kind:ty),*) -> $gives:ty, $without:expr) => {
        #[no_mangle]
        unsafe extern "system" fn $name($($given: $kind),*) -> $gives {
            type Its = unsafe extern "system" fn($($kind),*) -> $gives;
            static ITS: OnceLock<Option<Its>> = OnceLock::new();
            let its = ITS.get_or_init(|| {
                let at = of_the_loader(const {
                    match CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) {
                        Ok(name) => name,
                        Err(_) => unreachable!(),
                    }
                });
                // SAFETY: the loader's function of this name, which Vulkan gives this type.
                (!at.is_null()).then(|| unsafe { std::mem::transmute::<*const c_void, Its>(at) })
            });
            match its {
                // SAFETY: what the engine gives it, as it gave it.
                Some(its) => unsafe { its($($given),*) },
                None => $without,
            }
        }
    };
}

/// One of Vulkan's own things, which it gives as a pointer.
type Thing = *mut c_void;

// The engine asks for this one first, and by it for nearly all others. That it gives none is how
// the engine learns there is no Vulkan; the rest are only called with something Vulkan gave.
passed_on!(
    vkGetInstanceProcAddr(instance: Thing, name: *const c_char) -> *const c_void,
    null()
);
passed_on!(
    vkGetDeviceProcAddr(device: Thing, name: *const c_char) -> *const c_void,
    null()
);
passed_on!(
    vkGetPhysicalDeviceFeatures2(device: Thing, features: *mut c_void) -> (),
    ()
);
passed_on!(
    vkCmdCopyBuffer(commands: Thing, from: u64, to: u64, count: u32, regions: *const c_void) -> (),
    ()
);

/// Whether the computer has a loader. Asked before the engine is, this is also what has the
/// linker take the functions above, and not those of the library they stand in for.
pub fn is_here() -> bool {
    // SAFETY: Vulkan's loader answers for a function that needs no instance without one.
    let version = unsafe { vkGetInstanceProcAddr(null::<c_void>().cast_mut(), VERSION.as_ptr()) };
    !version.is_null()
}

/// A function every loader since Vulkan 1.1 has, and the engine needs 1.2.
const VERSION: &CStr = c"vkEnumerateInstanceVersion";

#[cfg(windows)]
mod system {
    use std::ffi::{c_char, c_void};

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, none: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *const c_void;
    }

    /// The loader, looked for among Windows' own libraries, where drivers put it.
    pub fn library() -> *mut c_void {
        const AMONG_WINDOWS_OWN: u32 = 0x800;
        let name: Vec<u16> = "vulkan-1.dll\0".encode_utf16().collect();
        // SAFETY: a name that ends in a zero and outlives the call.
        unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), AMONG_WINDOWS_OWN) }
    }

    pub unsafe fn function(library: *mut c_void, name: *const c_char) -> *const c_void {
        GetProcAddress(library, name)
    }
}

#[cfg(not(windows))]
mod system {
    use std::ffi::{c_char, c_int, c_void};

    extern "C" {
        fn dlopen(name: *const c_char, how: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *const c_void;
    }

    pub fn library() -> *mut c_void {
        const ALL_AT_ONCE: c_int = 2;
        // SAFETY: a name that ends in a zero.
        unsafe { dlopen(c"libvulkan.so.1".as_ptr(), ALL_AT_ONCE) }
    }

    pub unsafe fn function(library: *mut c_void, name: *const c_char) -> *const c_void {
        dlsym(library, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_loader_does_not_have_is_told_as_missing() {
        assert!(of_the_loader(c"vkNoSuchFunction").is_null());
        assert_eq!(
            is_here(),
            !of_the_loader(c"vkGetInstanceProcAddr").is_null()
        );
    }
}
