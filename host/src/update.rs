//! Auto-update: at most once a day, while the browser runs the helper, install a newer
//! GitHub release of this repo. The extension then reloads itself with the new files.

use crate::{hidden, install_dir, report};
use serde_json::{json, Value};
use std::fs;
use std::time::{Duration, SystemTime};

const REPO: &str = "syentio/soundcloud-discord-presence";
const CHECK_EVERY: Duration = Duration::from_secs(24 * 3600);

/// "v1.10.0" -> (1, 10, 0). None for anything that isn't a plain x.y.z version.
pub fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

pub fn check_in_background() {
    std::thread::spawn(|| match update() {
        Ok(Some(version)) => {
            eprintln!("Updated to {version}");
            report(&json!({ "updated": version })); // extension reloads with the new files
        }
        Ok(None) => {}
        Err(e) => eprintln!("Update check failed: {e}"),
    });
}

fn update() -> Result<Option<String>, String> {
    let dir = install_dir()?;
    let exe = dir.join("SoundCloudRPC.exe");
    let old = dir.join("SoundCloudRPC.old.exe");
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // Only the installed copy updates itself, not dev builds or a downloaded installer.
    if me.canonicalize().ok() != exe.canonicalize().ok() {
        return Ok(None);
    }
    let _ = fs::remove_file(&old); // left over from the previous update

    let stamp = dir.join("last-update-check");
    let age = fs::metadata(&stamp).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
    if age.is_some_and(|age| age < CHECK_EVERY) {
        return Ok(None);
    }
    fs::write(&stamp, b"").map_err(|e| e.to_string())?; // also when offline: retry tomorrow, not every play

    let latest: Value = serde_json::from_slice(&curl(&[&format!("https://api.github.com/repos/{REPO}/releases/latest")])?)
        .map_err(|e| e.to_string())?;
    let tag = latest["tag_name"].as_str().ok_or("latest release has no tag")?;
    let newer = match (parse_version(tag), parse_version(env!("CARGO_PKG_VERSION"))) {
        (Some(new), Some(current)) => new > current,
        _ => return Err(format!("unexpected version {tag}")),
    };
    if !newer {
        return Ok(None);
    }

    // Built from the repo and tag, never from a URL in the response.
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/SoundCloudRPC.exe");
    let download = dir.join("SoundCloudRPC.new.exe");
    curl(&["-o", &download.to_string_lossy(), &url])?;
    let bytes = fs::read(&download).map_err(|e| e.to_string())?;
    if bytes.len() < 100_000 || !bytes.starts_with(b"MZ") {
        let _ = fs::remove_file(&download);
        return Err("download is not a Windows program".into());
    }

    // A running exe can be renamed but not overwritten.
    fs::rename(&exe, &old).map_err(|e| e.to_string())?;
    let rollback = |why: String| {
        let _ = fs::remove_file(&exe);
        let _ = fs::rename(&old, &exe);
        Err(why)
    };
    if let Err(e) = fs::rename(&download, &exe) {
        return rollback(e.to_string());
    }
    // The new exe unpacks its own extension files and re-registers with the browsers.
    match hidden(&exe.to_string_lossy()).arg("--update-files").status() {
        Ok(s) if s.success() => Ok(Some(tag.trim_start_matches('v').to_string())),
        _ => rollback("new version failed to install its files".into()),
    }
}

/// curl ships with Windows 10 1803+ and 11, so no HTTP library is needed.
fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = hidden("curl.exe")
        .args(["-sSfL", "--max-time", "120", "-A", "SoundCloudRPC-updater", "--proto", "=https"])
        .args(args)
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    #[test]
    fn compares_versions_numerically() {
        assert_eq!(parse_version("v1.10.0"), Some((1, 10, 0)));
        assert!(parse_version("v1.10.0") > parse_version("1.9.3")); // not string order
        assert_eq!(parse_version("v1.5.0-beta"), None);
        assert_eq!(parse_version("1.5"), None);
        assert_eq!(parse_version("1.5.0.1"), None);
    }
}
