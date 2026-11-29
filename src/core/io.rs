//! Disk writes for overwriting: large, sector-aligned and unbuffered where the system allows it.
//!
//! * **Unbuffered** (`FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH` on Windows, `O_DIRECT` on
//!   Linux, `F_NOCACHE` on macOS): the data goes to the drive instead of the file cache, so progress
//!   shows what really reached the disk. There are no multi-second stalls at the end of every file
//!   while the cache drains, and a free-space wipe doesn't evict every other program's cached files.
//! * **Aligned**: unbuffered writes need the buffer address, the file offset and the length to be
//!   multiples of the sector size; [`AlignedBuf`] and the callers take care of that.
//! * **Fallbacks**: file systems that refuse unbuffered access (network shares, tmpfs, some FUSE
//!   mounts) and writes that aren't aligned (a file's last bytes) go through a normal handle.
//! * **Random data on a second thread**: [`PatternStream`] fills the next buffer while the current
//!   one is being written, so a random pass runs at disk speed even on fast NVMe drives.

use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::ops::{Deref, DerefMut};
use std::path::Path;

use crossbeam_channel::{bounded, Receiver, Sender};

use super::method::Pattern;
use super::rng::Rng;

/// A zeroed byte buffer whose address is a multiple of `align`.
pub struct AlignedBuf {
    ptr: *mut u8,
    len: usize,
    layout: Layout,
}

// SAFETY: plain owned memory, like a Vec<u8>.
unsafe impl Send for AlignedBuf {}

impl AlignedBuf {
    pub fn new(len: usize, align: usize) -> Self {
        let len = len.max(align);
        let layout = Layout::from_size_align(len, align.max(8)).expect("valid buffer layout");
        // SAFETY: non-zero size; checked for null below.
        let ptr = unsafe { alloc_zeroed(layout) };
        assert!(!ptr.is_null(), "out of memory allocating an overwrite buffer");
        Self { ptr, len, layout }
    }
}

impl Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: ptr is valid for len initialised bytes while self lives.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and we have unique access.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        // SAFETY: allocated with this layout in new().
        unsafe { dealloc(self.ptr, self.layout) }
    }
}

/// Open `path` for unbuffered writing. `create`: make a new file (it must not exist).
fn open_direct(path: &Path, create: bool) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true);
    if create {
        o.create_new(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
        o.custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH);
        o.open(path)
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_DIRECT);
        o.open(path)
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::io::AsRawFd;
        let f = o.open(path)?;
        // SAFETY: valid descriptor; F_NOCACHE only changes caching for this file.
        unsafe { libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1) };
        Ok(f)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        o.open(path)
    }
}

fn is_alignment_error(e: &std::io::Error) -> bool {
    // EINVAL from O_DIRECT; ERROR_INVALID_PARAMETER (87) from NO_BUFFERING.
    matches!(e.raw_os_error(), Some(22) if cfg!(unix)) || matches!(e.raw_os_error(), Some(87) if cfg!(windows))
}

/// A file being overwritten: an unbuffered handle when possible, a normal one otherwise.
pub struct OverwriteFile {
    direct: Option<File>,
    normal: Option<File>,
    path: std::path::PathBuf,
    align: usize,
    pos: u64,
}

impl OverwriteFile {
    /// Open an existing file (`create == false`) or make a new one. `direct`: try unbuffered.
    pub fn open(path: &Path, create: bool, direct: bool, align: usize) -> std::io::Result<Self> {
        let mut me = Self { direct: None, normal: None, path: path.to_path_buf(), align: align.max(512), pos: 0 };
        if direct {
            match open_direct(path, create) {
                Ok(f) => me.direct = Some(f),
                Err(e) if create && e.kind() != std::io::ErrorKind::AlreadyExists && !super::freespace::is_full(&e) => {
                    // The file system doesn't do unbuffered I/O: create it normally below.
                }
                Err(e) if create => return Err(e),
                Err(_) => {}
            }
        }
        if me.direct.is_none() {
            let mut o = OpenOptions::new();
            o.write(true);
            if create {
                o.create_new(true);
            }
            me.normal = Some(o.open(path)?);
        }
        Ok(me)
    }

    pub fn rewind(&mut self) -> std::io::Result<()> {
        self.pos = 0;
        Ok(())
    }

    fn normal(&mut self) -> std::io::Result<&mut File> {
        if self.normal.is_none() {
            self.normal = Some(OpenOptions::new().write(true).open(&self.path)?);
        }
        Ok(self.normal.as_mut().unwrap())
    }

    /// Write `data` at the current position. Aligned pieces go unbuffered; the rest (and
    /// everything, if unbuffered writing turns out not to work here) goes through the cache.
    /// Returns how many bytes were written (fewer only when the disk is full).
    pub fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let aligned = self.pos.is_multiple_of(self.align as u64) && data.len().is_multiple_of(self.align) && (data.as_ptr() as usize).is_multiple_of(self.align);
        if aligned {
            if let Some(f) = self.direct.as_mut() {
                f.seek(SeekFrom::Start(self.pos))?;
                match f.write(data) {
                    Ok(n) => {
                        self.pos += n as u64;
                        return Ok(n);
                    }
                    Err(e) if is_alignment_error(&e) => self.direct = None, // not possible here after all
                    Err(e) => return Err(e),
                }
            }
        }
        let pos = self.pos;
        let f = self.normal()?;
        f.seek(SeekFrom::Start(pos))?;
        let n = f.write(data)?;
        self.pos += n as u64;
        Ok(n)
    }

    pub fn write_all(&mut self, mut data: &[u8]) -> std::io::Result<()> {
        while !data.is_empty() {
            match self.write(data) {
                Ok(0) => return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "the disk accepted no more data")),
                Ok(n) => data = &data[n..],
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Flush everything to the drive (both handles).
    pub fn sync(&mut self) -> std::io::Result<()> {
        if let Some(f) = self.normal.as_mut() {
            f.flush()?;
            f.sync_data()?;
        }
        if let Some(f) = self.direct.as_mut() {
            f.sync_data()?;
        }
        Ok(())
    }

    /// A normal handle to the file (for truncating it, reading it back…).
    pub fn into_file(mut self) -> std::io::Result<File> {
        self.direct = None;
        match self.normal.take() {
            Some(f) => Ok(f),
            None => OpenOptions::new().read(true).write(true).open(&self.path),
        }
    }
}

/// Buffers of overwrite data, made on a helper thread while the previous one is written.
/// Byte patterns need no thread: the same buffer is written again and again.
pub struct PatternStream {
    kind: StreamKind,
}

enum StreamKind {
    Fixed(AlignedBuf),
    Random { full: Receiver<AlignedBuf>, empty: Sender<AlignedBuf>, current: Option<AlignedBuf>, _worker: std::thread::JoinHandle<()> },
}

impl PatternStream {
    /// `chunk` bytes per buffer (a multiple of `align`). The random stream is exactly
    /// `Rng::seeded(seed)`'s, so a verify pass can regenerate it.
    pub fn new(pattern: Pattern, seed: u64, chunk: usize, align: usize) -> Self {
        match pattern {
            Pattern::Byte(b) => {
                let mut buf = AlignedBuf::new(chunk, align);
                buf.fill(b);
                Self { kind: StreamKind::Fixed(buf) }
            }
            Pattern::Random => {
                let (full_tx, full) = bounded::<AlignedBuf>(2);
                let (empty, empty_rx) = bounded::<AlignedBuf>(3);
                for _ in 0..3 {
                    let _ = empty.send(AlignedBuf::new(chunk, align));
                }
                let worker = std::thread::Builder::new()
                    .name("fde-random".into())
                    .spawn(move || {
                        let mut rng = Rng::seeded(seed);
                        while let Ok(mut buf) = empty_rx.recv() {
                            rng.fill(&mut buf);
                            if full_tx.send(buf).is_err() {
                                break;
                            }
                        }
                    })
                    .expect("start the random-data thread");
                Self { kind: StreamKind::Random { full, empty, current: None, _worker: worker } }
            }
        }
    }

    /// The next `n` bytes of overwrite data (`n` ≤ chunk). For random data each call consumes a
    /// whole buffer, so callers ask for full chunks except at the very end.
    pub fn next(&mut self, n: usize) -> &[u8] {
        match &mut self.kind {
            StreamKind::Fixed(buf) => &buf[..n.min(buf.len())],
            StreamKind::Random { full, empty, current, .. } => {
                if let Some(old) = current.take() {
                    let _ = empty.send(old);
                }
                let buf = full.recv().expect("random-data thread stopped");
                *current = Some(buf);
                let b = current.as_ref().unwrap();
                &b[..n.min(b.len())]
            }
        }
    }
}

impl Drop for PatternStream {
    fn drop(&mut self) {
        if let StreamKind::Random { full, empty, current, .. } = &mut self.kind {
            // Unblock the worker: it stops when it can't hand over a buffer any more.
            current.take();
            while full.try_recv().is_ok() {}
            let (dead_tx, _) = bounded(0);
            *empty = dead_tx;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_buffers_are_aligned() {
        let b = AlignedBuf::new(10_000, 4096);
        assert_eq!(b.as_ptr() as usize % 4096, 0);
        assert!(b.len() >= 10_000);
        assert!(b.iter().all(|&x| x == 0));
    }

    #[test]
    fn random_stream_matches_the_seeded_rng() {
        let mut s = PatternStream::new(Pattern::Random, 77, 8192, 4096);
        let mut rng = Rng::seeded(77);
        for _ in 0..5 {
            let mut want = vec![0u8; 8192];
            rng.fill(&mut want);
            assert_eq!(s.next(8192), &want[..]);
        }
        let mut z = PatternStream::new(Pattern::Byte(0xFF), 0, 4096, 4096);
        assert!(z.next(100).iter().all(|&b| b == 0xFF));
    }

    #[test]
    fn overwrite_file_writes_aligned_and_unaligned_parts() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.bin");
        std::fs::write(&p, vec![0xAB; 10_000]).unwrap();
        let mut f = OverwriteFile::open(&p, false, true, 4096).unwrap();
        let mut buf = AlignedBuf::new(8192, 4096);
        buf.fill(0);
        f.write_all(&buf[..8192]).unwrap(); // aligned: unbuffered where possible
        f.write_all(&[0u8; 1808]).unwrap(); // the tail: buffered
        f.sync().unwrap();
        drop(f);
        let data = std::fs::read(&p).unwrap();
        assert_eq!(data.len(), 10_000);
        assert!(data.iter().all(|&b| b == 0));
    }
}
