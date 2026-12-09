//! Linux: the downloaded binary installs itself into a folder the user picks:
//! `<folder>/FastDiskEraser`, plus an app-menu entry, icon, Desktop shortcut and a
//! `fast-disk-eraser` command in `~/.local/bin`.
//!
//! The folder is remembered in `<config dir>/fast-disk-eraser/install-dir` so a newer download can
//! offer to update it; everything the app writes goes into that same folder.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use super::{installed_root, installed_version, same_path, sibling, swap_in, write_marker, Offer, EXE_NAME, NEW_SUFFIX};
use crate::app::update::{is_newer, CURRENT_VERSION};

fn pointer_file() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("fast-disk-eraser").join("install-dir"))
}

pub fn remembered_root() -> Option<PathBuf> {
    let text = std::fs::read_to_string(pointer_file()?).ok()?;
    let dir = text.trim();
    (!dir.is_empty()).then(|| PathBuf::from(dir))
}

fn remember(root: &Path) -> Result<()> {
    let file = pointer_file().context("no config folder")?;
    std::fs::create_dir_all(file.parent().unwrap())?;
    std::fs::write(&file, root.to_string_lossy().as_bytes())?;
    Ok(())
}

fn forget() {
    if let Some(f) = pointer_file() {
        let _ = std::fs::remove_file(&f);
        if let Some(d) = f.parent() {
            let _ = std::fs::remove_dir(d);
        }
    }
}

pub fn default_install_dir() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    dirs::data_local_dir().unwrap_or_else(|| home.join(".local/share")).join("FastDiskEraser")
}

/// The program inside an install folder.
pub fn installed_bin(root: &Path) -> PathBuf {
    root.join(EXE_NAME)
}

pub fn startup_offer() -> Offer {
    match installed_root() {
        Some(root) => {
            let installed = installed_version(&root);
            let missing = !installed_bin(&root).is_file();
            if missing || installed.as_deref().is_none_or(|v| is_newer(CURRENT_VERSION, v)) {
                Offer::Update { root, installed }
            } else {
                Offer::None
            }
        }
        None => Offer::Install { suggested: default_install_dir() },
    }
}

pub fn on_installed_start(root: &Path) {
    // Keep the marker's version current after in-app updates, and the folder remembered.
    if super::installed_version(root).as_deref() != Some(CURRENT_VERSION) {
        let _ = write_marker(root);
    }
    if remembered_root().is_none_or(|r| !same_path(&r, root)) {
        let _ = remember(root);
    }
}

/// Copy this binary into `root`, mark and remember the folder, add menu entries.
fn install_to(root: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(root).with_context(|| format!("could not create {}", root.display()))?;
    let me = std::env::current_exe()?;
    let bin = installed_bin(root);
    if !same_path(&me, &bin) {
        let staged = sibling(&bin, NEW_SUFFIX);
        std::fs::copy(&me, &staged).with_context(|| format!("could not copy the app to {}", bin.display()))?;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
        swap_in(&staged, &bin)?;
    }
    #[cfg(target_os = "linux")]
    linux::integrate(&bin);
    write_marker(root)?;
    remember(root)?;
    Ok(bin)
}

fn launch(root: &Path, bin: &Path, args: &[&str]) -> Result<()> {
    Command::new(bin).args(args).current_dir(root).spawn().map(|_| ()).context("installed, but could not start it")
}

pub fn install_and_launch(root: &Path, args: &[&str]) -> Result<()> {
    let bin = install_to(root)?;
    launch(root, &bin, args)
}

/// Next to the running program, inside the install folder.
pub fn staging_path() -> Result<PathBuf> {
    Ok(sibling(&std::env::current_exe()?, NEW_SUFFIX))
}

/// Swap the verified binary in place and start it.
pub fn apply_update(staged: &Path) -> Result<()> {
    let exe = std::env::current_exe()?;
    std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755))?;
    swap_in(staged, &exe)?;
    Command::new(&exe).args(["--updated-from", CURRENT_VERSION]).spawn().map(|_| ()).context("updated, but could not restart")
}

/// Remove the install (and with `delete_data` the app's settings and history in it).
pub fn uninstall(delete_data: bool) -> Result<()> {
    let root = installed_root().context("Fast Disk Eraser is not installed")?;
    #[cfg(target_os = "linux")]
    linux::remove_integration();
    // A running binary can be deleted on Linux; the process keeps its copy until it exits.
    let bin = installed_bin(&root);
    for p in [bin.clone(), sibling(&bin, ".old"), sibling(&bin, ".new")] {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_file(root.join(super::MARKER));
    forget();
    if delete_data {
        super::delete_data(&root);
    }
    let _ = std::fs::remove_dir(&root);
    Ok(())
}

pub fn uninstall_interactive() {
    use std::io::{IsTerminal, Write};
    let ask = |q: &str| {
        print!("{q} [y/N] ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).is_ok() && matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    };
    if !std::io::stdin().is_terminal() {
        eprintln!("Run `fast-disk-eraser --uninstall` from a terminal, or use Settings → Uninstall in the app.");
        return;
    }
    let Some(root) = installed_root() else {
        println!("Fast Disk Eraser is not installed.");
        return;
    };
    if !ask(&format!("Uninstall Fast Disk Eraser from {}?", root.display())) {
        return;
    }
    let delete_data = ask("Also delete its settings and history?");
    match uninstall(delete_data) {
        Ok(()) => println!("Fast Disk Eraser has been uninstalled."),
        Err(e) => eprintln!("Uninstall failed: {e:#}"),
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    const APP_ID: &str = "fast-disk-eraser";
    static ICON: &[u8] = include_bytes!("../../../assets/icon.png");

    fn applications_dir() -> Option<PathBuf> {
        dirs::data_local_dir().map(|d| d.join("applications"))
    }
    fn icon_path() -> Option<PathBuf> {
        dirs::data_local_dir().map(|d| d.join("icons/hicolor/256x256/apps").join(format!("{APP_ID}.png")))
    }
    fn bin_link() -> Option<PathBuf> {
        dirs::home_dir().map(|h| h.join(".local/bin").join(APP_ID))
    }
    fn desktop_shortcut() -> Option<PathBuf> {
        dirs::desktop_dir().filter(|d| d.is_dir()).map(|d| d.join(format!("{APP_ID}.desktop")))
    }

    /// Quote a path for a .desktop `Exec=` key (freedesktop spec: escape " ` $ \ inside quotes).
    fn exec_quote(p: &Path) -> String {
        let mut out = String::from("\"");
        for c in p.to_string_lossy().chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('"');
        out
    }

    pub fn desktop_entry(exe: &Path) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=Fast Disk Eraser\nGenericName=Secure File Eraser\nComment=Securely erase files and free disk space - made by Akulav\nExec={}\nIcon={APP_ID}\nTerminal=false\nCategories=Utility;System;Security;\nKeywords=erase;shred;wipe;delete;secure;privacy;\nStartupWMClass={APP_ID}\n",
            exec_quote(exe)
        )
    }

    fn write_executable(path: &Path, contents: &str) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(path, contents)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
    }

    /// App menu entry, icon, desktop shortcut and terminal command. Each step is best-effort.
    pub fn integrate(exe: &Path) {
        let entry = desktop_entry(exe);
        if let Some(icon) = icon_path() {
            let _ = std::fs::create_dir_all(icon.parent().unwrap());
            if let Err(e) = std::fs::write(&icon, ICON) {
                eprintln!("icon: {e}");
            }
        }
        if let Some(dir) = applications_dir() {
            if let Err(e) = write_executable(&dir.join(format!("{APP_ID}.desktop")), &entry) {
                eprintln!("menu entry: {e}");
            }
            let _ = std::process::Command::new("update-desktop-database").arg(&dir).output();
        }
        if let Some(shortcut) = desktop_shortcut() {
            if write_executable(&shortcut, &entry).is_ok() {
                // GNOME only launches desktop files marked trusted.
                let _ = std::process::Command::new("gio").args(["set"]).arg(&shortcut).args(["metadata::trusted", "true"]).output();
            }
        }
        if let Some(link) = bin_link() {
            let _ = std::fs::create_dir_all(link.parent().unwrap());
            let _ = std::fs::remove_file(&link);
            let _ = std::os::unix::fs::symlink(exe, &link);
        }
    }

    pub fn remove_integration() {
        if let Some(dir) = applications_dir() {
            let _ = std::fs::remove_file(dir.join(format!("{APP_ID}.desktop")));
            let _ = std::process::Command::new("update-desktop-database").arg(&dir).output();
        }
        for p in [icon_path(), desktop_shortcut(), bin_link()].into_iter().flatten() {
            let _ = std::fs::remove_file(p);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn desktop_entry_quotes_exec() {
            let e = desktop_entry(Path::new("/home/a b/$x/FastDiskEraser"));
            assert!(e.contains(r#"Exec="/home/a b/\$x/FastDiskEraser""#), "{e}");
            assert!(e.contains("Icon=fast-disk-eraser"));
            assert!(e.starts_with("[Desktop Entry]\n"));
        }
    }
}
