# Changelog

All notable changes to Fast Disk Eraser are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).
Older versions are described on the [releases page](https://github.com/Akulav/fast-disk-eraser/releases).

## [1.6.0] - 2026-12-22

### Changed

- Release files are named the same way in every Akulav project: `fast-disk-eraser-X.Y.Z-windows-x64-setup.exe`, `fast-disk-eraser-X.Y.Z-linux-x64` and `fast-disk-eraser-X.Y.Z-SHA256SUMS.txt`. The app looks for these names from now on. This release also carries the old names, so installed copies update to it as usual.

## [1.5.3] - 2026-12-21

### Added

- [docs/API.md](docs/API.md): the full API reference (command line, environment variables, files, update check).
- [docs/RELEASING.md](docs/RELEASING.md): versions, the changelog and how a tag becomes a release with checksums.

### Changed

- Releases follow the convention shared by every Akulav app ([docs/RELEASING.md](docs/RELEASING.md)): pushing a `vX.Y.Z` tag publishes the release (a push to `main` only runs the checks), and `SHA256SUMS.txt` now also lists the SHA-256 of the source archives. The workflows are `ci.yml` (checks and builds) and `release.yml`. The release file names are unchanged, so installed copies keep updating.

## [1.5.2] - 2026-12-19

### Changed
- **Wipe free space:** the two notes at the bottom are now one shorter note.

## [1.5.1] - 2026-12-10

### Fixed
- **Choosing files or folders could crash the app on Windows** (clicking the drop area, Add files, Add folder or
  Ctrl+O). The picker is now the window's own dialog: it opens without blocking the window and keeps the window
  locked until it closes.

## [1.5.0] - 2026-12-10

### Removed
- **macOS support.** Releases now ship Windows and Linux only; there is no `FastDiskEraser-macos-arm64` any more and
  copies installed on a Mac no longer get updates.

### Changed
- **Erase files and Wipe free space fit on one screen.** The method list shows each method on one line (only the
  chosen one explains itself), the options sit in the card with the Erase / Wipe button, and the notes moved under the
  file list or drive list, so the right column no longer scrolls.
- **Settings tabs** spread across the whole tab bar instead of bunching up on the left.

## [1.4.0] - 2026-11-29

### Added
- **The erase adapts to the drive.** Fast Disk Eraser asks the drive what it is (NVMe SSD, SSD or hard disk, whether
  TRIM is on, its sector size; on Windows straight from the drive, no admin rights needed) and erases accordingly:
  one file at a time on hard disks (parallel writes make the heads jump), up to 4 at once on SSDs and 8 on NVMe
  drives. The drive list shows the type, TRIM and which drive is the system drive.
- **Re-TRIM after a free-space wipe** on SSDs with TRIM, so the drive clears the freed blocks right away (needs
  administrator / root rights; otherwise the system does it on its own schedule, and the result says so).
- **Advice on flash drives:** on SSDs and USB sticks, methods with more than one pass are marked, because extra passes
  only add wear there.
- **Open the app with files** (Send to, dropping files on the program's icon, `FastDiskEraser.exe <path>…`): they go
  to the erase list. Nothing is erased until you confirm.
- **Paste path** button and keyboard shortcuts (Windows and macOS): Ctrl+O add files, Ctrl+Shift+O add a folder,
  Ctrl+V add copied paths, Ctrl+1…4 pages, Ctrl+Enter erase / wipe, Enter confirm, Esc close.

### Changed
- **A new window on Windows and macOS, built with GPUI** (the engine behind the Zed editor): the system's own title bar
  with the full-size Windows 11 minimise / maximise / close buttons and snap layouts, light and dark mode following the
  system, and the colours shared by Akulav's apps (AutoNode, AkulavBox). It uses about half the memory of the old
  window (working set 158 → 87 MB). Linux keeps the egui window, now in the same colours.
- **Big files and free space are written around the file cache** (unbuffered, sector-aligned 4 MB writes, the random
  data made on a second thread). The progress bar shows what really reached the disk and never sits still while the
  cache drains (longest stall in one 2 GB pass: 3.7 s → 0.03 s), the pass is about 15 % faster, and a free-space wipe no
  longer pushes every other program's files out of memory.
- The protected Windows folders are found from the system instead of assuming drive `C:`.

### Security
- **The system drive needs an extra confirmation** before its free space is wiped (a tick box in the app,
  `--allow-system-drive` on the command line): while it is full, programs and Windows updates can fail to save.
- As before, drive roots, system folders, the home folder and the app's own folder
  are refused, and links are never followed.

## [1.3.0] - 2026-11-21

### Changed
- **Centred pages that grow with the window:** every page sits in a centred column instead of hugging the left edge,
  and the Method / Options column is wider, so a maximized window shows everything without scrolling.
- **Settings in tabs:** Erasing, Updates, Storage and About, each on its own screen.

## [1.2.0] - 2026-11-21

### Changed
- **New look:** Windows 11's dark style, like Akulav's other apps: a flat #202020 window, #2b2b2b cards with hairline
  borders, the Windows accent blue (black text on the main button), a flat progress ring, 4 px controls and 8 px
  cards, Windows-style switches and navigation, and Segoe UI on Windows (Inter elsewhere). Erasing stays red. No
  more glows or gradients.

### Security
- The Windows, Program Files and ProgramData folders are found from the system, so they are protected on any drive
  (not only `C:`), and nothing inside the Windows folder can be picked for erasing.

## [1.1.1] - 2026-11-20

### Changed
- Docs: a new `docs/ARCHITECTURE.md` (how files and free space are erased, and the limits on SSDs and
  copy-on-write file systems), linked from the README.