//! Auto-update from GitHub releases (p1e2r/BermudaPOS).
//!
//! Windows: downloads `BermudaPOS-Setup.exe` and runs it with `--update`
//! (silent, keeps data, reopens the app). macOS: downloads
//! `BermudaPOS-macOS.zip`, swaps the .app bundle and reopens it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

pub const REPO: &str = "p1e2r/BermudaPOS";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const WINDOWS_ASSET: &str = "BermudaPOS-Setup.exe";
pub const MAC_ASSET: &str = "BermudaPOS-macOS.zip";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    /// Download for this OS, if the release has one.
    pub asset_url: Option<String>,
}

fn agent() -> ureq::Agent {
    let tls = crate::tls::ureq_config();
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .tls_config(tls)
        .build()
        .into()
}

/// "v1.2.3" / "1.2" -> (1,2,3)
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>());
    let a = it.next()?.ok()?;
    let b = it.next().unwrap_or(Ok(0)).ok()?;
    let c = it.next().unwrap_or(Ok(0)).ok()?;
    Some((a, b, c))
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    match (parse_version(remote), parse_version(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

fn asset_name() -> &'static str {
    if cfg!(target_os = "macos") { MAC_ASSET } else { WINDOWS_ASSET }
}

pub fn parse_release(v: &Value) -> Option<Release> {
    let tag = v["tag_name"].as_str()?;
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let want = asset_name();
    let asset_url = v["assets"].as_array().and_then(|a| {
        a.iter()
            .find(|x| x["name"].as_str() == Some(want))
            .and_then(|x| x["browser_download_url"].as_str())
            .map(String::from)
    });
    Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: v["body"].as_str().unwrap_or("").to_string(),
        page: v["html_url"].as_str().unwrap_or("").to_string(),
        asset_url,
    })
}

/// Latest release if it's newer than this build.
pub fn check() -> Result<Option<Release>> {
    let mut resp = agent()
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("User-Agent", "BermudaPOS-updater")
        .header("Accept", "application/vnd.github+json")
        .call()
        .context("Can't reach GitHub")?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(None), // no releases yet
        s => bail!("GitHub answered {s}"),
    }
    let v: Value = resp.body_mut().read_json()?;
    Ok(parse_release(&v).filter(|r| is_newer(&r.version, VERSION)))
}

fn download(url: &str, dest: &Path) -> Result<()> {
    let mut resp = agent().get(url).header("User-Agent", "BermudaPOS-updater").call()?;
    if resp.status().as_u16() != 200 {
        bail!("Download failed ({})", resp.status());
    }
    let mut reader = resp.body_mut().with_config().limit(1 << 30).reader();
    let mut f = std::fs::File::create(dest)?;
    std::io::copy(&mut reader, &mut f)?;
    Ok(())
}

/// Download and start the update. On success the caller should quit the app.
pub fn install(r: &Release) -> Result<()> {
    let url = r.asset_url.clone().ok_or_else(|| anyhow!("This release has no download for this computer"))?;
    let dir = std::env::temp_dir().join(format!("bermudapos-update-{}", r.version));
    std::fs::create_dir_all(&dir)?;
    if cfg!(windows) {
        let setup = dir.join(WINDOWS_ASSET);
        download(&url, &setup)?;
        std::process::Command::new(&setup).arg("--update").spawn().context("Couldn't start the installer")?;
        Ok(())
    } else if cfg!(target_os = "macos") {
        let zip = dir.join(MAC_ASSET);
        download(&url, &zip)?;
        let unpack = dir.join("unpacked");
        let _ = std::fs::remove_dir_all(&unpack);
        let ok = std::process::Command::new("ditto").args(["-x", "-k"]).arg(&zip).arg(&unpack).status()?;
        if !ok.success() {
            bail!("Couldn't unpack the update");
        }
        let new_app = std::fs::read_dir(&unpack)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x == "app"))
            .ok_or_else(|| anyhow!("Update has no app inside"))?;
        let current = current_app_bundle().ok_or_else(|| anyhow!("Can't find the running app bundle"))?;
        // Paths go in as arguments ($1..$3), never into the script text, so odd
        // folder names can't change what the script does.
        const SCRIPT: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.3; done; rm -rf -- "$2" && mv -- "$3" "$2"; xattr -dr com.apple.quarantine "$2" 2>/dev/null; open "$2""#;
        std::process::Command::new("sh")
            .args(["-c", SCRIPT, "bermudapos-update"])
            .arg(std::process::id().to_string())
            .arg(&current)
            .arg(&new_app)
            .spawn()?;
        Ok(())
    } else {
        bail!("Automatic updates aren't available on this system. Download the new version from {}", r.page)
    }
}

fn current_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|x| x == "app")).map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
        assert_eq!(parse_version("v1.2.3-beta"), Some((1, 2, 3)));
    }

    #[test]
    fn picks_asset() {
        let v: Value = serde_json::json!({
            "tag_name": "v9.9.9", "body": "notes", "html_url": "https://github.com/p1e2r/BermudaPOS/releases/v9.9.9",
            "assets": [
                {"name": "BermudaPOS-Setup.exe", "browser_download_url": "https://x/setup.exe"},
                {"name": "BermudaPOS-macOS.zip", "browser_download_url": "https://x/mac.zip"}
            ]
        });
        let r = parse_release(&v).unwrap();
        assert_eq!(r.version, "9.9.9");
        assert!(r.asset_url.is_some());
        let draft = serde_json::json!({"tag_name": "v9", "draft": true});
        assert!(parse_release(&draft).is_none());
    }
}
