//! Sends raw ESC/POS bytes to a receipt printer.

use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};

use crate::model::{PrinterConfig, PrinterKind};

pub fn send(cfg: &PrinterConfig, bytes: &[u8]) -> Result<()> {
    match cfg.kind {
        PrinterKind::None => bail!("No printer is set up. Choose one in Settings → Printer."),
        PrinterKind::Network => send_tcp(&cfg.host, cfg.port, bytes),
        PrinterKind::Device => send_device(&cfg.device_path, bytes),
        PrinterKind::System => send_system(&cfg.system_name, bytes),
    }
}

fn send_tcp(host: &str, port: u16, bytes: &[u8]) -> Result<()> {
    let host = host.trim();
    if host.is_empty() {
        bail!("Enter the printer's IP address.");
    }
    let addr = (host, port)
        .to_socket_addrs()
        .with_context(|| format!("Can't resolve {host}"))?
        .next()
        .ok_or_else(|| anyhow!("Can't resolve {host}"))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(4))
        .with_context(|| format!("Can't reach printer at {host}:{port}"))?;
    s.set_write_timeout(Some(Duration::from_secs(8)))?;
    s.write_all(bytes)?;
    s.flush()?;
    Ok(())
}

fn send_device(path: &str, bytes: &[u8]) -> Result<()> {
    let path = path.trim();
    if path.is_empty() {
        bail!("Enter the printer's device path or port.");
    }
    // On Windows "COM3" must be opened as \\.\COM3 for ports above 9; harmless below.
    let full = if cfg!(windows) && path.to_ascii_uppercase().starts_with("COM") {
        format!(r"\\.\{path}")
    } else {
        path.to_string()
    };
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .open(&full)
        .with_context(|| format!("Can't open {path} (is it plugged in and do you have permission?)"))?;
    f.write_all(bytes)?;
    f.flush()?;
    Ok(())
}

#[cfg(unix)]
fn send_system(name: &str, bytes: &[u8]) -> Result<()> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("lp");
    if !name.trim().is_empty() {
        cmd.arg("-d").arg(name.trim());
    }
    let mut child = cmd
        .args(["-o", "raw", "-t", "Receipt"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("Couldn't run `lp` (CUPS). Is printing set up on this computer?")?;
    child.stdin.take().unwrap().write_all(bytes)?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("lp failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(windows)]
fn send_system(name: &str, bytes: &[u8]) -> Result<()> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Graphics::Printing::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    if name.trim().is_empty() {
        bail!("Choose a printer name.");
    }
    let wname = wide(name.trim());
    let mut doc_name = wide("Receipt");
    let mut datatype = wide("RAW");
    unsafe {
        let mut h: PRINTER_HANDLE = std::mem::zeroed();
        if OpenPrinterW(wname.as_ptr(), &mut h, null()) == 0 {
            bail!("Can't open printer \"{name}\"");
        }
        let doc = DOC_INFO_1W {
            pDocName: doc_name.as_mut_ptr(),
            pOutputFile: null_mut(),
            pDatatype: datatype.as_mut_ptr(),
        };
        let result = (|| {
            if StartDocPrinterW(h, 1, &doc as *const DOC_INFO_1W as *const _) == 0 {
                bail!("StartDocPrinter failed");
            }
            StartPagePrinter(h);
            let mut written = 0u32;
            let ok = WritePrinter(h, bytes.as_ptr() as *const _, bytes.len() as u32, &mut written);
            EndPagePrinter(h);
            EndDocPrinter(h);
            if ok == 0 || written as usize != bytes.len() {
                bail!("WritePrinter failed");
            }
            Ok(())
        })();
        ClosePrinter(h);
        result
    }
}

/// Installed printer names, for the picker.
pub fn list_system_printers() -> Vec<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Get-Printer | Select-Object -ExpandProperty Name"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output();
        return out
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
            .unwrap_or_default();
    }
    #[cfg(unix)]
    {
        let out = std::process::Command::new("lpstat").arg("-e").output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    #[test]
    fn network_printer_receives_bytes() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = Vec::new();
            s.read_to_end(&mut buf).unwrap();
            buf
        });
        let cfg = PrinterConfig { kind: PrinterKind::Network, host: "127.0.0.1".into(), port, ..Default::default() };
        send(&cfg, b"\x1b@hello").unwrap();
        assert_eq!(h.join().unwrap(), b"\x1b@hello");
    }

    #[test]
    fn device_printer_writes_file() {
        let p = std::env::temp_dir().join("kasir-device-test.bin");
        std::fs::write(&p, b"").unwrap();
        let cfg = PrinterConfig { kind: PrinterKind::Device, device_path: p.to_string_lossy().into(), ..Default::default() };
        send(&cfg, b"abc").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"abc");
    }

    #[test]
    fn none_is_an_error() {
        assert!(send(&PrinterConfig::default(), b"x").is_err());
    }
}
