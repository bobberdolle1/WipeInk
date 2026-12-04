use std::{env, fs, io, path::PathBuf};

const ICO: &[u8] = include_bytes!("../../assets/wipeink.ico");
const EN_US: u16 = 0x0409;
const UTF16_LE: u16 = 1200;
const DESCRIPTION: &str = "WipeInk Tattoo Studio";

struct Resource<'a> {
    kind: u16,
    id: u16,
    language: u16,
    bytes: &'a [u8],
}

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=../../assets/wipeink.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let mut group_icon = Vec::new();
    let mut resources: Vec<Resource<'_>> = icon_resources(&mut group_icon);
    resources.push(Resource {
        kind: 14, // RT_GROUP_ICON
        id: 1,
        language: EN_US,
        bytes: &group_icon,
    });

    let major = version_part(env!("CARGO_PKG_VERSION_MAJOR"));
    let minor = version_part(env!("CARGO_PKG_VERSION_MINOR"));
    let patch = version_part(env!("CARGO_PKG_VERSION_PATCH"));
    let version = format!("{major}.{minor}.{patch}.0");
    let version_info = version_info(major, minor, patch, &version);
    let manifest = manifest(&version);
    resources.push(Resource {
        kind: 16, // RT_VERSION
        id: 1,
        language: EN_US,
        bytes: &version_info,
    });
    resources.push(Resource {
        kind: 24, // RT_MANIFEST
        id: 1,
        language: 0,
        bytes: manifest.as_bytes(),
    });

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let target_env = env::var("CARGO_CFG_TARGET_ENV").expect("Windows linker environment");
    let path = match target_env.as_str() {
        "msvc" => {
            let path = out.join("wipeink.res");
            fs::write(&path, resource_file(&resources))?;
            // Resource ID 1 is our manifest. Do not have link.exe or lld-link generate another.
            println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
            path
        }
        "gnu" => {
            let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("Windows target architecture");
            let path = out.join("wipeink-resource.o");
            fs::write(&path, resource_object(&resources, &arch))?;
            path
        }
        _ => panic!("unsupported Windows linker environment: {target_env}"),
    };
    println!("cargo:rustc-link-arg-bins={}", path.display());
    Ok(())
}

fn icon_resources(group: &mut Vec<u8>) -> Vec<Resource<'static>> {
    assert!(
        ICO.starts_with(&[0, 0, 1, 0]),
        "expected a Windows ICO asset"
    );
    let count = u16::from_le_bytes([ICO[4], ICO[5]]);
    let mut resources = Vec::with_capacity(usize::from(count) + 3);
    group.extend_from_slice(&ICO[..6]);
    for id in 1..=count {
        let entry_start = 6 + (usize::from(id) - 1) * 16;
        let entry = &ICO[entry_start..entry_start + 16];
        let length =
            u32::from_le_bytes(entry[8..12].try_into().expect("ICO length field")) as usize;
        let offset =
            u32::from_le_bytes(entry[12..16].try_into().expect("ICO offset field")) as usize;
        // A group-icon directory replaces the ICO file offset with an RT_ICON resource ID.
        group.extend_from_slice(&entry[..12]);
        word(group, id);
        resources.push(Resource {
            kind: 3, // RT_ICON
            id,
            language: EN_US,
            bytes: &ICO[offset..offset + length],
        });
    }
    resources
}

fn version_part(part: &str) -> u16 {
    part.parse()
        .expect("Windows version components must fit in 16 bits")
}

fn version_info(major: u16, minor: u16, patch: u16, version: &str) -> Vec<u8> {
    let mut data = Vec::new();
    let high = (u32::from(major) << 16) | u32::from(minor);
    let low = u32::from(patch) << 16;
    let flags = u32::from(!env!("CARGO_PKG_VERSION_PRE").is_empty()); // VS_FF_PRERELEASE
    version_block(&mut data, "VS_VERSION_INFO", 52, 0, |data| {
        for field in [
            0xfeef_04bd,
            0x0001_0000, // signature, structure version
            high,
            low,
            high,
            low, // numeric file and product versions
            0x3f,
            flags, // flags mask and flags
            0x0004_0004,
            1,
            0, // VOS_NT_WINDOWS32, VFT_APP, no subtype
            0,
            0, // no file date
        ] {
            dword(data, field);
        }
        version_block(data, "StringFileInfo", 0, 1, |data| {
            let table = format!("{EN_US:04X}{UTF16_LE:04X}");
            version_block(data, &table, 0, 1, |data| {
                for (key, value) in [
                    ("FileDescription", DESCRIPTION),
                    ("FileVersion", version),
                    ("InternalName", "WipeInk"),
                    ("OriginalFilename", "WipeInk.exe"),
                    ("ProductName", "WipeInk"),
                    ("ProductVersion", env!("CARGO_PKG_VERSION")),
                ] {
                    let units = u16::try_from(value.encode_utf16().count() + 1)
                        .expect("Windows version string is too long");
                    version_block(data, key, units, 1, |data| wide_string(data, value));
                }
            });
        });
        version_block(data, "VarFileInfo", 0, 1, |data| {
            version_block(data, "Translation", 4, 0, |data| {
                word(data, EN_US);
                word(data, UTF16_LE);
            });
        });
    });
    data
}

fn version_block(
    data: &mut Vec<u8>,
    key: &str,
    value_len: u16,
    value_type: u16,
    write_value_and_children: impl FnOnce(&mut Vec<u8>),
) {
    align4(data);
    let start = data.len();
    word(data, 0);
    word(data, value_len);
    word(data, value_type);
    wide_string(data, key);
    align4(data);
    write_value_and_children(data);
    let block_len = u16::try_from(data.len() - start).expect("Windows version block is too long");
    data[start..start + 2].copy_from_slice(&block_len.to_le_bytes());
}

fn manifest(version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="WipeInk.TattooStudio" version="{version}" processorArchitecture="*"/>
  <description>{DESCRIPTION}</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/></application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#
    )
}

// Microsoft binary .res: an empty leading header followed by aligned resource records.
fn resource_file(resources: &[Resource<'_>]) -> Vec<u8> {
    let mut output = Vec::new();
    res_record(&mut output, 0, 0, 0, 0, &[]);
    for resource in resources {
        res_record(
            &mut output,
            resource.kind,
            resource.id,
            resource.language,
            0x30,
            resource.bytes,
        );
    }
    output
}

fn res_record(out: &mut Vec<u8>, kind: u16, id: u16, lang: u16, flags: u16, data: &[u8]) {
    dword(out, data.len() as u32);
    dword(out, 32); // Header size with two ordinal identifiers.
    for ordinal in [kind, id] {
        word(out, 0xffff);
        word(out, ordinal);
    }
    dword(out, 0); // DataVersion
    word(out, flags);
    word(out, lang);
    dword(out, 0); // Version
    dword(out, 0); // Characteristics
    out.extend_from_slice(data);
    align4(out);
}

// MinGW linkers need a COFF object, not a .res file. The section contains PE resource
// directories of type -> ID -> language and a relocation on each payload RVA.
fn resource_object(resources: &[Resource<'_>], arch: &str) -> Vec<u8> {
    let (machine, addr32nb) = match arch {
        "x86" => (0x014c, 0x0007),
        "x86_64" => (0x8664, 0x0003),
        "aarch64" => (0xaa64, 0x0002),
        _ => panic!("unsupported Windows COFF architecture: {arch}"),
    };
    let groups = resources.chunk_by(|left, right| left.kind == right.kind);
    let type_count = groups.clone().count();
    let count = resources.len();
    let mut names = 16 + 8 * type_count;
    let languages = names + 16 * type_count + 8 * count;
    let data_entries = languages + 24 * count;
    let mut section = vec![0; data_entries + 16 * count];
    set_word(&mut section, 14, type_count as u16);
    let mut first = 0;
    for (index, group) in groups.enumerate() {
        directory_entry(&mut section, 16 + 8 * index, group[0].kind, names, true);
        set_word(&mut section, names + 14, group.len() as u16);
        for (index, resource) in group.iter().enumerate() {
            let lang = languages + (first + index) * 24;
            let data_entry = data_entries + (first + index) * 16;
            directory_entry(
                &mut section,
                names + 16 + 8 * index,
                resource.id,
                lang,
                true,
            );
            set_word(&mut section, lang + 14, 1);
            directory_entry(
                &mut section,
                lang + 16,
                resource.language,
                data_entry,
                false,
            );
            let payload = section.len() as u32;
            set_dword(&mut section, data_entry, payload);
            set_dword(&mut section, data_entry + 4, resource.bytes.len() as u32);
            section.extend_from_slice(resource.bytes);
            align4(&mut section);
        }
        names += 16 + 8 * group.len();
        first += group.len();
    }

    let name = b".rsrc\0\0\0";
    let raw = 20 + 40; // File and section headers.
    let relocations = raw + section.len();
    let symbols = relocations + 10 * count;
    let mut output = Vec::with_capacity(symbols + 18 + 4);
    word(&mut output, machine);
    word(&mut output, 1);
    dword(&mut output, 0);
    dword(&mut output, symbols as u32);
    dword(&mut output, 1);
    word(&mut output, 0);
    word(&mut output, 0);
    output.extend_from_slice(name);
    dword(&mut output, 0);
    dword(&mut output, 0);
    dword(&mut output, section.len() as u32);
    dword(&mut output, raw as u32);
    dword(&mut output, relocations as u32);
    dword(&mut output, 0);
    word(&mut output, count as u16);
    word(&mut output, 0);
    dword(&mut output, 0x4030_0040); // Readable, 4-byte aligned initialized data.
    output.extend_from_slice(&section);
    for index in 0..count {
        dword(&mut output, (data_entries + 16 * index) as u32);
        dword(&mut output, 0); // Index of the .rsrc section symbol.
        word(&mut output, addr32nb);
    }
    output.extend_from_slice(name);
    dword(&mut output, 0); // Symbol's offset within the section.
    word(&mut output, 1); // Section number.
    word(&mut output, 0); // No associated type.
    output.extend_from_slice(&[3, 0]); // Static symbol, no auxiliary record.
    dword(&mut output, 4); // Empty string table (length field only).
    output
}

fn directory_entry(data: &mut [u8], at: usize, id: u16, offset: usize, subdirectory: bool) {
    set_dword(data, at, u32::from(id));
    let offset = offset as u32 | if subdirectory { 0x8000_0000 } else { 0 };
    set_dword(data, at + 4, offset);
}

fn wide_string(data: &mut Vec<u8>, string: &str) {
    for unit in string.encode_utf16().chain([0]) {
        word(data, unit);
    }
}

fn align4(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(4), 0);
}

fn word(data: &mut Vec<u8>, value: u16) {
    data.extend_from_slice(&value.to_le_bytes());
}

fn dword(data: &mut Vec<u8>, value: u32) {
    data.extend_from_slice(&value.to_le_bytes());
}

fn set_word(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn set_dword(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
