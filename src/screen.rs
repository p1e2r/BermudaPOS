//! Remote screen for the web dashboard: see and control the POS computer.
//!
//! Frames are screenshots of the main monitor (xcap), scaled down and sent as
//! JPEG; the browser asks for the next one when it has shown the last
//! (unchanged frames come back empty). Mouse and keyboard events from the
//! browser are replayed with enigo. Both crates use the OS APIs directly
//! (pure-Rust bindings). Windows and macOS only.
//!
//! Off unless the owner switches it on in the POS itself; while someone is
//! watching, the POS shows a notice.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::Deserialize;

/// Unix millis of the last frame or input from the web.
static LAST_USE: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Someone used the remote screen in the last few seconds.
pub fn in_use() -> bool {
    now_ms().saturating_sub(LAST_USE.load(Ordering::Relaxed)) < 4000
}

pub fn supported() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

pub struct Frame {
    pub jpeg: Vec<u8>,
    /// Size of the screen in input coordinates.
    pub width: u32,
    pub height: u32,
    pub hash: u64,
}

/// Fast hash of all pixels: "did anything change".
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn frame_hash(px: &[u8], w: u32, h: u32) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325 ^ ((w as u64) << 32 | h as u64);
    let mut chunks = px.chunks_exact(8);
    for c in &mut chunks {
        hash = (hash ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0x100000001b3).rotate_left(23);
    }
    for b in chunks.remainder() {
        hash = (hash ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    hash
}

/// Scale (keeping aspect) to at most `max_w` wide and encode as JPEG.
pub fn encode(img: &image::RgbaImage, max_w: u32, quality: u8) -> Result<Vec<u8>> {
    let (w, h) = img.dimensions();
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let rgb = if w > max_w && max_w >= 160 {
        let nh = ((h as u64 * max_w as u64) / w as u64).max(1) as u32;
        image::imageops::resize(&rgb, max_w, nh, image::imageops::FilterType::Triangle)
    } else {
        rgb
    };
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(20, 95));
    rgb.write_with_encoder(enc)?;
    Ok(out)
}

#[cfg(any(windows, target_os = "macos"))]
fn primary() -> Result<xcap::Monitor> {
    let all = xcap::Monitor::all().map_err(|e| anyhow::anyhow!("{e}"))?;
    let idx = all.iter().position(|m| m.is_primary().unwrap_or(false)).unwrap_or(0);
    all.into_iter().nth(idx).ok_or_else(|| anyhow::anyhow!("no screen found"))
}

/// Capture the main screen. `None` when it hasn't changed since `last`.
pub fn capture(max_w: u32, quality: u8, last: u64) -> Result<Option<Frame>> {
    LAST_USE.store(now_ms(), Ordering::Relaxed);
    #[cfg(any(windows, target_os = "macos"))]
    {
        let m = primary()?;
        let img = m.capture_image().map_err(|e| {
            if cfg!(target_os = "macos") {
                anyhow::anyhow!("Can't capture the screen ({e}). Allow the app in System Settings → Privacy & Security → Screen Recording.")
            } else {
                anyhow::anyhow!("Can't capture the screen ({e})")
            }
        })?;
        let hash = frame_hash(img.as_raw(), img.width(), img.height());
        if hash == last {
            return Ok(None);
        }
        let jpeg = encode(&img, max_w, quality)?;
        let width = m.width().unwrap_or(img.width());
        let height = m.height().unwrap_or(img.height());
        Ok(Some(Frame { jpeg, width, height, hash }))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (max_w, quality, last);
        anyhow::bail!("Remote screen works on Windows and macOS")
    }
}

/// One input event from the browser. Positions are fractions (0–1) of the screen.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Input {
    Move { x: f64, y: f64 },
    Down { b: u8 },
    Up { b: u8 },
    Scroll { dx: i32, dy: i32 },
    /// A key by its browser name (`KeyboardEvent.key`), pressed or released.
    Key { k: String, down: bool },
    /// Text to type as-is (phones, paste).
    Text { s: String },
}

#[cfg(any(windows, target_os = "macos"))]
fn key_of(name: &str) -> Option<enigo::Key> {
    use enigo::Key;
    Some(match name {
        "Enter" => Key::Return,
        "Backspace" => Key::Backspace,
        "Tab" => Key::Tab,
        "Escape" => Key::Escape,
        "Delete" => Key::Delete,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "ArrowUp" => Key::UpArrow,
        "ArrowDown" => Key::DownArrow,
        "ArrowLeft" => Key::LeftArrow,
        "ArrowRight" => Key::RightArrow,
        "Shift" => Key::Shift,
        "Control" => Key::Control,
        "Alt" => Key::Alt,
        "Meta" => Key::Meta,
        "CapsLock" => Key::CapsLock,
        " " => Key::Space,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        k => {
            let mut chars = k.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            Key::Unicode(c)
        }
    })
}

/// Replay browser input on this computer.
pub fn send_input(events: &[Input]) -> Result<()> {
    LAST_USE.store(now_ms(), Ordering::Relaxed);
    #[cfg(any(windows, target_os = "macos"))]
    {
        use enigo::{Axis, Button, Coordinate, Direction, Keyboard, Mouse};
        let m = primary()?;
        let (sx, sy) = (m.x().unwrap_or(0) as f64, m.y().unwrap_or(0) as f64);
        let (sw, sh) = (m.width().unwrap_or(1) as f64, m.height().unwrap_or(1) as f64);
        let mut e = enigo::Enigo::new(&enigo::Settings::default()).map_err(|e| {
            if cfg!(target_os = "macos") {
                anyhow::anyhow!("Can't control this Mac ({e}). Allow the app in System Settings → Privacy & Security → Accessibility.")
            } else {
                anyhow::anyhow!("Can't control this computer ({e})")
            }
        })?;
        let button = |b: u8| match b {
            1 => Button::Middle,
            2 => Button::Right,
            _ => Button::Left,
        };
        for ev in events {
            let r = match ev {
                Input::Move { x, y } => {
                    let px = (sx + x.clamp(0.0, 1.0) * (sw - 1.0)).round() as i32;
                    let py = (sy + y.clamp(0.0, 1.0) * (sh - 1.0)).round() as i32;
                    e.move_mouse(px, py, Coordinate::Abs)
                }
                Input::Down { b } => e.button(button(*b), Direction::Press),
                Input::Up { b } => e.button(button(*b), Direction::Release),
                Input::Scroll { dx, dy } => {
                    let a = if *dy != 0 { e.scroll((*dy).clamp(-20, 20), Axis::Vertical) } else { Ok(()) };
                    a.and_then(|_| if *dx != 0 { e.scroll((*dx).clamp(-20, 20), Axis::Horizontal) } else { Ok(()) })
                }
                Input::Key { k, down } => match key_of(k) {
                    Some(key) => e.key(key, if *down { Direction::Press } else { Direction::Release }),
                    None => Ok(()),
                },
                Input::Text { s } => e.text(&s.chars().take(2000).collect::<String>()),
            };
            r.map_err(|err| anyhow::anyhow!("Input failed: {err}"))?;
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = events;
        anyhow::bail!("Remote screen works on Windows and macOS")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_and_encoding() {
        let evs: Vec<Input> = serde_json::from_str(
            r#"[{"t":"move","x":0.5,"y":0.25},{"t":"down","b":0},{"t":"up","b":0},{"t":"scroll","dx":0,"dy":-3},
                {"t":"key","k":"Enter","down":true},{"t":"text","s":"halo"}]"#,
        )
        .unwrap();
        assert_eq!(evs.len(), 6);
        assert_eq!(evs[0], Input::Move { x: 0.5, y: 0.25 });

        let img = image::RgbaImage::from_fn(1920, 1080, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]));
        let jpeg = encode(&img, 1280, 60).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (1280, 720));
        let h1 = frame_hash(img.as_raw(), 1920, 1080);
        let mut img2 = img.clone();
        img2.put_pixel(0, 0, image::Rgba([1, 2, 3, 255]));
        assert_ne!(h1, frame_hash(img2.as_raw(), 1920, 1080));
        assert!(!in_use() || in_use());
    }
}
