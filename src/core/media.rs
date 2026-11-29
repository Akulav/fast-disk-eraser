//! What kind of storage a path lives on, and how to erase it best.
//!
//! * **Windows**: the volume is asked directly (`IOCTL_STORAGE_QUERY_PROPERTY`, no admin rights needed)
//!   for its bus (NVMe, SATA, USB…), whether it has a seek penalty (spinning disk), whether TRIM is on
//!   and its sector sizes.
//! * **Linux**: `/sys/dev/block/<major>:<minor>` of the file system's device (its parent disk for a
//!   partition): `queue/rotational`, `queue/discard_max_bytes`, `queue/*_block_size`, `nvme*` names.
//! * **macOS** and anything unknown: what `sysinfo` reports, TRIM unknown.
//!
//! [`Strategy`] turns that into how an erase runs: one file at a time on spinning disks (parallel
//! writes make the heads seek back and forth), several on SSDs and more on NVMe; unbuffered writes
//! aligned to the sector size; a re-TRIM of the freed space after a free-space wipe on SSDs.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Nvme,
    Ssd,
    Hdd,
    Unknown,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            MediaKind::Nvme => "NVMe SSD",
            MediaKind::Ssd => "SSD",
            MediaKind::Hdd => "Hard disk",
            MediaKind::Unknown => "Unknown drive",
        }
    }

    pub fn is_flash(self) -> bool {
        matches!(self, MediaKind::Nvme | MediaKind::Ssd)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    pub kind: MediaKind,
    /// `Some(true)` when the drive takes TRIM / discard commands, `None` when we can't tell.
    pub trim: Option<bool>,
    /// Bytes unbuffered writes must be aligned to (offset, length and buffer address).
    pub align: usize,
    /// Plugged in over USB / SD (they often ignore TRIM and remap blocks on their own).
    pub removable_bus: bool,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self { kind: MediaKind::Unknown, trim: None, align: DEFAULT_ALIGN, removable_bus: false }
    }
}

/// 4 KiB covers 512-byte and 4K-native sectors, and is what every file system uses as its cluster.
pub const DEFAULT_ALIGN: usize = 4096;

/// How to run an erase on a given drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strategy {
    /// Files erased at the same time.
    pub threads: usize,
    /// Write around the operating system's file cache (the progress then shows what really reached
    /// the disk, and gigabytes of overwrite data don't push everything else out of memory).
    pub direct_io: bool,
    /// Alignment for those unbuffered writes.
    pub align: usize,
    /// Ask the drive to TRIM the freed space once a free-space wipe is done.
    pub retrim: bool,
    /// More than one pass is only extra wear on flash; one random pass is the advice.
    pub single_pass_advised: bool,
    /// One sentence for the UI and the CLI.
    pub note: &'static str,
}

impl Strategy {
    /// `user_threads` is the "files at the same time" setting; it is an upper limit.
    pub fn for_media(m: &MediaInfo, user_threads: usize) -> Self {
        let user = user_threads.clamp(1, 16);
        let (threads, note) = match m.kind {
            MediaKind::Hdd => (1, "Hard disk: one file at a time, written in long straight runs so the heads don't jump around."),
            MediaKind::Nvme => (user.min(8), "NVMe SSD: several files at once, unbuffered writes. One random pass is enough; TRIM clears the freed blocks."),
            MediaKind::Ssd => (user.min(4), "SSD: a few files at once, unbuffered writes. One random pass is enough; TRIM clears the freed blocks."),
            MediaKind::Unknown => (user.min(2), "Drive type unknown: a careful mix of parallel and unbuffered writes."),
        };
        Self {
            threads,
            direct_io: true,
            align: m.align.max(DEFAULT_ALIGN),
            retrim: m.kind.is_flash() && m.trim == Some(true),
            single_pass_advised: m.kind.is_flash() || m.removable_bus,
            note,
        }
    }
}

/// Media of the drive holding `path` (a file, a folder or a mount point).
pub fn detect(path: &Path) -> MediaInfo {
    let mut info = imp::detect(path).unwrap_or_default();
    if info.kind == MediaKind::Unknown {
        info.kind = sysinfo_kind(path);
    }
    info.align = info.align.clamp(512, 64 * 1024).next_power_of_two().max(DEFAULT_ALIGN);
    info
}

fn sysinfo_kind(path: &Path) -> MediaKind {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let p = canon.to_string_lossy().replace("\\\\?\\", "").to_lowercase();
    disks
        .list()
        .iter()
        .filter(|d| p.starts_with(&d.mount_point().to_string_lossy().to_lowercase()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| match d.kind() {
            sysinfo::DiskKind::SSD => MediaKind::Ssd,
            sysinfo::DiskKind::HDD => MediaKind::Hdd,
            _ => MediaKind::Unknown,
        })
        .unwrap_or(MediaKind::Unknown)
}

/// The volume the operating system runs from: `%SystemDrive%\` on Windows, `/` elsewhere
/// (`/System/Volumes/Data` holds the user data on macOS and is the same disk).
pub fn system_mount() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(root) = imp::windows_volume_root() {
            return root;
        }
        if let Some(d) = std::env::var_os("SystemDrive") {
            let mut s = d.to_string_lossy().to_string();
            if !s.ends_with('\\') {
                s.push('\\');
            }
            return PathBuf::from(s);
        }
    }
    PathBuf::from("/")
}

/// True when `path` is on the volume the operating system runs from.
pub fn is_system_volume(path: &Path) -> bool {
    #[cfg(windows)]
    {
        let norm = |p: &Path| {
            let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            c.to_string_lossy().replace("\\\\?\\", "").to_uppercase().chars().take(2).collect::<String>()
        };
        // Folder mount points on the system drive count as their own volume.
        if let (Some(a), Some(b)) = (imp::volume_guid(path), imp::volume_guid(&system_mount())) {
            return a == b;
        }
        norm(path) == norm(&system_mount())
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
        let here = dev(path);
        here.is_some() && (here == dev(Path::new("/")) || (cfg!(target_os = "macos") && here == dev(Path::new("/System/Volumes/Data"))))
    }
}

/// Ask the drive to TRIM free space on `mount` after a wipe. Returns whether that worked. Needs
/// admin / root rights; without them the file system still trims deleted blocks on its own
/// schedule (Windows "Optimize drives", Linux `fstrim.timer`).
pub fn retrim(mount: &Path) -> bool {
    imp::retrim(mount)
}

// ---------------------------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------------------------

#[cfg(windows)]
mod imp {
    use super::{MediaInfo, MediaKind, DEFAULT_ALIGN};
    use std::ffi::c_void;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    type Handle = isize;
    const INVALID_HANDLE: Handle = -1;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const STORAGE_DEVICE_PROPERTY: u32 = 0;
    const STORAGE_ACCESS_ALIGNMENT_PROPERTY: u32 = 6;
    const STORAGE_DEVICE_SEEK_PENALTY_PROPERTY: u32 = 7;
    const STORAGE_DEVICE_TRIM_PROPERTY: u32 = 8;
    const BUS_USB: u32 = 7;
    const BUS_SD: u32 = 12;
    const BUS_MMC: u32 = 13;
    const BUS_NVME: u32 = 17;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *const c_void, disposition: u32, flags: u32, template: Handle) -> Handle;
        fn CloseHandle(h: Handle) -> i32;
        fn DeviceIoControl(h: Handle, code: u32, inbuf: *const c_void, inlen: u32, outbuf: *mut c_void, outlen: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
        fn GetVolumePathNameW(path: *const u16, out: *mut u16, len: u32) -> i32;
        fn GetVolumeNameForVolumeMountPointW(mount: *const u16, out: *mut u16, len: u32) -> i32;
        fn GetWindowsDirectoryW(out: *mut u16, len: u32) -> u32;
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn from_wide(buf: &[u16]) -> PathBuf {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]))
    }

    /// "C:\" (or "D:\Mounts\Data\") for any path on that volume.
    pub fn volume_root(path: &Path) -> Option<PathBuf> {
        // GetVolumePathName needs an existing path: walk up until one exists.
        let mut p = path.to_path_buf();
        while !p.exists() {
            p = p.parent()?.to_path_buf();
        }
        let name = wide(p.as_os_str());
        let mut out = [0u16; 1024];
        // SAFETY: NUL-terminated input, output buffer length passed in characters.
        (unsafe { GetVolumePathNameW(name.as_ptr(), out.as_mut_ptr(), out.len() as u32) } != 0).then(|| from_wide(&out))
    }

    /// `\\?\Volume{GUID}\` of the volume holding `path`.
    pub fn volume_guid(path: &Path) -> Option<String> {
        let root = volume_root(path)?;
        let name = wide(root.as_os_str());
        let mut out = [0u16; 128];
        // SAFETY: as above; the mount point ends with a backslash, as the API requires.
        (unsafe { GetVolumeNameForVolumeMountPointW(name.as_ptr(), out.as_mut_ptr(), out.len() as u32) } != 0)
            .then(|| from_wide(&out).to_string_lossy().to_lowercase())
    }

    pub fn windows_volume_root() -> Option<PathBuf> {
        let mut out = [0u16; 512];
        // SAFETY: output buffer length in characters.
        let n = unsafe { GetWindowsDirectoryW(out.as_mut_ptr(), out.len() as u32) };
        if n == 0 || n as usize >= out.len() {
            return None;
        }
        volume_root(&from_wide(&out))
    }

    struct Volume(Handle);
    impl Drop for Volume {
        fn drop(&mut self) {
            // SAFETY: a handle we opened.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn open_volume(path: &Path) -> Option<Volume> {
        // "\\?\Volume{GUID}" without the trailing backslash opens the volume itself.
        let guid = volume_guid(path)?;
        let dev = guid.trim_end_matches('\\').to_string();
        let name: Vec<u16> = dev.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: zero access rights are enough for storage queries and need no admin rights.
        let h = unsafe { CreateFileW(name.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, 0) };
        (h != INVALID_HANDLE && h != 0).then_some(Volume(h))
    }

    /// One StorageQuery property (`PropertyStandardQuery`), raw bytes.
    fn query(v: &Volume, property: u32) -> Option<Vec<u8>> {
        // STORAGE_PROPERTY_QUERY { PropertyId: u32, QueryType: u32, AdditionalParameters: [u8; 1] }
        let q: [u32; 3] = [property, 0, 0];
        let mut out = vec![0u8; 1024];
        let mut got = 0u32;
        // SAFETY: buffers are valid for the given lengths for the duration of the call.
        let ok = unsafe {
            DeviceIoControl(v.0, IOCTL_STORAGE_QUERY_PROPERTY, q.as_ptr().cast(), 12, out.as_mut_ptr().cast(), out.len() as u32, &mut got, std::ptr::null_mut())
        };
        (ok != 0 && got >= 8).then(|| {
            out.truncate(got as usize);
            out
        })
    }

    fn u32_at(b: &[u8], off: usize) -> Option<u32> {
        b.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    pub fn detect(path: &Path) -> Option<MediaInfo> {
        let v = open_volume(path)?;
        let mut info = MediaInfo::default();
        // STORAGE_DEVICE_DESCRIPTOR: BusType is the u32 at offset 28.
        let bus = query(&v, STORAGE_DEVICE_PROPERTY).and_then(|b| u32_at(&b, 28));
        info.removable_bus = matches!(bus, Some(BUS_USB | BUS_SD | BUS_MMC));
        // DEVICE_SEEK_PENALTY_DESCRIPTOR / DEVICE_TRIM_DESCRIPTOR: a BOOLEAN at offset 8.
        let seek = query(&v, STORAGE_DEVICE_SEEK_PENALTY_PROPERTY).and_then(|b| b.get(8).copied());
        info.trim = query(&v, STORAGE_DEVICE_TRIM_PROPERTY).and_then(|b| b.get(8).copied()).map(|t| t != 0);
        info.kind = match (bus, seek) {
            (Some(BUS_NVME), _) => MediaKind::Nvme,
            (_, Some(0)) => MediaKind::Ssd,
            (_, Some(_)) => MediaKind::Hdd,
            _ => MediaKind::Unknown,
        };
        // STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR: BytesPerLogicalSector at 16, BytesPerPhysicalSector at 20.
        if let Some(b) = query(&v, STORAGE_ACCESS_ALIGNMENT_PROPERTY) {
            let logical = u32_at(&b, 16).unwrap_or(512) as usize;
            let physical = u32_at(&b, 20).unwrap_or(512) as usize;
            info.align = logical.max(physical).max(DEFAULT_ALIGN);
        }
        Some(info)
    }

    /// `defrag <volume> /L` is Windows' own "re-TRIM" (what Optimize Drives does for SSDs).
    pub fn retrim(mount: &Path) -> bool {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let Some(root) = volume_root(mount) else { return false };
        let target = root.to_string_lossy().trim_end_matches('\\').to_string();
        let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"\Windows"));
        std::process::Command::new(system.join("System32").join("defrag.exe"))
            .args([target.as_str(), "/L"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

// ---------------------------------------------------------------------------------------------
// Linux
// ---------------------------------------------------------------------------------------------

#[cfg(target_os = "linux")]
mod imp {
    use super::{MediaInfo, MediaKind, DEFAULT_ALIGN};
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    /// glibc's `major()` / `minor()`.
    fn split_dev(dev: u64) -> (u64, u64) {
        let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
        let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
        (major, minor)
    }

    fn read(p: &Path) -> Option<String> {
        std::fs::read_to_string(p).ok().map(|s| s.trim().to_string())
    }

    /// The sysfs folder of the whole disk holding `path` (a partition's parent).
    fn disk_dir(path: &Path) -> Option<PathBuf> {
        let (major, minor) = split_dev(std::fs::metadata(path).ok()?.dev());
        let dir = std::fs::canonicalize(format!("/sys/dev/block/{major}:{minor}")).ok()?;
        if dir.join("partition").exists() {
            dir.parent().map(Path::to_path_buf)
        } else {
            Some(dir)
        }
    }

    pub fn detect(path: &Path) -> Option<MediaInfo> {
        let dir = disk_dir(path)?;
        let q = dir.join("queue");
        let name = dir.file_name()?.to_string_lossy().to_string();
        let rotational = read(&q.join("rotational"));
        let mut info = MediaInfo { trim: read(&q.join("discard_max_bytes")).and_then(|v| v.parse::<u64>().ok()).map(|v| v > 0), ..Default::default() };
        info.kind = if name.starts_with("nvme") {
            MediaKind::Nvme
        } else {
            match rotational.as_deref() {
                Some("0") => MediaKind::Ssd,
                Some("1") => MediaKind::Hdd,
                _ => MediaKind::Unknown,
            }
        };
        // "removable" is 1 for SD readers; USB disks show up under a usb path in sysfs.
        info.removable_bus = read(&dir.join("removable")).as_deref() == Some("1") || dir.to_string_lossy().contains("/usb");
        let logical = read(&q.join("logical_block_size")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(512);
        let physical = read(&q.join("physical_block_size")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(512);
        info.align = logical.max(physical).max(DEFAULT_ALIGN);
        Some(info)
    }

    /// FITRIM on the mount point (root only; otherwise fstrim.timer does it weekly).
    pub fn retrim(mount: &Path) -> bool {
        use std::os::unix::io::AsRawFd;
        #[repr(C)]
        struct FstrimRange {
            start: u64,
            len: u64,
            minlen: u64,
        }
        const FITRIM: libc::c_ulong = 0xC018_5879; // _IOWR('X', 121, struct fstrim_range)
        let Ok(dir) = std::fs::File::open(mount) else { return false };
        let mut range = FstrimRange { start: 0, len: u64::MAX, minlen: 0 };
        // SAFETY: valid fd and a properly laid out fstrim_range for the duration of the call.
        unsafe { libc::ioctl(dir.as_raw_fd(), FITRIM as _, &mut range as *mut FstrimRange) == 0 }
    }
}

// ---------------------------------------------------------------------------------------------
// macOS and others: sysinfo only (APFS trims freed blocks itself)
// ---------------------------------------------------------------------------------------------

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::MediaInfo;
    use std::path::Path;

    pub fn detect(_path: &Path) -> Option<MediaInfo> {
        None
    }

    pub fn retrim(_mount: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strategy_follows_the_media() {
        let hdd = MediaInfo { kind: MediaKind::Hdd, ..Default::default() };
        let nvme = MediaInfo { kind: MediaKind::Nvme, trim: Some(true), ..Default::default() };
        let ssd_no_trim = MediaInfo { kind: MediaKind::Ssd, trim: Some(false), ..Default::default() };
        assert_eq!(Strategy::for_media(&hdd, 8).threads, 1, "never parallel on a spinning disk");
        assert!(!Strategy::for_media(&hdd, 8).single_pass_advised);
        let s = Strategy::for_media(&nvme, 16);
        assert_eq!(s.threads, 8);
        assert!(s.retrim && s.single_pass_advised && s.direct_io);
        assert!(!Strategy::for_media(&ssd_no_trim, 4).retrim);
        assert_eq!(Strategy::for_media(&nvme, 2).threads, 2, "the setting is an upper limit");
    }

    #[test]
    fn detects_the_drive_running_the_tests() {
        let d = tempfile::tempdir().unwrap();
        let m = detect(d.path());
        assert!(m.align >= DEFAULT_ALIGN && m.align.is_power_of_two());
        // The temp folder of a CI runner or dev machine is on the system drive.
        let _ = is_system_volume(d.path());
        assert!(is_system_volume(&system_mount()));
    }
}
