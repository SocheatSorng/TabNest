//! Puts the Windows manifest, the icon and the version details into the program. The manifest asks for no
//! administrator rights and for sharp drawing on scaled displays.

use std::io;
use std::path::Path;
use tabnest_core::icon;

const ICON: u16 = 3;
const ICON_LIST: u16 = 14;
const VERSION: u16 = 16;

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=tabnest.manifest");
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return Ok(());
    }
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo::rustc-link-arg-bins=/MANIFESTINPUT:{folder}/tabnest.manifest");

    // Windows' own DLLs only from its own folder, never from beside the program.
    println!("cargo::rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    let out = std::env::var_os("OUT_DIR").ok_or(io::ErrorKind::NotFound)?;
    let file = Path::new(&out).join("tabnest.res");
    std::fs::write(&file, resources())?;
    println!("cargo::rustc-link-arg-bins={}", file.display());
    Ok(())
}

/// The icon and the version details in the form that Microsoft's linker takes.
fn resources() -> Vec<u8> {
    // Such a file starts with an empty entry.
    let mut file = resource(0, 0, &[]);
    let images = icon::images();
    let mut list = icon::list_start(&images).to_vec();
    for (number, image) in (1u16..).zip(&images) {
        file.extend(resource(ICON, number, &image.bytes));
        list.extend(image.entry());
        list.extend(number.to_le_bytes());
    }
    file.extend(resource(ICON_LIST, 1, &list));
    file.extend(resource(VERSION, 1, &version()));
    file
}

fn resource(kind: u16, number: u16, data: &[u8]) -> Vec<u8> {
    let mut bytes = size(data.len(), 4);
    bytes.extend(size(32, 4));
    // Numbers, not names.
    for part in [0xFFFF, kind, 0xFFFF, number] {
        bytes.extend(part.to_le_bytes());
    }
    bytes.extend([0; 6]);
    let language: u16 = if kind == 0 { 0 } else { 0x0409 };
    bytes.extend(language.to_le_bytes());
    bytes.extend([0; 8]);
    bytes.extend(data);
    fill_up(&mut bytes);
    bytes
}

/// What **Details** in the file's properties, Task Manager and **Apps & features** show.
fn version() -> Vec<u8> {
    let text = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let part = |name: &str| {
        let value = std::env::var(format!("CARGO_PKG_VERSION_{name}"));
        value.ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0)
    };
    let high = part("MAJOR") << 16 | part("MINOR");
    let low = part("PATCH") << 16;
    let fixed = [
        0xFEEF_04BD,
        0x0001_0000,
        high,
        low,
        high,
        low,
        0x3F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ];
    let fixed: Vec<u8> = fixed.into_iter().flat_map(u32::to_le_bytes).collect();
    let texts = [
        ("CompanyName", "SocheatSorng"),
        ("FileDescription", "TabNest"),
        ("FileVersion", &text),
        ("InternalName", "tabnest"),
        ("LegalCopyright", "MIT License"),
        ("OriginalFilename", "tabnest.exe"),
        ("ProductName", "TabNest"),
        ("ProductVersion", &text),
    ];
    let texts: Vec<u8> = texts
        .into_iter()
        .flat_map(|(key, value)| {
            let value = wide(value);
            block(key, value.len() / 2, true, &value, &[])
        })
        .collect();
    // American English, in Unicode.
    let texts = block("040904B0", 0, true, &[], &texts);
    let language = block("Translation", 4, false, &[0x09, 0x04, 0xB0, 0x04], &[]);
    let mut inner = block("StringFileInfo", 0, true, &[], &texts);
    inner.extend(block("VarFileInfo", 0, true, &[], &language));
    block("VS_VERSION_INFO", fixed.len(), false, &fixed, &inner)
}

/// One nested piece of the version details. `length` is counted in letters for text, else in bytes.
fn block(key: &str, length: usize, is_text: bool, value: &[u8], inner: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 2];
    bytes.extend(size(length, 2));
    bytes.extend([u8::from(is_text), 0]);
    bytes.extend(wide(key));
    fill_up(&mut bytes);
    bytes.extend(value);
    fill_up(&mut bytes);
    bytes.extend(inner);
    let total = size(bytes.len(), 2);
    for (to, from) in bytes.iter_mut().zip(total) {
        *to = from;
    }
    bytes
}

/// A size in the first `bytes` of its little-endian form.
fn size(number: usize, bytes: usize) -> Vec<u8> {
    number.to_le_bytes().into_iter().take(bytes).collect()
}

fn wide(text: &str) -> Vec<u8> {
    let letters = text.encode_utf16().chain([0]);
    letters.flat_map(u16::to_le_bytes).collect()
}

/// Every piece starts at a multiple of four.
fn fill_up(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}
