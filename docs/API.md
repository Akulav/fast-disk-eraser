# API reference

Fast Disk Eraser is a desktop program with no server and no account. Its interfaces are the ones other programs and
scripts can rely on: the **command line**, the **start-up flags** the installer and updater use, the **environment
variables** for testing, the **files** it writes, and the **one network request** it makes, the update check against
this repository's GitHub releases. This page documents each: what it does, how and why. The code it describes is in
`src/cli.rs`, `src/app/install/`, `src/app/paths.rs`, `src/app/settings.rs` and `src/app/update.rs`.

| Interface | Used by | Where |
|---|---|---|
| [Command line](#command-line---cli) | scripts, troubleshooting | `src/cli.rs` |
| [Start-up flags](#start-up-flags) | the setup, the Linux self-installer, the updater | `src/main.rs`, `src/app/install/` |
| [Environment variables](#environment-variables) | tests, portable use | `src/app/paths.rs`, `src/app/install/`, `src/app/update.rs` |
| [Files](#files) | the app itself | `src/app/paths.rs` |
| [Update check](#update-check) | installed copies | `src/app/update.rs` |
| [Release files](#release-files) | installed copies, people downloading | `.github/workflows/release.yml` |

---

## Command line (`--cli`)

`FastDiskEraser --cli <command> …` runs without a window and exits with a status code. It exists for scripting and
for troubleshooting a machine where the window can't start. It reads the same `settings.json` as the window, so the
defaults are the user's own (method, verify, rename, threads); flags override them for one run.

```text
FastDiskEraser --cli drives
FastDiskEraser --cli erase [--method M] [--verify] [--no-rename] [--yes] <path>...
FastDiskEraser --cli wipe-free [--method M] [--no-file-table] [--allow-system-drive] [--yes] <drive or folder>
```

| Command | What it does | Exit status |
|---|---|---|
| `drives` | Lists every drive: label, mount point, free and total space, file system, media kind (SSD, NVMe, HDD, USB…), TRIM support, removable and system-drive marks | `0` |
| `erase <path>...` | Overwrites every file under the paths in place, scrambles each name, deletes it, then removes the folders | `0` all erased, `1` refused or some failed, `2` usage error |
| `wipe-free <drive or folder>` | Overwrites all free space on that drive, so files deleted earlier can't be recovered | `0` done, `1` refused, cancelled or failed, `2` usage error |
| none or unknown | Prints the usage | `2` |

| Flag | Meaning |
|---|---|
| `--method M`, `-m M` | Overwrite method (below). Default: the setting (`random`) |
| `--verify` | Read the last pass back and compare (`erase`) |
| `--no-rename` | Delete without renaming first (`erase`) |
| `--no-file-table` | Skip the small-file pass that cleans the file table (`wipe-free`) |
| `--allow-system-drive` | Allow `wipe-free` on the drive the operating system runs from |
| `--yes`, `-y` | Don't ask. Without it the command asks for `YES` on a terminal and refuses when not run from one |

**Methods** (`Method::parse`): `zero` (one pass of `0x00`), `random` (one pass of random data, the default),
`dod3` (`0x00`, `0xFF`, random: DoD 5220.22-M), `dod7` (the DoD passes twice with random data between: DoD
5220.22-M ECE), `schneier` (`0xFF`, `0x00`, five random passes).

**How `erase` works** (`src/core/erase.rs`): every file is opened for writing (read-only flag cleared), and each pass
overwrites the whole file rounded up to the next 4 KiB, so the slack after the last byte is covered too, followed by
an `fsync`. Files of 4 KiB and more get large unbuffered writes aligned to the sector size, several files at once on
SSDs and one at a time on hard disks. Then the file is truncated to 0 bytes, renamed a few times to random names of the
same length (the old name must not survive in the directory entry) and deleted. Links and junctions are deleted, never
followed. Refused before anything is touched (`protected_reason`): the root of a drive (use `wipe-free`), the home folder itself, the operating system's folders (on Windows `Windows`, `Program Files`, `ProgramData`, `Users` on the system drive) and the program's own folder.

**How `wipe-free` works** (`src/core/freespace.rs`): a hidden folder `.fde-wipe-<random>` on the drive is filled
with files of overwrite data (at most 4 GiB each, for FAT32) until the drive is full; further passes rewrite them in
place. Unless `--no-file-table`, thousands of tiny files then take over the file-table records of deleted small files
(NTFS keeps files under ~700 bytes inside the table, where a normal fill never reaches). Everything is flushed and
deleted, also on cancel or failure. On SSDs with TRIM the freed space is re-trimmed when the program has the rights.
The system drive needs `--allow-system-drive` because filling it can upset running programs. On flash drives the
command notes that extra passes only add wear.

## Start-up flags

Flags the program understands when started normally (`src/main.rs`, `install::on_startup`). The setup, the Linux
self-installer and the updater pass them; people rarely need them.

| Flag | Set by | Effect |
|---|---|---|
| `--version` | anyone | Prints the version and exits |
| `--installed` | the setup / self-installer, right after a fresh install | The window greets a first start |
| `--updated-from <version>` | the updater, after replacing the program | The window says what changed since that version |
| `--uninstall` | people on Linux (Settings → Uninstall does the same) | Asks, then removes the install folder and its menu entries |
| `--portable` | people | Runs from where it is and keeps its files next to it (same as `FDE_PORTABLE=1`) |
| `--here` | people | Don't offer to install; run from the current location this once |

## Environment variables

| Variable | Effect | Why |
|---|---|---|
| `FDE_DATA_DIR` | Use this folder for settings, history and the update cache | Tests run against a scratch folder |
| `FDE_PORTABLE=1` | Same as `--portable` | A USB-stick copy never installs itself |
| `FDE_UPDATE_URL` | Read the "latest release" JSON from this URL instead of GitHub | Tests point an update check at a fake release |
| `FDE_DEBUG_PAGE` | Debug builds: open a screen directly (`free`, `history`, `settings`, `settings-updates`, `confirm-erase`, `confirm-system`, `run-erase`). `run-erase` erases the command-line paths at once | Screenshots and UI work |

## Files

Everything the app writes lives in **one folder**: the install folder chosen at install time, next to the program
(`src/app/paths.rs`). Nothing goes to `%APPDATA%`, `~/.local/share` or `%TEMP%`, so deleting the folder removes every
trace except the operating system's own entries (shortcuts, the uninstall entry, the remembered folder on Linux in
`<config dir>/fast-disk-eraser/install-dir`).

| File | Contents |
|---|---|
| `settings.json` | `method`, `free_method`, `verify`, `rename`, `threads` (default: cores, at most 4), `clean_file_table`, `keep_history`, `check_updates`, `hold_to_confirm`. Missing keys take their defaults, so old files keep working |
| `history.json` | Past jobs: when, kind, method, item count, bytes, seconds, failures, cancelled, drive. **Never file names**: the history must not undo the erase |
| `window.json` (`window.ron` on Linux) | Window size and position |
| `cache/update/` | A downloaded update, until it is installed |
| `.fde-install` | Marks the folder as an install folder and holds the installed version |

Settings and history are written atomically (temporary file, then rename), so a crash can't leave half a file.

## Update check

When `check_updates` is on, the program asks GitHub once at start, from a worker thread:

1. `GET https://api.github.com/repos/Akulav/fast-disk-eraser/releases/latest` (or `FDE_UPDATE_URL`), with the
   program's own user agent, 15 s to connect and 30 s for the answer.
2. Drafts and pre-releases are ignored. The tag's leading `v` is dropped and the version compared numerically with
   the running one (`1.10.0` > `1.9.0`).
3. The release must have **this system's file** and `fast-disk-eraser-X.Y.Z-SHA256SUMS.txt`, both with that version in the name. The checksum line for the file
   (`<hex>  <name>`) is read; without it no update is offered.
4. The user decides. The file is downloaded into `cache/update/`, its SHA-256 compared with that line, and only then
   applied: on Windows the setup runs with `/UPDATE` into the same folder; on Linux the binary in the install folder is
   swapped and the program restarted with `--updated-from <old version>`.

Why this design: no update server of our own, no telemetry (the request carries no identifier), and a file that was
changed or cut short on the way is refused.

## Release files

Every release has exactly these files (`.github/workflows/release.yml`). Their names are part of the API:
installed copies look for them, so they never change.

| File | System | What it is |
|---|---|---|
| `fast-disk-eraser-X.Y.Z-windows-x64-setup.exe` | Windows 10/11 x64 | Inno Setup: installs, and run again (or by the updater) updates the same folder |
| `fast-disk-eraser-X.Y.Z-linux-x64` | Linux x64, glibc 2.28+ | The program; it offers to install itself into a folder you pick |
| `fast-disk-eraser-X.Y.Z-SHA256SUMS.txt` | all | SHA-256 of the two files above and of the source archives (`fast-disk-eraser-X.Y.Z.zip`, `.tar.gz`) |

While `OLD_NAMES` is on in `release.yml`, a release also has the same files as `FastDiskEraser-setup.exe`,
`FastDiskEraser-linux-x64` and `SHA256SUMS.txt`: copies up to 1.5.3 look for those names.

Plus GitHub's own "Source code (zip)" and "(tar.gz)". How releases are made: [RELEASING.md](RELEASING.md).
