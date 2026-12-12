//! What the installer actually does. Real work on Windows; a dry run elsewhere
//! (so the UI can be previewed on macOS/Linux).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::{APP_NAME, VERSION, payload};

pub const EXE_NAME: &str = "BermudaPOS.exe";
pub const UNINSTALLER: &str = "Uninstall.exe";
const REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\BermudaPOS";

pub enum Progress {
    Step(f32, String),
    Finished(Result<(), String>),
}

pub struct Options {
    /// "id" or "en": written for the app's first start.
    pub language: String,
    /// Silent update: keep existing shortcuts and settings.
    pub update: bool,
    pub dir: PathBuf,
    pub desktop: bool,
    pub start_menu: bool,
    pub remove_data: bool,
}

pub fn default_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("Programs").join(APP_NAME)
}

/// The app's own data folder (must match the app's store::data_dir).
pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("BermudaPOS")
}

fn step(tx: &Sender<Progress>, p: f32, s: &str) {
    let _ = tx.send(Progress::Step(p, s.to_string()));
    // Keep each step visible for a moment; installs are otherwise instant.
    std::thread::sleep(Duration::from_millis(220));
}

pub fn install(o: &Options, tx: &Sender<Progress>) -> Result<()> {
    if o.dir.as_os_str().is_empty() {
        anyhow::bail!("Choose where to install.");
    }
    step(tx, 0.05, "Closing the app if it's open…");
    close_running_app();
    step(tx, 0.15, "Preparing folder…");
    if cfg!(windows) {
        std::fs::create_dir_all(&o.dir).with_context(|| format!("Can't create {}", o.dir.display()))?;
        step(tx, 0.3, "Copying files…");
        let exe = o.dir.join(EXE_NAME);
        // Write to a temp name then swap, so a failed copy never leaves half an app.
        let tmp = o.dir.join("BermudaPOS.exe.new");
        let p = payload();
        let total = p.size.max(1);
        {
            use std::io::{Read, Write};
            let mut f = std::fs::File::create(&tmp).with_context(|| format!("Can't write to {}", o.dir.display()))?;
            // A preview build has no app inside.
            let packed: &[u8] = &p.packed;
            let mut xz: Box<dyn Read> = if packed.is_empty() { Box::new(std::io::empty()) } else { Box::new(lzma_rust2::XzReader::new(packed, false)) };
            let mut buf = vec![0u8; 1 << 20];
            let mut written = 0u64;
            loop {
                let n = xz.read(&mut buf).context("The installer is damaged (couldn't unpack the app)")?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n])?;
                written += n as u64;
                let done = (written as f32 / total as f32).min(1.0);
                let _ = tx.send(Progress::Step(0.3 + 0.45 * done, "Copying files…".into()));
            }
            f.flush()?;
            if written != p.size {
                let _ = std::fs::remove_file(&tmp);
                anyhow::bail!("The installer is damaged (the app is incomplete)");
            }
        }
        let _ = std::fs::remove_file(&exe);
        std::fs::rename(&tmp, &exe).context("Couldn't replace the old version (is it still running?)")?;
        // The uninstaller is this setup program, without the attached app.
        let me = std::env::current_exe()?;
        let un = o.dir.join(UNINSTALLER);
        if me != un {
            let stub_len = if p.stub_len > 0 { p.stub_len } else { std::fs::metadata(&me)?.len() };
            let mut src = std::fs::File::open(&me)?;
            let mut dst = std::fs::File::create(&un)?;
            let _ = std::io::copy(&mut std::io::Read::take(&mut src, stub_len), &mut dst);
        }
        // Tell the app which language to start in (it only uses this on first run).
        let data = data_dir();
        let _ = std::fs::create_dir_all(&data);
        let _ = std::fs::write(data.join("language.txt"), &o.language);
        step(tx, 0.8, "Creating shortcuts…");
        if o.start_menu && !o.update {
            if let Some(p) = start_menu_dir() {
                shortcut(&p.join(format!("{APP_NAME}.lnk")), &exe)?;
            }
        }
        if o.desktop && !o.update {
            if let Some(p) = dirs::desktop_dir() {
                shortcut(&p.join(format!("{APP_NAME}.lnk")), &exe)?;
            }
        }
        step(tx, 0.92, "Registering with Windows…");
        register(&o.dir, &exe, &un)?;
    } else {
        // Preview mode.
        for (p, s) in [(0.3, "Copying files…"), (0.6, "Copying files…"), (0.8, "Creating shortcuts…"), (0.92, "Registering…")] {
            step(tx, p, s);
        }
    }
    step(tx, 1.0, "Done");
    Ok(())
}

pub fn uninstall(o: &Options, tx: &Sender<Progress>) -> Result<()> {
    step(tx, 0.1, "Closing the app if it's open…");
    close_running_app();
    if cfg!(windows) {
        step(tx, 0.35, "Removing shortcuts…");
        for d in [start_menu_dir(), dirs::desktop_dir()].into_iter().flatten() {
            let _ = std::fs::remove_file(d.join(format!("{APP_NAME}.lnk")));
        }
        step(tx, 0.6, "Removing the app…");
        let _ = std::fs::remove_file(o.dir.join(EXE_NAME));
        step(tx, 0.75, "Removing from Apps & features…");
        let _ = run_hidden("reg", &["delete", REG_KEY, "/f"]);
        if o.remove_data {
            step(tx, 0.9, "Deleting your data…");
            let _ = std::fs::remove_dir_all(data_dir());
        }
    } else {
        for (p, s) in [(0.35, "Removing shortcuts…"), (0.6, "Removing the app…"), (0.9, "Cleaning up…")] {
            step(tx, p, s);
        }
    }
    step(tx, 1.0, "Done");
    Ok(())
}

/// Install folder recorded by a previous install, if any.
pub fn installed_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let out = run_hidden("reg", &["query", REG_KEY, "/v", "InstallLocation"]).ok()?;
    out.lines()
        .find(|l| l.contains("InstallLocation"))
        .and_then(|l| l.split("REG_SZ").nth(1))
        .map(|v| PathBuf::from(v.trim()))
        .filter(|p| !p.as_os_str().is_empty())
}

pub fn launch(dir: &Path) {
    let exe = dir.join(EXE_NAME);
    if exe.exists() {
        let _ = std::process::Command::new(exe).current_dir(dir).spawn();
    }
}

/// The uninstaller can't delete itself while running: ask cmd to do it a moment later.
pub fn schedule_self_delete(dir: &Path) {
    if cfg!(windows) {
        let cmd = format!("ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{}\"", dir.display());
        let _ = spawn_hidden("cmd", &["/C", &cmd]);
    }
}

fn close_running_app() {
    if cfg!(windows) {
        let _ = run_hidden("taskkill", &["/IM", EXE_NAME, "/F"]);
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn start_menu_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs"))
}

fn shortcut(lnk: &Path, target: &Path) -> Result<()> {
    if let Some(parent) = lnk.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let q = |p: &Path| p.display().to_string().replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Description='{}';$s.Save()",
        q(lnk),
        q(target),
        q(target.parent().unwrap_or(target)),
        q(target),
        APP_NAME
    );
    run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .context("Couldn't create a shortcut")?;
    Ok(())
}

fn register(dir: &Path, exe: &Path, un: &Path) -> Result<()> {
    let size_kb = (payload().size / 1024).to_string();
    let uninstall_cmd = format!("\"{}\" --uninstall", un.display());
    let icon = format!("{},0", exe.display());
    let dir_s = dir.display().to_string();
    let entries: [(&str, &str, &str); 8] = [
        ("DisplayName", "REG_SZ", APP_NAME),
        ("DisplayVersion", "REG_SZ", VERSION),
        ("Publisher", "REG_SZ", APP_NAME),
        ("DisplayIcon", "REG_SZ", &icon),
        ("InstallLocation", "REG_SZ", &dir_s),
        ("UninstallString", "REG_SZ", &uninstall_cmd),
        ("EstimatedSize", "REG_DWORD", &size_kb),
        ("NoModify", "REG_DWORD", "1"),
    ];
    for (name, ty, val) in entries {
        run_hidden("reg", &["add", REG_KEY, "/v", name, "/t", ty, "/d", val, "/f"])
            .with_context(|| format!("Couldn't write {name} to the registry"))?;
    }
    let _ = run_hidden("reg", &["add", REG_KEY, "/v", "NoRepair", "/t", "REG_DWORD", "/d", "1", "/f"]);
    Ok(())
}

fn command(program: &str, args: &[&str]) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn run_hidden(program: &str, args: &[&str]) -> Result<String> {
    let out = command(program, args).output()?;
    if !out.status.success() {
        anyhow::bail!("{program} failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn spawn_hidden(program: &str, args: &[&str]) -> Result<()> {
    command(program, args).spawn()?;
    Ok(())
}
