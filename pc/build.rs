//! For Windows: icon, name and manifest go into the program. A .res file is simple enough to write here, and the linker takes
//! it as it is, so no resource compiler is needed.
use std::path::Path;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
<activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
</windowsSettings></application>
</assembly>"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vesper.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = vec![];
    add(&mut res, 0, 0, &[]); // every .res file begins with an empty one
    let ico = std::fs::read("vesper.ico").expect("vesper.ico is next to Cargo.toml");
    let mut group = ico[..6].to_vec();
    for n in 0..u16::from_le_bytes([ico[4], ico[5]]) {
        let entry = &ico[6 + n as usize * 16..][..16];
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
        add(&mut res, 3, n + 1, &ico[number(12)..][..number(8)]);
        group.extend(&entry[..12]);
        group.extend((n + 1).to_le_bytes());
    }
    add(&mut res, 14, 1, &group);
    add(&mut res, 16, 1, &version());
    add(&mut res, 24, 1, MANIFEST.as_bytes());
    let file = Path::new(&std::env::var("OUT_DIR").unwrap()).join("vesper.res");
    std::fs::write(&file, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

fn add(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    let english = if kind == 0 { 0 } else { 0x409 };
    for word in [0xffff, kind, 0xffff, id, 0, 0, 0, english, 0, 0, 0, 0] {
        res.extend(word.to_le_bytes());
    }
    res.extend(data);
    res.resize(res.len().next_multiple_of(4), 0);
}

/// VS_VERSIONINFO: what the Task Manager, the tray settings and the start-up list call the program.
fn version() -> Vec<u8> {
    let text = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = text.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let (high, low) = (n[0] << 16 | n[1], n[2] << 16);
    let fixed: Vec<u8> = [0xfeef_04bd, 0x1_0000, high, low, high, low, 0x3f, 0, 0x4_0004, 1, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let string = |key: &str, value: &str| node(key, 1, wide(value).len() / 2, &wide(value), &[]);
    let strings = [string("FileDescription", "Vesper"), string("ProductName", "Vesper"), string("FileVersion", &text), string("ProductVersion", &text)];
    let table = node("040904B0", 1, 0, &[], &strings);
    let language = node("Translation", 0, 4, &[0x09, 0x04, 0xb0, 0x04], &[]);
    node("VS_VERSION_INFO", 0, 52, &fixed, &[node("StringFileInfo", 1, 0, &[], &[table]), node("VarFileInfo", 1, 0, &[], &[language])])
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn node(key: &str, kind: u16, length: usize, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut n = vec![0, 0];
    n.extend((length as u16).to_le_bytes());
    n.extend(kind.to_le_bytes());
    n.extend(wide(key));
    for part in std::iter::once(value).chain(inside.iter().map(Vec::as_slice)).filter(|p| !p.is_empty()) {
        n.resize(n.len().next_multiple_of(4), 0);
        n.extend(part);
    }
    let all = (n.len() as u16).to_le_bytes();
    n[..2].copy_from_slice(&all);
    n
}
