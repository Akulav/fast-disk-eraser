# Fast Disk Eraser: architecture

How the eraser works and where each piece lives. What it does for users is in the [README](../README.md).

## Overview

One Rust program in three layers:

| Layer | Folder | Rule |
|---|---|---|
| **Engine** | `src/core/` | Erasing only. No UI, no network. Used by the window and by `--cli`. |
| **App** | `src/app/` | Install / update, settings and history, the app folder, update checks |
| **Window** | `src/gui/` (Windows, macOS) · `src/ui/` (Linux) | GPUI or egui pages; the engine runs on worker threads and reports through shared counters |

## The engine (`src/core/`)

| File | Role |
|---|---|
| `method.rs` | Overwrite methods: which patterns (zeros, ones, random, fixed bytes) in which order |
| `erase.rs` | Erasing files and folders |
| `freespace.rs` | Wiping a drive's free space |
| `drives.rs` | The mounted volumes the user can wipe, with their media and whether the OS runs from them |
| `media.rs` | What a drive is (NVMe / SSD / hard disk, TRIM, sector size, system drive) and the [`Strategy`] that follows from it; re-TRIM |
| `io.rs` | Unbuffered, sector-aligned writes (`OverwriteFile`) with a buffered fallback, aligned buffers, and `PatternStream` (random data made on a helper thread) |
| `rng.rs` | xoshiro256++ seeded through SplitMix64: fast overwrite data, reproducible per pass for verification |
| `progress.rs` | Lock-free counters and a cancel flag shared between the worker and the UI |

### Erasing a file

1. Clear the read-only flag and open the file for writing.
2. For each pass of the method, overwrite the whole file in place (rounded up to the next 4 KiB, so the file's
   last block is covered too) and flush it to the disk.
3. With **verify** on, read the last pass back and compare it with what was written (random passes regenerate
   their data from the pass's seed).
4. Truncate it to 0 bytes and rename it a few times to random names of the same length, so the original name
   doesn't survive in the directory entry.
5. Delete it.

Folders are walked **without following symbolic links or junctions** (a link is deleted, never what it points
to). Any failed pass, flush or delete is reported: a partial wipe is never shown as a success.

### Fitting the drive

Before an erase, `media::detect` asks the drive about itself:

- **Windows:** the volume (`\\?\Volume{GUID}`, opened with no access rights, so no admin is needed) answers
  `IOCTL_STORAGE_QUERY_PROPERTY` for its bus type (NVMe, USB, SD…), seek penalty (spinning or not), TRIM and sector
  sizes.
- **Linux:** `/sys/dev/block/<major>:<minor>` of the file system's device (the parent disk for a partition):
  `queue/rotational`, `queue/discard_max_bytes`, `queue/*_block_size`, `nvme*` names.
- **macOS:** what `sysinfo` reports; APFS trims freed blocks itself.

`Strategy::for_media` turns that into how the erase runs:

| Drive | Files at once (upper limit: the setting) | Writes | After a free-space wipe |
|---|---|---|---|
| Hard disk | 1 (parallel writes make the heads seek) | unbuffered, 4 MB, aligned | — |
| SSD | up to 4 | unbuffered, 4 MB, aligned | re-TRIM when TRIM is on |
| NVMe SSD | up to 8 | unbuffered, 4 MB, aligned | re-TRIM when TRIM is on |
| Unknown | up to 2 | unbuffered where possible | — |

**Unbuffered writes** (`FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH`, `O_DIRECT`, `F_NOCACHE`) go around the file
cache: progress counts what reached the disk, there is no long stall while the cache drains at the end of each pass
(3.7 s → 0.03 s for 2 GB in testing), and a free-space wipe doesn't evict other programs' cached files. They need the
buffer, offset and length aligned to the sector size; files under 1 MiB, the unaligned tail of a file, and file
systems that refuse unbuffered I/O fall back to normal buffered writes (still flushed after every pass). Random data
comes from `PatternStream`, which fills the next 4 MB buffer on a helper thread while the current one is written; it is
exactly `Rng::seeded(seed)`'s stream, so verify can regenerate it.

**Re-TRIM:** `defrag <volume> /L` on Windows, the `FITRIM` ioctl on Linux. Both need admin / root rights; without them
the system trims on its own schedule (Optimize Drives, `fstrim.timer`), and the result screen says which happened.

### Wiping free space

A hidden work folder `.fde-wipe-<random>` is created on the drive and filled with files of overwrite data until
the drive is full; later passes rewrite those same files in place. Then the folder is deleted. Anything deleted
earlier, by any program, is overwritten along the way.

The fill is one thread of unbuffered, aligned writes; when the drive reports it is full, the write size shrinks (in
sector multiples) down to one sector. **The drive the operating system runs from** is refused unless the caller passes
`FreeSpaceOptions::allow_system` (the app asks with an extra tick box, the CLI needs `--allow-system-drive`): while it
is full, programs and updates can fail to save.

### Limits worth knowing

Overwriting in place is reliable on hard drives. On **SSDs and flash** the controller may write to new cells
(wear levelling) and keep old ones until it erases them, and on **copy-on-write or snapshotting file systems**
(Btrfs, ZFS, APFS snapshots, Windows shadow copies) old copies can survive. For those, wipe free space as well, and
for a whole SSD use the drive's own secure-erase or full-disk encryption.

## The app (`src/app/`)

| File | Role |
|---|---|
| `paths.rs` | Everything lives in the install folder next to the program |
| `settings.rs` | `settings.json` (preferences) and `history.json` (finished jobs) |
| `update.rs`, `net.rs` | Update check and download from GitHub releases, verified against `SHA256SUMS.txt` |
| `install/` | Inno Setup on Windows (`installer/fast-disk-eraser.iss`); self-install on Linux / macOS |

## The window

**Windows and macOS: `src/gui/` (GPUI).** A normal window with the system's own title bar (full-size Windows 11
caption buttons, snap layouts; macOS traffic lights). `app.rs` holds the state and everything that isn't drawing
(erase list, jobs on worker threads, updates, settings, toasts); `view.rs` draws the sidebar, pages, job and result
screens, dialogs and toasts and handles keys and dropped files; `theme.rs` has the shared tokens (light and dark,
following the system) and small building blocks. Icons are the bundled Phosphor font. A poll loop runs only while
something is in flight (a job, a folder being measured, an update, a toast, the drive list on screen) and stops by
itself, so the app does no work of its own when idle (GPUI's Windows backend still wakes once per display refresh,
about 1 % of one core). Window size and position are saved in `window.json` in the app folder.

**Linux: `src/ui/` (egui, cargo feature `egui-ui`).** GPUI's Linux backend needs Vulkan and system libraries the
portable glibc-2.28 build can't carry, so Linux keeps the egui window, in the same colours. `app.rs` holds the state,
sidebar, running jobs, dialogs and toasts; `pages.rs` the pages; `theme.rs` and `widgets.rs` the look.

## Command line

`FastDiskEraser --cli drives` lists volumes (with their type, TRIM and the system drive); `FastDiskEraser --cli erase
[--method …] [--verify] [--no-rename] [--yes] <path>…` erases without the window, and `wipe-free` wipes free space
(`--allow-system-drive` for the system drive). See `src/cli.rs` for every option. Paths given without `--cli` open the
window with them on the erase list.
