# CLAUDE.md

Notes for working on **Fast Disk Eraser**, made by Akulav: securely erases files, folders and free disk space.
Rust; the window is GPUI on Windows (`src/gui/`) and egui on Linux (`src/ui/`, cargo feature `egui-ui`).
One file per OS that installs and updates itself (same model as `akulav-mc-launcher`).

## Commands

```bash
cargo run
cargo test                                   # CI runs: cargo test --release (Linux: --features egui-ui)
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features egui-ui -- -D warnings   # the Linux window, checked on any OS
cargo build --release
cargo test --release stall_benchmark -- --ignored --nocapture  # buffered vs unbuffered pass (scratch temp file)
python assets/make_icons.py                  # regenerate icons
```

Debug builds: `FDE_DATA_DIR=<scratch dir>` keeps settings away from a real install, and `FDE_DEBUG_PAGE`
(`free`, `history`, `settings`, `settings-updates`, `confirm-erase`, `confirm-system`, `run-erase`) opens a screen
directly. `run-erase` erases the paths given on the command line at once: only ever pass scratch files.

## Layout

- `src/core/` — the erasing engine: `erase.rs` (files/folders), `freespace.rs` (free-space wipe), `method.rs`
  (overwrite methods / passes), `media.rs` (drive type, TRIM, system drive, erase strategy), `io.rs` (unbuffered
  aligned writes, random-data thread), `rng.rs`, `drives.rs`, `progress.rs`
- `src/app/` — app plumbing: `paths.rs`, `settings.rs`, `net.rs`, `update.rs` (GitHub releases + checksums),
  `install/` (Windows / Unix self-install)
- `src/gui/` — GPUI window for Windows (`app.rs` state, `view.rs` drawing, `theme.rs` tokens + widgets)
- `src/ui/` — egui window for Linux (`app.rs`, `pages.rs`, `theme.rs`, `widgets.rs`); `src/cli.rs` — CLI flags
- `installer/fast-disk-eraser.iss` — Inno Setup script. **Never change its AppId.**

## Rules

- **This program destroys data.** Never run an erase in tests or manual checks against anything but a scratch file
  or folder you created for it. Never point it at a real drive, the repo, or the user's folders.
- Erasure must fail loudly: if a pass, flush or delete fails, report it; never report success for a partial wipe.
- Don't follow symlinks/junctions out of the selected folder when erasing a tree.
- The system drive's free space is only wiped with `allow_system` (UI tick box / `--allow-system-drive`).
- Both windows change together: a feature in `src/gui/` usually needs its twin in `src/ui/` (check with the egui-ui clippy).
- Release asset names are read by installed copies' updater: keep them. Version in `Cargo.toml`; `Cargo.lock` is
  committed.
- Linux-only code can't be built on the Windows dev machine: review by hand, let CI check it.

## Releases

The convention shared by every Akulav app, in [docs/RELEASING.md](docs/RELEASING.md): SemVer, one version file,
`CHANGELOG.md` with `## [X.Y.Z] - YYYY-MM-DD` sections, a release commit `vX.Y.Z: <summary>` tagged `vX.Y.Z`.
Pushing the tag runs `.github/workflows/release.yml`: `ci.yml` again (its build jobs leave the release files as
artifacts), then a release with `fast-disk-eraser-X.Y.Z-windows-x64-setup.exe`, `fast-disk-eraser-X.Y.Z-linux-x64` and
`fast-disk-eraser-X.Y.Z-SHA256SUMS.txt` (also covering the source archives), plus the pre-1.6.0 names while `OLD_NAMES` is on.
A push to `main` only runs `ci.yml`. `bash .github/scripts/version.sh` (the same in every repository) checks the
version file against the changelog; with a tag it prints that version's notes.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships. It is local only (`graphify-out/` is git-ignored).

Rules:
- When graphify-out/graph.json exists, run `graphify query "<question>"` before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. Read raw files only for lines the graph or an earlier read already located. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost). If graphify-out/ is missing, rebuild it the same way.
