//! Reflinks isolate view writes from the immutable CAS. Always read back the copy.
use super::*;
use std::{fs::File, io::Seek};

pub(super) fn copy(mut input: File, output: &mut File, artifact: &Artifact) -> Result<bool> {
    if try_clone(&input, output, artifact.size.get()) {
        output.sync_all()?;
        output.rewind()?;
        return Ok(artifact.digest.verify_artifact(output, artifact.size)?);
    }
    output.set_len(0)?;
    input.rewind()?;
    Ok(store::stage_import(
        input,
        output,
        artifact.size,
        &artifact.digest,
    )?)
}

#[cfg(target_os = "linux")]
fn try_clone(src: &File, dst: &File, _size: u64) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: FICLONE takes two live file descriptors and no pointers.
    unsafe { libc::ioctl(dst.as_raw_fd(), libc::FICLONE, src.as_raw_fd()) == 0 }
}

#[cfg(windows)]
fn try_clone(src: &File, dst: &File, size: u64) -> bool {
    use std::{ffi::c_void, io::Read, os::windows::io::AsRawHandle, ptr::null_mut};
    #[repr(C)]
    struct Extents {
        handle: *mut c_void,
        source: i64,
        target: i64,
        length: i64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            file: *mut c_void,
            code: u32,
            input: *const Extents,
            input_size: u32,
            output: *mut c_void,
            output_size: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    // ReFS requires aligned extents. Copy the final partial cluster separately.
    let length = size & !65535;
    if length == 0 || dst.set_len(size).is_err() {
        return false;
    }
    let data = Extents {
        handle: src.as_raw_handle(),
        source: 0,
        target: 0,
        length: length as i64,
    };
    let mut returned = 0;
    // SAFETY: synchronous call, all handles and buffers live through the call.
    let ok = unsafe {
        DeviceIoControl(
            dst.as_raw_handle(),
            0x00098344,
            &data,
            std::mem::size_of::<Extents>() as u32,
            null_mut(),
            0,
            &mut returned,
            null_mut(),
        )
    };
    if ok == 0 {
        return false;
    }
    let (mut input, mut output) = (src, dst);
    let pos = std::io::SeekFrom::Start(length);
    input.seek(pos).is_ok()
        && output.seek(pos).is_ok()
        && std::io::copy(&mut input.take(size - length), &mut output)
            .is_ok_and(|n| n == size - length)
}
#[cfg(not(any(target_os = "linux", windows)))]
fn try_clone(_src: &File, _dst: &File, _size: u64) -> bool {
    false
}

#[cfg(test)]
#[test]
#[ignore = "run on the filesystem under test with --nocapture"]
fn probe_block_clone() -> std::io::Result<()> {
    let dir = std::env::temp_dir().join(format!("decarabia-clone-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let source = dir.join("source");
    let target = dir.join("target");
    let mut bytes = vec![0x5a; 65536];
    bytes.extend(1..=17);
    fs::write(&source, &bytes)?;
    let output = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&target)?;
    let cloned = try_clone(&File::open(&source)?, &output, bytes.len() as u64);
    drop(output);
    eprintln!("block clone at {} succeeded: {cloned}", dir.display());
    if cloned {
        assert_eq!(fs::read(target)?, bytes);
    }
    fs::remove_dir_all(dir)
}
