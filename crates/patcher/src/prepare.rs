//! Prepare checked SR inputs for local tools, the native CLI and the browser.
use crate::image::{Build, Image, Result};
use regex::bytes::Regex;
use std::collections::BTreeMap;

include!(concat!(env!("OUT_DIR"), "/sources.rs"));
pub type Files = BTreeMap<String, Vec<u8>>;

pub fn text<'a>(files: &'a Files, name: &str) -> Result<&'a str> {
    std::str::from_utf8(files.get(name).ok_or_else(|| format!("Missing {name}"))?)
        .map_err(|_| format!("Invalid UTF-8 in {name}"))
}

/// Optional changes selected when a package is built.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Append `v5_fixes.sci`: the behavior of the build 5.0 executable on the reference image.
    pub v5_fixes: bool,
}

fn utf8(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|_| "Invalid metadata encoding".into())
}

fn append(files: &mut Files, name: &str, value: &str) {
    files
        .entry(name.into())
        .or_default()
        .extend_from_slice(value.as_bytes());
}

#[derive(Debug, PartialEq, Eq)]
pub struct Replacement<'a> {
    pub address: u32,
    pub len: usize,
    pub text: &'a str,
    pub digest: &'a str,
}
/// Documentation can cover consecutive entries. Each entry has its own byte guard.
pub fn parse_table(bytes: &[u8]) -> Result<Vec<Replacement<'_>>> {
    let source = std::str::from_utf8(bytes).map_err(|_| "Invalid replacement table encoding")?;
    let mut documentation = String::new();
    let mut digest = None;
    let mut entries = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in source.lines() {
        if line.trim().is_empty() {
            documentation.clear();
            digest = None;
        } else if let Some(comment) = line.strip_prefix('#') {
            if let Some(value) = comment.trim().strip_prefix("sha256:") {
                digest = Some(value.trim());
            } else {
                documentation.push_str(comment);
                documentation.push('\n');
            }
        } else {
            for field in ["Original:", "Replacement:", "Effect:", "Why:", "Evidence:"] {
                if !documentation
                    .lines()
                    .any(|line| line.trim_start().starts_with(field))
                {
                    return Err(format!("Replacement lacks {field}: {line}"));
                }
            }
            let mut parts = line.splitn(3, ',');
            let label = parts.next().ok_or("Missing replacement label")?;
            let address =
                u32::from_str_radix(label.strip_prefix("loc_").ok_or("Invalid label")?, 16)
                    .map_err(|_| "Invalid replacement address")?;
            let len = parts
                .next()
                .ok_or("Missing replacement length")?
                .parse()
                .map_err(|_| "Invalid replacement length")?;
            let text = parts.next().ok_or("Missing replacement text")?;
            let digest = digest
                .take()
                .ok_or_else(|| format!("Missing hash for {label}"))?;
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("Invalid hash for {label}"));
            }
            if !seen.insert(address) {
                return Err(format!("Duplicate label {label}"));
            }
            entries.push(Replacement {
                address,
                len,
                text,
                digest,
            });
        }
    }
    if entries.is_empty() {
        return Err("Empty replacement table".into());
    }
    Ok(entries)
}
/// Splits a shared table (metadata/shared) into the table one translator backend reads: an entry
/// `loc_X,length` followed by `native: text` and `llasm: text` lines becomes `loc_X,length,text`.
/// Comments pass through for parse_table. Every native replacement needs an LLasm one.
pub fn backend_table(bytes: &[u8], backend: &str) -> Result<String> {
    let mut output = String::new();
    let (mut header, mut bodies) = (None, Vec::new());
    let (mut native, mut llasm) = (
        std::collections::BTreeSet::new(),
        std::collections::BTreeSet::new(),
    );
    for line in utf8(bytes)?.lines().chain(std::iter::once("")) {
        if let Some((name, text)) = line
            .split_once(": ")
            .filter(|(name, _)| matches!(*name, "native" | "llasm"))
        {
            let label: &str =
                header.ok_or_else(|| format!("Replacement without an address: {line}"))?;
            if bodies.contains(&name) {
                return Err(format!("Two {name} replacements for {label}"));
            }
            bodies.push(name);
            let address = label.split(',').next().unwrap_or_default();
            if name == "native" {
                &mut native
            } else {
                &mut llasm
            }
            .insert(address);
            if name == backend {
                output.push_str(&format!("{label},{text}\n"));
            }
            continue;
        }
        if let Some(label) = header.take()
            && bodies.is_empty()
        {
            return Err(format!("{label} has no replacement"));
        }
        bodies.clear();
        if line.starts_with("loc_") {
            if line.matches(',').count() != 1 {
                return Err(format!("Expected loc_ADDRESS,LENGTH: {line}"));
            }
            header = Some(line);
        } else {
            output.push_str(line);
            output.push('\n');
        }
    }
    // Drop the line the sentinel added.
    output.pop();
    if let Some(address) = native.difference(&llasm).next() {
        return Err(format!("{address} has no LLasm replacement"));
    }
    Ok(output)
}

/// The backend view of a table in metadata/shared.
pub(crate) fn shared_table(name: &str, backend: &str) -> Result<String> {
    let path = format!("shared-metadata/{name}");
    let bytes = SOURCES
        .iter()
        .find(|(source, _)| *source == path)
        .ok_or_else(|| format!("Missing {path}"))?
        .1;
    backend_table(bytes, backend)
}

pub(crate) fn replacements(bytes: &[u8], image: &Image) -> Result<String> {
    let mut output = String::new();
    for Replacement {
        address,
        len,
        text,
        digest,
    } in parse_table(bytes)?
    {
        let label = format!("loc_{address:X}");
        let address = image
            .check(address, len, digest)
            .map_err(|error| format!("{error} ({label})"))?;
        output.push_str(&format!("loc_{address:X},{len},{}\n", image.relabel(text)?));
    }
    Ok(output)
}

pub fn prepare(bytes: &[u8], options: Options) -> Result<Files> {
    let image = Image::load(bytes)?;
    let mut files = Files::new();
    for (path, data) in SOURCES
        .iter()
        .filter(|(path, _)| path.starts_with("metadata/"))
    {
        let name = path.split('/').next_back().ok_or("Invalid embedded path")?;
        let data = match name {
            "instruction_replacements.sci" => replacements(data, &image)?.into_bytes(),
            "global_aliases.sci" => image.aliases(utf8(data)?)?.into_bytes(),
            _ if name.ends_with(".sci") => image.relabel(utf8(data)?)?.into_bytes(),
            _ => data.to_vec(),
        };
        files.insert(name.into(), data);
    }
    if options.v5_fixes && image.build == Build::Build5 {
        return Err(
            "This RGFX.EXE is build 5.0, which already contains the version 5 fixes".into(),
        );
    }
    for address in [0xf70b6, 0xf70eb, 0x119cde, 0x13b3d7, 0x13b461] {
        let address = image.address(address)?;
        if image.at(address, 4)? != [0x66, 0xa9, 0x89, 0xcf] {
            return Err(format!("Overlapping instruction changed at {address:#x}"));
        }
    }
    let object = image.objects.get(1).ok_or("Missing code object")?;
    let regex = Regex::new(r"_[A-Z][A-Z0-9_]+@[0-9]+\x00").map_err(|error| error.to_string())?;
    let names: Vec<_> = regex.find_iter(&object.data).collect();
    if names.len() != 130 {
        return Err("Unexpected Glide import-name inventory".into());
    }
    files.insert(
        "fixup_do_not_interpret_as_code.sci".into(),
        names
            .iter()
            .map(|name| format!("loc_{:X}\n", object.base as usize + name.start()))
            .collect::<String>()
            .into_bytes(),
    );
    for (path, data) in SOURCES
        .iter()
        .filter(|(path, _)| path.starts_with("native-metadata/"))
    {
        let name = path.split('/').next_back().ok_or("Invalid embedded path")?;
        match name {
            "global_aliases.sci" => append(&mut files, name, &image.aliases(utf8(data)?)?),
            "fixup_do_not_interpret_as_code.sci" => {
                append(&mut files, name, &image.relabel(utf8(data)?)?)
            }
            _ if name.ends_with(".sci") => {
                files.insert(name.into(), image.relabel(utf8(data)?)?.into_bytes());
            }
            _ => {
                files.insert(name.into(), data.to_vec());
            }
        }
    }
    let native = shared_table("instruction_replacements.sci", "native")?;
    append(
        &mut files,
        "instruction_replacements.sci",
        &replacements(native.as_bytes(), &image)?,
    );
    if options.v5_fixes {
        let fixes = shared_table("v5_fixes.sci", "native")?;
        append(
            &mut files,
            "instruction_replacements.sci",
            &replacements(fixes.as_bytes(), &image)?,
        );
    }
    // This range contains lookup data. SR's exact-target no-code list must
    // include each address, matching the existing pipeline's exclusion.
    for address in 0x160000..0x163000 {
        append(
            &mut files,
            "fixup_do_not_interpret_as_code.sci",
            &format!("loc_{address:X}\n"),
        );
    }
    for index in 0..124u32 {
        let address = image.address(0x13d988)? + index * 5;
        let code = image.at(address, 5)?;
        let displacement =
            i32::from_le_bytes(code[1..].try_into().map_err(|_| "Invalid Glide call")?);
        if code[0] != 0xe8
            || i64::from(address) + 5 + i64::from(displacement)
                != i64::from(image.address(0x128c60)?)
        {
            return Err(format!("Glide stub changed at {address:#x}"));
        }
        let pointer = u32::from_le_bytes(
            image
                .at(image.address(0x13dc14)? + index * 4, 4)?
                .try_into()
                .map_err(|_| "Invalid Glide pointer")?,
        )
        .checked_add(0x20000)
        .ok_or("Glide pointer overflow")?;
        let decorated = image.at(pointer, 128)?;
        let name = std::str::from_utf8(
            decorated
                .split(|&byte| byte == 0)
                .next()
                .ok_or("Missing Glide name")?,
        )
        .map_err(|_| "Invalid Glide name")?;
        let (symbol, count) = name
            .strip_prefix('_')
            .and_then(|value| value.split_once('@'))
            .ok_or("Invalid Glide ABI name")?;
        let bytes: u32 = count.parse().map_err(|_| "Invalid Glide argument count")?;
        if !symbol
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            || !bytes.is_multiple_of(4)
            || bytes > 64
        {
            return Err("Invalid Glide ABI name".into());
        }
        append(
            &mut files,
            "external_procedures.sci",
            &format!("loc_{address:X},host_glide_{index}\n"),
        );
        append(
            &mut files,
            "glide_services.inc",
            &format!(
                "HOST_SERVICE host_glide_{index}, {}, {bytes}\n",
                0x2000 + index
            ),
        );
        append(
            &mut files,
            "glide_imports.h",
            &format!("#define RG_{symbol} {index}\n"),
        );
    }
    files.insert("RGFX.EXE".into(), image.translator_input()?);
    Ok(files)
}

pub fn runtime_sources() -> Files {
    SOURCES
        .iter()
        .filter_map(|(path, data)| {
            path.strip_prefix("runtime/")
                .map(|name| (name.into(), data.to_vec()))
        })
        .collect()
}
