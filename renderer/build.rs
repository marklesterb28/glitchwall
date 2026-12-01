// Gives glitchwall.exe an icon, a details tab (Properties > Details, Task Manager) and an application manifest.
//
// Why this is written by hand: the GNU toolchain ships no resource compiler (windres), and the usual crates
// (winres, embed-resource) need one. So this file builds the resource section itself, as a tiny COFF object
// that the linker merges into the exe. No tool and no crate is downloaded.

use std::{env, fs, path::PathBuf};

const LANG: u16 = 0x0409; // English (US); the version block's language/codepage pair is 0409 04B0
const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
const RT_MANIFEST: u32 = 24;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="glitchwall.glitchwall" version="VERSION.0" />
  <description>glitchwall: a local-only live wallpaper</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

fn u16le(v: &mut Vec<u8>, x: u16) { v.extend_from_slice(&x.to_le_bytes()); }
fn u32le(v: &mut Vec<u8>, x: u32) { v.extend_from_slice(&x.to_le_bytes()); }
fn pad4(v: &mut Vec<u8>) { while v.len() % 4 != 0 { v.push(0); } }
fn wide(s: &str) -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect() }

/// One node of a VS_VERSIONINFO tree: length, value length, type, key, value, children.
fn ver_node(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::new();
    u16le(&mut b, 0); // length, patched below
    u16le(&mut b, value_len);
    u16le(&mut b, text as u16);
    b.extend(wide(key));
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

fn version_block(major: u16, minor: u16, patch: u16, strings: &[(&str, String)]) -> Vec<u8> {
    let (ms, ls) = (((major as u32) << 16) | minor as u32, (patch as u32) << 16);
    let mut fixed = Vec::new();
    for x in [0xFEEF04BD, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] { u32le(&mut fixed, x); }
    let entries: Vec<Vec<u8>> = strings
        .iter()
        .map(|(k, v)| { let val = wide(v); ver_node(k, &val, (val.len() / 2) as u16, true, &[]) })
        .collect();
    let table = ver_node("040904B0", &[], 0, true, &entries);
    let sfi = ver_node("StringFileInfo", &[], 0, true, &[table]);
    let mut tr = Vec::new();
    u16le(&mut tr, LANG);
    u16le(&mut tr, 0x04B0);
    let var = ver_node("Translation", &tr, 4, false, &[]);
    let vfi = ver_node("VarFileInfo", &[], 0, true, &[var]);
    ver_node("VS_VERSION_INFO", &fixed, 52, false, &[sfi, vfi])
}

struct Res { kind: u32, id: u32, data: Vec<u8> }

/// The .rsrc section (type > id > language directory tree, then the data) plus the offsets
/// where a 32-bit "RVA of data" must be fixed up by the linker.
fn rsrc_section(mut res: Vec<Res>) -> (Vec<u8>, Vec<u32>) {
    res.sort_by_key(|r| (r.kind, r.id));
    let mut kinds: Vec<u32> = res.iter().map(|r| r.kind).collect();
    kinds.dedup();
    // sizes: root, one dir per type, one dir per resource (language level), data entries, then the data
    let dir = |n: usize| 16 + 8 * n;
    let root_sz = dir(kinds.len());
    let name_dirs: Vec<usize> = kinds.iter().map(|k| res.iter().filter(|r| r.kind == *k).count()).collect();
    let mut off = root_sz;
    let mut type_off = Vec::new();
    for n in &name_dirs { type_off.push(off); off += dir(*n); }
    let mut lang_off = Vec::new();
    for _ in &res { lang_off.push(off); off += dir(1); }
    let entry_off = off;
    off += 16 * res.len();
    let mut data_off = Vec::new();
    for r in &res { off = (off + 3) & !3; data_off.push(off); off += r.data.len(); }

    let mut b: Vec<u8> = Vec::new();
    let dir_head = |b: &mut Vec<u8>, n: u16| { for _ in 0..3 { u32le(b, 0); } u16le(b, 0); u16le(b, n); };
    dir_head(&mut b, kinds.len() as u16);
    for (i, k) in kinds.iter().enumerate() { u32le(&mut b, *k); u32le(&mut b, 0x8000_0000 | type_off[i] as u32); }
    let mut idx = 0;
    for (ti, k) in kinds.iter().enumerate() {
        dir_head(&mut b, name_dirs[ti] as u16);
        for r in res.iter().filter(|r| r.kind == *k) {
            u32le(&mut b, r.id);
            u32le(&mut b, 0x8000_0000 | lang_off[idx] as u32);
            idx += 1;
        }
    }
    for i in 0..res.len() {
        dir_head(&mut b, 1);
        u32le(&mut b, LANG as u32);
        u32le(&mut b, (entry_off + 16 * i) as u32);
    }
    let mut relocs = Vec::new();
    for (i, r) in res.iter().enumerate() {
        relocs.push(b.len() as u32);
        u32le(&mut b, data_off[i] as u32); // the linker adds the section's RVA
        u32le(&mut b, r.data.len() as u32);
        u32le(&mut b, 0);
        u32le(&mut b, 0);
    }
    for (i, r) in res.iter().enumerate() {
        while b.len() < data_off[i] { b.push(0); }
        b.extend_from_slice(&r.data);
    }
    pad4(&mut b);
    (b, relocs)
}

/// A minimal x64 COFF object holding just that .rsrc section.
fn coff_object(section: &[u8], relocs: &[u32]) -> Vec<u8> {
    let raw = 20 + 40;
    let reloc_at = raw + section.len();
    let sym_at = reloc_at + 10 * relocs.len();
    let mut o = Vec::new();
    u16le(&mut o, 0x8664);
    u16le(&mut o, 1);
    u32le(&mut o, 0);
    u32le(&mut o, sym_at as u32);
    u32le(&mut o, 1);
    u16le(&mut o, 0);
    u16le(&mut o, 0);
    o.extend_from_slice(b".rsrc\0\0\0");
    for x in [0, 0, section.len() as u32, raw as u32, reloc_at as u32, 0] { u32le(&mut o, x); }
    u16le(&mut o, relocs.len() as u16);
    u16le(&mut o, 0);
    u32le(&mut o, 0x4030_0040); // initialised data, 4-byte aligned, readable
    o.extend_from_slice(section);
    for r in relocs {
        // the 32-bit field at the entry's start: IMAGE_REL_AMD64_ADDR32NB against the section symbol
        u32le(&mut o, *r);
        u32le(&mut o, 0);
        u16le(&mut o, 3);
    }
    o.extend_from_slice(b".rsrc\0\0\0");
    for x in [0u32] { u32le(&mut o, x); }
    u16le(&mut o, 1); // section number
    u16le(&mut o, 0);
    o.push(3); // static
    o.push(0);
    u32le(&mut o, 4); // empty string table
    o
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../wallpaper/glitchwall.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }

    let ver = env::var("CARGO_PKG_VERSION").unwrap();
    let part = |n: &str| env::var(n).unwrap().parse::<u16>().unwrap();
    let (major, minor, patch) = (part("CARGO_PKG_VERSION_MAJOR"), part("CARGO_PKG_VERSION_MINOR"), part("CARGO_PKG_VERSION_PATCH"));

    let mut res = Vec::new();
    // icon: every size in the .ico becomes an RT_ICON, tied together by one RT_GROUP_ICON (id 1 = the exe's icon)
    let ico = fs::read("../wallpaper/glitchwall.ico").expect("wallpaper/glitchwall.ico");
    let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut group = Vec::new();
    u16le(&mut group, 0);
    u16le(&mut group, 1);
    u16le(&mut group, n as u16);
    for i in 0..n {
        let e = &ico[6 + 16 * i..22 + 16 * i];
        let size = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
        let at = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
        res.push(Res { kind: RT_ICON, id: i as u32 + 1, data: ico[at..at + size].to_vec() });
        group.extend_from_slice(&e[..12]);
        u16le(&mut group, i as u16 + 1);
    }
    res.push(Res { kind: RT_GROUP_ICON, id: 1, data: group });

    let strings = [
        ("Comments", "Local-only. Nothing leaves your computer. https://github.com/marklesterb28/glitchwall".to_string()),
        ("FileDescription", "glitchwall: live wallpaper that shows what your coding agent is doing".to_string()),
        ("FileVersion", ver.clone()),
        ("InternalName", "glitchwall".to_string()),
        ("LegalCopyright", "MIT licence. https://github.com/marklesterb28/glitchwall".to_string()),
        ("OriginalFilename", "glitchwall.exe".to_string()),
        ("ProductName", "glitchwall".to_string()),
        ("ProductVersion", ver.clone()),
    ];
    res.push(Res { kind: RT_VERSION, id: 1, data: version_block(major, minor, patch, &strings) });
    res.push(Res { kind: RT_MANIFEST, id: 1, data: MANIFEST.replace("VERSION", &format!("{major}.{minor}.{patch}")).into_bytes() });

    let (section, relocs) = rsrc_section(res);
    let obj = PathBuf::from(env::var("OUT_DIR").unwrap()).join("glitchwall_rsrc.o");
    fs::write(&obj, coff_object(&section, &relocs)).unwrap();
    println!("cargo:rustc-link-arg-bins={}", obj.display());
}
