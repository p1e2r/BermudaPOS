//! "Open when the computer starts" (used with kiosk mode).
//!
//! Windows: a value under HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
//! macOS: a LaunchAgent plist. Linux: an XDG autostart .desktop file.
//! All per user, no admin rights needed.

use std::path::PathBuf;

use anyhow::Result;

const NAME: &str = "BermudaPOS";

fn exe() -> Result<PathBuf> {
    Ok(std::env::current_exe()?)
}

#[cfg(target_os = "macos")]
fn plist_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Library/LaunchAgents/com.p1e2r.bermudapos.plist"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("autostart/bermudapos.desktop"))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The text written for this platform (exposed for tests).
pub fn entry_text(exe: &str) -> String {
    if cfg!(target_os = "macos") {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>com.p1e2r.bermudapos</string>\n<key>ProgramArguments</key><array><string>{}</string></array>\n<key>RunAtLoad</key><true/>\n</dict></plist>\n",
            xml_escape(exe)
        )
    } else if cfg!(windows) {
        format!("\"{exe}\"")
    } else {
        format!("[Desktop Entry]\nType=Application\nName={NAME}\nExec=\"{exe}\"\nX-GNOME-Autostart-enabled=true\n")
    }
}

/// Turn starting with the computer on or off.
pub fn set(enabled: bool) -> Result<()> {
    let exe = exe()?;
    let exe = exe.to_string_lossy().to_string();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut c = std::process::Command::new("reg");
        if enabled {
            c.args(["add", key, "/v", NAME, "/t", "REG_SZ", "/d", &entry_text(&exe), "/f"]);
        } else {
            c.args(["delete", key, "/v", NAME, "/f"]);
        }
        let out = c.creation_flags(0x0800_0000).output()?;
        if enabled && !out.status.success() {
            anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        let Some(p) = plist_path() else { anyhow::bail!("no home folder") };
        if enabled {
            std::fs::create_dir_all(p.parent().unwrap())?;
            std::fs::write(&p, entry_text(&exe))?;
        } else {
            let _ = std::fs::remove_file(&p);
        }
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Some(p) = desktop_path() else { anyhow::bail!("no config folder") };
        if enabled {
            std::fs::create_dir_all(p.parent().unwrap())?;
            std::fs::write(&p, entry_text(&exe))?;
        } else {
            let _ = std::fs::remove_file(&p);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn entry() {
        let t = super::entry_text("/Apps/Bermuda & Co/BermudaPOS");
        assert!(t.contains("BermudaPOS"));
        if cfg!(target_os = "macos") {
            assert!(t.contains("&amp;") && t.contains("RunAtLoad"));
        }
    }
}
