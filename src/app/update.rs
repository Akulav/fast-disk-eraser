//! Update check against GitHub releases.
//!
//! Every release carries one file per OS plus the checksums, named like in every Akulav repository:
//!
//! | OS            | asset                                        | applied by                                |
//! | ------------- | -------------------------------------------- | ----------------------------------------- |
//! | Windows x64   | `fast-disk-eraser-X.Y.Z-windows-x64-setup.exe` | running the setup silently in update mode |
//! | Linux x64     | `fast-disk-eraser-X.Y.Z-linux-x64`           | swapping the binary in the install folder |
//! | all           | `fast-disk-eraser-X.Y.Z-SHA256SUMS.txt`      | checked before anything is applied        |
//!
//! An update is only offered when the release has a checksum for this OS's file. Downloading and
//! applying is done by [`super::install`].

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;

use super::net;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AUTHOR: &str = "Akulav";
pub const APP_NAME: &str = "Fast Disk Eraser";
pub const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");
pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/Akulav/fast-disk-eraser/releases/latest";

/// The setup's name on disk (as built, and as the updater saves it).
pub const SETUP_NAME: &str = "FastDiskEraser-setup.exe";

/// Release file names are `<repo>-<version><suffix>`. Installed copies look for them: never change them.
const ASSET_PREFIX: &str = "fast-disk-eraser";
const WINDOWS_SUFFIX: &str = "-windows-x64-setup.exe";
const LINUX_SUFFIX: &str = "-linux-x64";
const SUMS_SUFFIX: &str = "-SHA256SUMS.txt";

/// `fast-disk-eraser-1.6.0-linux-x64` for ("1.6.0", "-linux-x64").
fn asset_name(version: &str, suffix: &str) -> String {
    format!("{ASSET_PREFIX}-{version}{suffix}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub notes_url: String,
}

/// The ending of this OS's release file, or `None` where no build is published.
fn this_os_suffix() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some(WINDOWS_SUFFIX)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(LINUX_SUFFIX)
    } else {
        None
    }
}

/// Compare dotted versions numerically ("1.10.0" > "1.9.0"). Non-numeric parts compare as 0.
pub fn is_newer(remote: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> { v.trim_start_matches(['v', 'V']).split(['.', '-', '+']).map(|p| p.parse().unwrap_or(0)).collect() };
    let (a, b) = (parse(remote), parse(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Find `name` in a checksum list (`<hex>  <name>` or `<hex> *<name>`).
pub fn find_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let hash = it.next()?;
        let file = it.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// A usable release: its version, and this OS's file with its checksum list.
struct Picked {
    version: String,
    asset: String,
    file_url: String,
    sums_url: String,
}

/// The file ending in `suffix` of `release`, or `None` when the release isn't usable.
fn pick(release: &GhRelease, suffix: &str) -> Option<Picked> {
    if release.draft || release.prerelease {
        return None;
    }
    let version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    let asset = asset_name(&version, suffix);
    let url = |name: &str| release.assets.iter().find(|a| a.name == name).map(|a| a.browser_download_url.clone());
    let (file_url, sums_url) = (url(&asset)?, url(&asset_name(&version, SUMS_SUFFIX))?);
    Some(Picked { version, asset, file_url, sums_url })
}

/// Newer release for this OS, if any. Blocking: call from a worker thread.
pub fn check() -> Result<Option<UpdateInfo>> {
    let Some(suffix) = this_os_suffix() else { return Ok(None) };
    let client = net::client()?;
    // FDE_UPDATE_URL points a test build at another releases/latest-style JSON document.
    let url = std::env::var("FDE_UPDATE_URL").unwrap_or_else(|_| LATEST_RELEASE_API.to_string());
    let release: GhRelease = net::get_json(&client, &url).context("could not reach GitHub")?;
    let Some(Picked { version, asset, file_url, sums_url }) = pick(&release, suffix) else { return Ok(None) };
    if !is_newer(&version, CURRENT_VERSION) {
        return Ok(None);
    }
    let sums = net::get_text(&client, &sums_url)?;
    let sha256 = find_sum(&sums, &asset).ok_or_else(|| anyhow!("release {version} has no checksum for {asset}"))?;
    Ok(Some(UpdateInfo { version, url: file_url, sha256, notes_url: release.html_url }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_ordering() {
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("1.10", "1.9.9"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(is_newer("v2", "1.5.5"));
    }

    #[test]
    fn sums_parsing() {
        let a = "a".repeat(64);
        let (win, linux) = (asset_name("1.6.0", WINDOWS_SUFFIX), asset_name("1.6.0", LINUX_SUFFIX));
        let s = format!("{a}  {win}\n{} *{linux}\n", "B".repeat(64));
        assert_eq!(find_sum(&s, &win), Some(a));
        assert_eq!(find_sum(&s, &linux), Some("b".repeat(64)));
        assert_eq!(find_sum(&s, "FastDiskEraser-other"), None);
        assert_eq!(find_sum("zz  x\n", "x"), None);
    }

    #[test]
    fn picks_release_assets() {
        // written out in full: these names are what release.yml publishes
        let json = r#"{"tag_name":"v1.6.0","assets":[
            {"name":"FastDiskEraser-setup.exe","browser_download_url":"https://x/old"},
            {"name":"SHA256SUMS.txt","browser_download_url":"https://x/oldsums"},
            {"name":"fast-disk-eraser-1.6.0-windows-x64-setup.exe","browser_download_url":"https://x/setup.exe"},
            {"name":"fast-disk-eraser-1.6.0-SHA256SUMS.txt","browser_download_url":"https://x/sums"}]}"#;
        let r: GhRelease = serde_json::from_str(json).unwrap();
        let p = pick(&r, WINDOWS_SUFFIX).unwrap();
        assert_eq!((p.version.as_str(), p.file_url.as_str(), p.sums_url.as_str()), ("1.6.0", "https://x/setup.exe", "https://x/sums"));
        assert_eq!(p.asset, "fast-disk-eraser-1.6.0-windows-x64-setup.exe");
        assert!(pick(&r, LINUX_SUFFIX).is_none(), "no file for this OS: no update");
        let other: GhRelease = serde_json::from_str(&json.replace("v1.6.0", "v1.7.0")).unwrap();
        assert!(pick(&other, WINDOWS_SUFFIX).is_none(), "files of another version are not this release's");
        let pre: GhRelease = serde_json::from_str(&json.replace("\"tag_name\"", "\"prerelease\":true,\"tag_name\"")).unwrap();
        assert!(pick(&pre, WINDOWS_SUFFIX).is_none());
    }
}
