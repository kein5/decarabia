//! Space available to the caller on the filesystem containing the store.
use std::{io, path::Path};

#[cfg(windows)]
pub(super) fn available(root: &Path) -> io::Result<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }

    let path: Vec<_> = root
        .canonicalize()?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut bytes = 0;
    // SAFETY: path is NUL-terminated, bytes is writable and the two
    // optional output pointers are null. No pointers outlive the call.
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut bytes, null_mut(), null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(bytes)
}

#[cfg(unix)]
pub(super) fn available(root: &Path) -> io::Result<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};

    let path = CString::new(root.as_os_str().as_bytes())?;
    let mut info = MaybeUninit::uninit();
    // SAFETY: path is a live C string and statvfs initializes info on success.
    let info = unsafe {
        if libc::statvfs(path.as_ptr(), info.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        info.assume_init()
    };
    let bytes = u128::from(info.f_bavail) * u128::from(info.f_frsize);
    Ok(u64::try_from(bytes).unwrap_or(u64::MAX))
}
