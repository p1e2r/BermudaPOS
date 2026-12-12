//! Windows resources (app icon + version info) written as a `.res` file in
//! pure Rust, so building for Windows doesn't need Microsoft's `rc.exe`.
//!
//! MSVC's linker accepts `.res` files directly; [`embed`] passes it on from a
//! build script. (GNU/MinGW linkers don't, so there the icon is skipped.)

use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const LANG_EN_US: u16 = 0x0409;

fn pad4(b: &mut Vec<u8>) {
    while b.len() % 4 != 0 {
        b.push(0);
    }
}

fn u16le(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn u32le(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn utf16z(s: &str) -> Vec<u8> {
    let mut b = Vec::new();
    for u in s.encode_utf16().chain(std::iter::once(0)) {
        u16le(&mut b, u);
    }
    b
}

/// One resource entry with numeric type and name.
fn entry(out: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    u32le(out, data.len() as u32); // DataSize
    u32le(out, 32); // HeaderSize
    u16le(out, 0xFFFF);
    u16le(out, kind);
    u16le(out, 0xFFFF);
    u16le(out, name);
    u32le(out, 0); // DataVersion
    u16le(out, flags);
    u16le(out, LANG_EN_US);
    u32le(out, 0); // Version
    u32le(out, 0); // Characteristics
    out.extend_from_slice(data);
    pad4(out);
}

/// Version-info tree node (VS_VERSIONINFO / StringFileInfo / String …).
fn node(key: &str, kind: u16, value: &[u8], value_len: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    u16le(&mut b, value_len);
    u16le(&mut b, kind);
    b.extend_from_slice(&utf16z(key));
    pad4(&mut b);
    b.extend_from_slice(value);
    for c in children {
        pad4(&mut b);
        b.extend_from_slice(c);
    }
    let len = b.len() as u16;
    b[0..2].copy_from_slice(&len.to_le_bytes());
    b
}

fn version_info(version: [u16; 4], strings: &[(&str, &str)]) -> Vec<u8> {
    let ms = ((version[0] as u32) << 16) | version[1] as u32;
    let ls = ((version[2] as u32) << 16) | version[3] as u32;
    let mut fixed = Vec::new();
    for v in [0xFEEF04BD, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        u32le(&mut fixed, v);
    }
    let string_nodes: Vec<Vec<u8>> = strings
        .iter()
        .map(|(k, v)| node(k, 1, &utf16z(v), (v.encode_utf16().count() + 1) as u16, &[]))
        .collect();
    let table = node("040904b0", 1, &[], 0, &string_nodes);
    let sfi = node("StringFileInfo", 1, &[], 0, &[table]);
    let mut translation = Vec::new();
    u16le(&mut translation, LANG_EN_US);
    u16le(&mut translation, 1200);
    let var = node("Translation", 0, &translation, 4, &[]);
    let vfi = node("VarFileInfo", 1, &[], 0, &[var]);
    node("VS_VERSION_INFO", 0, &fixed, fixed.len() as u16, &[sfi, vfi])
}

/// Build a `.res` with the icons from an `.ico` file and version info.
pub fn build_res(ico: &[u8], version: [u16; 4], strings: &[(&str, &str)]) -> Result<Vec<u8>, String> {
    if ico.len() < 6 || ico[2..4] != [1, 0] {
        return Err("not an .ico file".into());
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut out = Vec::new();
    // A .res file starts with an empty entry.
    u32le(&mut out, 0);
    u32le(&mut out, 32);
    u16le(&mut out, 0xFFFF);
    u16le(&mut out, 0);
    u16le(&mut out, 0xFFFF);
    u16le(&mut out, 0);
    out.extend_from_slice(&[0; 16]);

    let mut group = Vec::new();
    u16le(&mut group, 0);
    u16le(&mut group, 1);
    u16le(&mut group, count as u16);
    for i in 0..count {
        let e = ico.get(6 + i * 16..6 + i * 16 + 16).ok_or("truncated .ico")?;
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let offset = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        let image = ico.get(offset..offset + size).ok_or("truncated .ico image")?;
        let id = (i + 1) as u16;
        entry(&mut out, RT_ICON, id, 0x1010, image);
        group.extend_from_slice(&e[0..12]); // width, height, colours, reserved, planes, bit count, size
        u16le(&mut group, id);
    }
    entry(&mut out, RT_GROUP_ICON, 1, 0x1030, &group);
    entry(&mut out, RT_VERSION, 1, 0x0030, &version_info(version, strings));
    Ok(out)
}

/// From a build script: write the `.res` and hand it to the MSVC linker.
pub fn embed(ico: &Path, strings: &[(&str, &str)]) {
    println!("cargo:rerun-if-changed={}", ico.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        println!("cargo:warning=icon not embedded: only the MSVC linker takes .res files");
        return;
    }
    let part = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u16>().ok()).unwrap_or(0);
    let version = [part("CARGO_PKG_VERSION_MAJOR"), part("CARGO_PKG_VERSION_MINOR"), part("CARGO_PKG_VERSION_PATCH"), 0];
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut all: Vec<(&str, &str)> = strings.to_vec();
    all.push(("FileVersion", &ver));
    all.push(("ProductVersion", &ver));
    let ico = std::fs::read(ico).expect("icon file");
    let res = build_res(&ico, version, &all).expect("valid icon");
    let path = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.res");
    std::fs::write(&path, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn res_layout() {
        let ico = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/icon/icon.ico")).unwrap();
        let res = build_res(&ico, [1, 2, 3, 0], &[("ProductName", "BermudaPOS")]).unwrap();
        // Walk the entries.
        let mut p = 0;
        let mut kinds = vec![];
        while p < res.len() {
            let size = u32::from_le_bytes(res[p..p + 4].try_into().unwrap()) as usize;
            let header = u32::from_le_bytes(res[p + 4..p + 8].try_into().unwrap()) as usize;
            kinds.push(u16::from_le_bytes(res[p + 10..p + 12].try_into().unwrap()));
            p += header + size;
            p = (p + 3) & !3;
        }
        assert_eq!(p, res.len());
        let icons = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        assert_eq!(kinds.iter().filter(|k| **k == RT_ICON).count(), icons);
        assert!(kinds.contains(&RT_GROUP_ICON) && kinds.contains(&RT_VERSION));
        std::fs::write(std::env::temp_dir().join("bpos-test.res"), &res).unwrap();
    }
}
