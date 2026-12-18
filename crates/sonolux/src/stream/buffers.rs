//! Frame buffers that Sonolux allocates itself: one memfd per buffer, with
//! the frame at offset 0.
//!
//! Left to PipeWire, all of a stream's buffers share one memfd, each at its
//! own `mapoffset`. KPipeWire, which the Plasma wallpaper shows the stream
//! with, maps a MemFd buffer from offset 0 and ignores `mapoffset` (still so
//! in its master branch in November 2026), so it read each frame from the
//! wrong place: shifted sideways, wrapping around at the edge. Screen-cast
//! portals allocate one memfd per buffer, as done here, which every consumer
//! reads correctly. Only MemFd is offered: KPipeWire before 6.7 crashes on
//! MemPtr buffers (a null pointer in its frame wrapper).

use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::ptr;

use pipewire as pw;
use pw::spa;

/// Give `buffer` its own memfd of `bytes` bytes, mapped here for writing.
/// On failure the buffer is left without memory: frames for it are dropped.
pub(super) fn allocate(buffer: *mut pw::sys::pw_buffer, bytes: usize) -> Result<(), String> {
    // SAFETY: PipeWire passes a valid `pw_buffer` to `add_buffer`, and its
    // `spa_buffer` stays valid until `remove_buffer`.
    let data = unsafe { first_data(buffer) }.ok_or("a buffer without data")?;
    if data.type_ & (1 << spa::sys::SPA_DATA_MemFd) == 0 {
        return Err(format!("the consumer does not take shared-memory buffers (types {:#x})", data.type_));
    }
    let len = u32::try_from(bytes).map_err(|_| format!("a frame of {bytes} bytes is too large"))?;
    let fd = memfd(bytes)?;
    // SAFETY: maps the whole of a memfd that was just sized to `bytes`.
    let map = unsafe {
        libc::mmap(
            ptr::null_mut(),
            bytes,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd.as_raw_fd(),
            0,
        )
    };
    if map == libc::MAP_FAILED {
        return Err(format!("cannot map a frame buffer: {}", std::io::Error::last_os_error()));
    }
    data.type_ = spa::sys::SPA_DATA_MemFd;
    data.flags = spa::sys::SPA_DATA_FLAG_READWRITE;
    data.fd = i64::from(fd.into_raw_fd());
    data.mapoffset = 0;
    data.maxsize = len;
    data.data = map;
    Ok(())
}

/// Undo [`allocate`]: unmap and close the buffer's memfd.
pub(super) fn free(buffer: *mut pw::sys::pw_buffer) {
    // SAFETY: as in `allocate`; `remove_buffer` is the last use of it.
    let Some(data) = (unsafe { first_data(buffer) }) else { return };
    if !data.data.is_null() {
        // SAFETY: `data.data` is the mapping `allocate` made, `maxsize` long.
        unsafe { libc::munmap(data.data, data.maxsize as usize) };
        data.data = ptr::null_mut();
    }
    if let Ok(fd) = i32::try_from(data.fd) {
        if fd >= 0 {
            // SAFETY: the descriptor `allocate` handed to PipeWire; PipeWire
            // sent consumers their own copies, so closing ours is ours to do.
            drop(unsafe { OwnedFd::from_raw_fd(fd) });
        }
    }
    data.fd = -1;
}

/// The buffer's first (and only) data block.
///
/// # Safety
/// `buffer` must be null or a valid `pw_buffer` that outlives the result.
unsafe fn first_data<'a>(buffer: *mut pw::sys::pw_buffer) -> Option<&'a mut spa::sys::spa_data> {
    // SAFETY: per the contract above; null pointers give `None`.
    unsafe {
        let spa_buffer = buffer.as_mut()?.buffer.as_mut()?;
        if spa_buffer.n_datas == 0 {
            return None;
        }
        spa_buffer.datas.as_mut()
    }
}

/// A new memfd of `bytes` bytes, sealed against resizing (consumers map it).
fn memfd(bytes: usize) -> Result<OwnedFd, String> {
    let err = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
    // SAFETY: a static NUL-terminated name and valid flags.
    let raw =
        unsafe { libc::memfd_create(c"sonolux-frame".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING) };
    if raw < 0 {
        return Err(err("cannot create a frame buffer"));
    }
    // SAFETY: `raw` is a new descriptor that nothing else owns.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let len = libc::off_t::try_from(bytes).map_err(|_| format!("a frame of {bytes} bytes is too large"))?;
    // SAFETY: `fd` is a valid memfd.
    if unsafe { libc::ftruncate(fd.as_raw_fd(), len) } != 0 {
        return Err(err("cannot size a frame buffer"));
    }
    // SAFETY: `fd` is a valid memfd created with MFD_ALLOW_SEALING. Sealing
    // is best effort: consumers do not depend on it.
    unsafe {
        libc::fcntl(
            fd.as_raw_fd(),
            libc::F_ADD_SEALS,
            libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL,
        )
    };
    Ok(fd)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake PipeWire buffer with one data block that allows `types`.
    struct Fake {
        data: Box<spa::sys::spa_data>,
        spa: Box<spa::sys::spa_buffer>,
        pw: Box<pw::sys::pw_buffer>,
    }

    fn fake(types: u32) -> Fake {
        // SAFETY: plain C structs; all-zero is a valid (empty) value for them.
        let mut data: Box<spa::sys::spa_data> = Box::new(unsafe { std::mem::zeroed() });
        data.type_ = types;
        data.fd = -1;
        let mut spa: Box<spa::sys::spa_buffer> = Box::new(unsafe { std::mem::zeroed() });
        spa.n_datas = 1;
        spa.datas = &raw mut *data;
        let mut pw: Box<pw::sys::pw_buffer> = Box::new(unsafe { std::mem::zeroed() });
        pw.buffer = &raw mut *spa;
        Fake { data, spa, pw }
    }

    #[test]
    fn each_buffer_gets_its_own_memfd_with_the_frame_at_offset_0() {
        let mut f = fake(1 << spa::sys::SPA_DATA_MemFd | 1 << spa::sys::SPA_DATA_MemPtr);
        allocate(&raw mut *f.pw, 64 * 4 * 16).unwrap();
        assert_eq!(f.data.type_, spa::sys::SPA_DATA_MemFd);
        assert_eq!(f.data.mapoffset, 0);
        assert_eq!(f.data.maxsize, 64 * 4 * 16);
        assert!(f.data.fd >= 0 && !f.data.data.is_null());
        // What a consumer sees: the same bytes, through its own mapping of
        // the descriptor from offset 0.
        // SAFETY: `data` maps `maxsize` writable bytes.
        unsafe { ptr::write_bytes(f.data.data.cast::<u8>(), 0xab, 4096) };
        let fd = f.data.fd as i32;
        // SAFETY: maps the memfd read-only from offset 0, as KPipeWire does.
        let seen = unsafe { libc::mmap(ptr::null_mut(), 4096, libc::PROT_READ, libc::MAP_SHARED, fd, 0) };
        assert_ne!(seen, libc::MAP_FAILED);
        // SAFETY: `seen` maps 4096 readable bytes.
        assert!(unsafe { std::slice::from_raw_parts(seen.cast::<u8>(), 4096) }.iter().all(|&b| b == 0xab));
        // SAFETY: the mapping made just above.
        unsafe { libc::munmap(seen, 4096) };
        free(&raw mut *f.pw);
        assert!(f.data.data.is_null());
        assert_eq!(f.data.fd, -1);
        let _ = &f.spa;
    }

    #[test]
    fn a_consumer_without_memfd_gets_no_memory() {
        let mut f = fake(1 << spa::sys::SPA_DATA_DmaBuf);
        assert!(allocate(&raw mut *f.pw, 4096).is_err());
        assert!(f.data.data.is_null());
        assert_eq!(f.data.fd, -1);
        free(&raw mut *f.pw); // harmless
        assert!(allocate(std::ptr::null_mut(), 4096).is_err());
        free(std::ptr::null_mut());
    }
}
