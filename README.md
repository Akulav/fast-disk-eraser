<div align="center">

<img src="assets/icon.png" alt="Fast Disk Eraser" width="128" height="128">

# Fast Disk Eraser

**Securely erase files, folders and free disk space. Made by Akulav.**

No telemetry. No ads. No bloat. One file per system that installs and updates itself.

[![Version](https://img.shields.io/github/v/release/Akulav/fast-disk-eraser?style=for-the-badge&label=version&color=8b5cf6)](CHANGELOG.md)
[![Downloads](https://img.shields.io/github/downloads/Akulav/fast-disk-eraser/total?style=for-the-badge&color=f4b740)](https://github.com/Akulav/fast-disk-eraser/releases)
[![Commits](https://img.shields.io/github/last-commit/Akulav/fast-disk-eraser/main?style=for-the-badge&label=updated)](https://github.com/Akulav/fast-disk-eraser/commits/main)
[![Build](https://img.shields.io/github/actions/workflow/status/Akulav/fast-disk-eraser/ci.yml?branch=main&style=for-the-badge&label=build)](https://github.com/Akulav/fast-disk-eraser/actions/workflows/ci.yml)

![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?style=flat-square&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-x64-FCC624?style=flat-square&logo=linux&logoColor=black)
![Rust](https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat-square&logo=rust&logoColor=white)
![License](https://img.shields.io/badge/license-source--available-5c6270?style=flat-square)

[Features](#-features) · [Your files](#-your-files-stay-in-one-folder) · [Upgrading](#-upgrading) · [Command line](#%EF%B8%8F-command-line) · [Docs](#-documentation)

### [⬇ Download the latest release](https://github.com/Akulav/fast-disk-eraser/releases/latest)

<sub>Every version is a <a href="https://github.com/Akulav/fast-disk-eraser/releases">GitHub Release</a> with one file per system, its source archives (.zip, .tar.gz) and their SHA-256 checksums.</sub>

</div>

---

## ⬇️ Download

One file per system. The same file installs the app the first time and updates it later.

| Platform | File | Notes |
| :-- | :-- | :-- |
| 🪟 **Windows 10 / 11** (x64) | [`fast-disk-eraser-X.Y.Z-windows-x64-setup.exe`](https://github.com/Akulav/fast-disk-eraser/releases/latest) | Asks where to install. No admin rights needed. |
| 🐧 **Linux** (x64) | [`fast-disk-eraser-X.Y.Z-linux-x64`](https://github.com/Akulav/fast-disk-eraser/releases/latest) | glibc 2.28+, OpenGL, X11 or Wayland. `chmod +x` and run. |

The Windows window is drawn with [GPUI](https://www.gpui.rs) and uses the system's own title bar (full-size
Windows 11 caption buttons with snap layouts); light and dark follow the system. Linux uses an egui window in the same colours.

Every release also has `fast-disk-eraser-X.Y.Z-SHA256SUMS.txt`, so you can check your download.

## ✨ Features

- **Erase files and folders.** Drag them onto the window or pick them. Every byte is overwritten in place, flushed to disk, the name is scrambled several times, then the file is deleted.
- **Wipe free space** on any drive, so files deleted earlier by any program can't be recovered. Optionally cleans the file table too, where NTFS keeps tiny files that a normal fill never reaches.
- **Knows your drive.** It asks the drive whether it is an NVMe SSD, an SSD or a hard disk and whether TRIM is on, then erases accordingly: one file at a time on hard disks, several at once on SSDs, up to 8 on NVMe, and a re-TRIM of the freed space after a free-space wipe on SSDs.
- **Fast and honest progress.** Big files and free space are written in large unbuffered, sector-aligned pieces, with random data (xoshiro256++, several GB/s per core) made on a second thread. The bar shows what reached the disk and never freezes while a cache drains.
- **Safe by default.** Drive roots, system folders, your home folder itself and the app's own folder are refused. Symbolic links and junctions are deleted, never followed. Wiping the free space of the system drive needs an extra confirmation. Optional hold-to-confirm.
- **Quick to use.** Drop files on the window or the program's icon, paste copied paths, or use the keyboard (Windows): Ctrl+O files, Ctrl+Shift+O a folder, Ctrl+V copied paths, Ctrl+1…4 pages, Ctrl+Enter erase.
- **Verify** reads the last pass back and compares it.
- **History** of past erases: counts, sizes and times only, never file names. Can be turned off.
- **Command line** for scripting (see below).
- **One-click updates** from GitHub releases, verified with SHA-256 before anything runs.

### Overwrite methods

| Method | Passes | Pattern |
| :-- | :-: | :-- |
| **Random** (default) | 1 | random data |
| Quick zero | 1 | `0x00` |
| DoD 5220.22-M | 3 | `0x00`, `0xFF`, random |
| DoD 5220.22-M ECE | 7 | the DoD passes, random, the DoD passes again |
| Schneier | 7 | `0xFF`, `0x00`, five random passes |

One random pass is enough for any modern drive. Extra passes only take longer (and wear SSDs).

> [!NOTE]
> **SSDs and USB sticks** decide for themselves where data lands, and keep spare blocks no program can reach. An overwrite can't be guaranteed to hit every old copy there. Erasing still removes the file, and TRIM clears the freed blocks. For an entire SSD, full-disk encryption (BitLocker, FileVault, LUKS) is the safest choice.

## 📁 Your files stay in one folder

Fast Disk Eraser keeps **everything it writes in the folder you install it to**, and nowhere else: not `%APPDATA%`, not `~/.local/share`, not the temp folder.

```text
FastDiskEraser/
  FastDiskEraser.exe   the app
  settings.json        preferences
  history.json         past erases (counts and sizes only)
  window.json          window size and position (window.ron on Linux)
  cache/update/        a downloaded update, until it is installed
  .fde-install         marks the install folder
```

Outside that folder there are only the OS's own entries for an installed app (Start-menu/desktop shortcuts, the uninstall entry), which uninstalling removes. The uninstaller asks whether to keep your settings and history.

**Portable mode:** put an empty `portable.txt` next to the program (or start it with `--portable`) and it never installs, just keeps its files next to itself.

## 🔄 Upgrading

The app checks GitHub for a newer release (can be turned off in Settings). Updating downloads this system's file into `cache/update`, checks its SHA-256 against the release's checksums, then:

- **Windows:** runs the setup silently in update mode. It installs into the same folder and restarts the app.
- **Linux:** swaps the binary in place and restarts.

Running a newer setup or binary by hand updates the existing install too.

## ⌨️ Command line

```text
FastDiskEraser --cli drives
FastDiskEraser --cli erase [--method M] [--verify] [--no-rename] [--yes] <path>...
FastDiskEraser --cli wipe-free [--method M] [--no-file-table] [--allow-system-drive] [--yes] <drive or folder>
FastDiskEraser --version
FastDiskEraser <file or folder>...        # opens the window with them on the erase list
```

Methods: `random` (default), `zero`, `dod3`, `dod7`, `schneier`. Without `--yes` it asks before erasing. `drives` shows
each drive's type (NVMe SSD, SSD, hard disk), TRIM and the system drive; the system drive's free space is only wiped
with `--allow-system-drive`.

<details>
<summary><b>🛠️ For maintainers: building and releases</b></summary>

### Building from source

Needs a recent stable [Rust](https://rustup.rs).

```bash
cargo test --release                        # Windows (GPUI window)
cargo build --release
cargo build --release --features egui-ui    # Linux (egui window); also builds the egui window elsewhere
```

The program is `target/release/FastDiskEraser(.exe)`. Debug builds never offer to install themselves.

Windows setup (needs [Inno Setup 6](https://jrsoftware.org/isinfo.php)):

```bash
iscc /DAppVersion=1.0.0 installer\fast-disk-eraser.iss
```

The setup lands in `dist/`. `assets/make_icons.py` regenerates the icon, banner and installer images.

### Publishing a release

Releases follow the convention shared by every Akulav app ([docs/RELEASING.md](docs/RELEASING.md)):

1. Bump `version` in `Cargo.toml` and date its section in [`CHANGELOG.md`](CHANGELOG.md).
2. Commit as `vX.Y.Z: …`, tag `vX.Y.Z` and push the commit and the tag.
3. The tag runs [`release.yml`](.github/workflows/release.yml): the checks and builds in
   [`ci.yml`](.github/workflows/ci.yml) run again, then a GitHub release is published with `fast-disk-eraser-X.Y.Z-windows-x64-setup.exe`, `fast-disk-eraser-X.Y.Z-linux-x64`
   and `fast-disk-eraser-X.Y.Z-SHA256SUMS.txt` (which also covers the source archives). The notes come from the changelog.

</details>

## 📚 Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it works inside and where each piece of the code lives
- [docs/API.md](docs/API.md): the API reference: the command line, environment variables, files and the update check
- [docs/RELEASING.md](docs/RELEASING.md): versions, the changelog, and how a tag becomes a GitHub release with checksums
- [CLAUDE.md](CLAUDE.md): notes and rules for working on the code

## 🙏 Credits

Window: [GPUI](https://www.gpui.rs) by Zed Industries (Apache-2.0) on Windows, [egui](https://github.com/emilk/egui) on Linux.
Icons by [Phosphor Icons](https://phosphoricons.com) (MIT, `assets/fonts/Phosphor.ttf`). Segoe UI Variable on Windows;
on Linux Inter by Rasmus Andersson (SIL OFL 1.1, see `assets/fonts`) and DejaVu Sans Mono (Bitstream Vera license).

---

<div align="center">

**Made with ❤️ by [Akulav](https://github.com/Akulav)**

<sub>© 2026 Akulav. Source-available under the <a href="LICENSE">Akulav Source-Available License</a>.</sub>

</div>
