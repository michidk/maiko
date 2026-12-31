//! Source-free compiler/runtime kits, shared by the CLI and browser.
use crate::{
    image::{Result, hash},
    prepare::Files,
};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};

const MAX_KIT: u64 = 384 * 1024 * 1024;
const MAX_ENTRY: u64 = 256 * 1024 * 1024;
/// The largest kit archive the builders read.
pub const MAX_KIT_FILE: u64 = 768 * 1024 * 1024;
/// The launcher executables a runtime kit may carry (Windows; Linux and macOS).
// shortcut: accept launcher names from older Windows kits until they are retired.
pub const LAUNCHERS: [&str; 4] = ["launcher.exe", "maiko-launcher.exe", "maiko.exe", "maiko"];
/// Format 2 kits carry link inputs instead of a prebuilt executable template.
pub const FORMAT: u32 = 2;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Linux,
    Windows,
    Macos,
    Web,
}
impl Target {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "linux" => Ok(Self::Linux),
            "windows" => Ok(Self::Windows),
            "macos" => Ok(Self::Macos),
            "web" => Ok(Self::Web),
            _ => Err("Target must be linux, windows, macos or web".into()),
        }
    }
    pub fn executable(self) -> &'static str {
        match self {
            Self::Linux | Self::Macos => "redguard-native",
            Self::Windows => "maiko.exe",
            Self::Web => "maiko.wasm",
        }
    }
    pub fn assembly_format(self) -> &'static str {
        match self {
            Self::Linux => "elf64",
            Self::Windows => "win64",
            Self::Macos => "macho64",
            Self::Web => "wasm32",
        }
    }
    pub fn tools(self) -> &'static [&'static str] {
        match self {
            Self::Linux | Self::Windows => &["sr", "nasm", "lld"],
            Self::Macos => &["sr-llasm", "dmd", "opt", "llc", "lld"],
            Self::Web => &["sr-llasm", "dmd", "llvm"],
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub target: Target,
    pub revision: String,
    pub files: std::collections::BTreeMap<String, String>,
    pub package_files: Vec<String>,
}

pub struct Kit {
    pub manifest: Manifest,
    pub files: Files,
}

pub fn safe_path(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 240
        && name.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-+.".contains(&byte))
        })
}

pub(crate) fn unzip(bytes: &[u8]) -> Result<Files> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    if zip.len() > 4096 {
        return Err("Too many files in runtime kit".into());
    }
    let mut files = Files::new();
    let mut size = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|error| error.to_string())?
            .into_owned();
        if !safe_path(&name) || files.contains_key(&name) {
            return Err(format!("Unsafe or duplicate kit path: {name}"));
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("Symlinks are not allowed in runtime kits".into());
        }
        size = size.checked_add(entry.size()).ok_or("Kit size overflow")?;
        if size > MAX_KIT || entry.size() > MAX_ENTRY {
            return Err("Runtime kit exceeds the size limit".into());
        }
        let mut output = Vec::new();
        entry
            .by_ref()
            .take(MAX_ENTRY + 1)
            .read_to_end(&mut output)
            .map_err(|error| error.to_string())?;
        if output.len() as u64 != entry.size() {
            return Err("Runtime kit entry size mismatch".into());
        }
        files.insert(name, output);
    }
    Ok(files)
}

pub fn zip(files: &Files, executable: Option<&str>) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        if !safe_path(name) {
            return Err(format!("Unsafe package path: {name}"));
        }
        let mode = if Some(name.as_str()) == executable
            || LAUNCHERS.contains(&name.as_str())
            || name.ends_with(".dylib")
        {
            0o755
        } else {
            0o644
        };
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            // zip 9 defaults the host to DOS on Windows, which drops these Unix modes.
            .system(zip::System::Unix)
            .unix_permissions(mode);
        zip.start_file(name, options)
            .map_err(|error| error.to_string())?;
        zip.write_all(bytes).map_err(|error| error.to_string())?;
    }
    Ok(zip
        .finish()
        .map_err(|error| error.to_string())?
        .into_inner())
}

impl Kit {
    pub fn load(bytes: &[u8], target: Target) -> Result<Self> {
        let files = unzip(bytes)?;
        let manifest_bytes = files.get("manifest.json").ok_or("Missing kit manifest")?;
        if manifest_bytes.len() > 1024 * 1024 {
            return Err("Runtime manifest exceeds the size limit".into());
        }
        let manifest: Manifest =
            serde_json::from_slice(manifest_bytes).map_err(|error| error.to_string())?;
        if manifest.format != FORMAT || manifest.target != target {
            return Err("Runtime kit format or target does not match".into());
        }
        if files.len() != manifest.files.len() + 1 {
            return Err("Runtime kit contains unlisted files".into());
        }
        for (name, expected) in &manifest.files {
            if hash(
                files
                    .get(name)
                    .ok_or_else(|| format!("Missing kit file {name}"))?,
            ) != *expected
            {
                return Err(format!("Runtime kit checksum mismatch: {name}"));
            }
        }
        for tool in target.tools() {
            let name = format!("tools/{tool}.wasm");
            if !files
                .get(&name)
                .is_some_and(|data| data.starts_with(b"\0asm\x01\0\0\0"))
            {
                return Err(format!("Invalid WebAssembly tool: {name}"));
            }
        }
        if !manifest
            .package_files
            .iter()
            .any(|name| name == "LICENSES.txt")
        {
            return Err("Runtime kit lacks licence notices".into());
        }
        for name in &manifest.package_files {
            if !safe_path(name) || !files.contains_key(&format!("runtime/{name}")) {
                return Err(format!("Missing runtime package file {name}"));
            }
        }
        for name in crate::link::required(target) {
            if !files.contains_key(&name) {
                return Err(format!("Missing linker input {name}"));
            }
        }
        if matches!(target, Target::Macos | Target::Web) {
            for name in ["tools/llasm.d", "tools/dlang.js"] {
                if files
                    .get(name)
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
                    .is_none_or(str::is_empty)
                {
                    return Err(format!("Missing or invalid LLVM compiler asset {name}"));
                }
            }
        }
        if target == Target::Macos {
            for arch in crate::macos::ARCHITECTURES {
                for name in crate::macos::linker_inputs(arch)? {
                    if !files.contains_key(&name) {
                        return Err(format!("Missing Mac linker input {name}"));
                    }
                }
            }
        }
        Ok(Self { manifest, files })
    }

    pub fn compiler_files(&self) -> Files {
        self.files
            .iter()
            .filter(|(name, _)| {
                name.starts_with(
                    if matches!(self.manifest.target, Target::Macos | Target::Web) {
                        "support/llasm/"
                    } else {
                        "support/"
                    },
                )
            })
            .map(|(name, bytes)| {
                (
                    name.strip_prefix("support/llasm/")
                        .unwrap_or(name)
                        .to_owned(),
                    bytes.clone(),
                )
            })
            .collect()
    }

    pub fn package(&self, executable: &[u8]) -> Result<Vec<u8>> {
        if executable.is_empty() {
            return Err("The linker produced no executable. No package was produced.".into());
        }
        let target = self.manifest.target;
        let mut files = Files::new();
        for name in &self.manifest.package_files {
            if name == "LICENSES.txt" {
                continue;
            }
            // Kits name the launcher launcher.exe (v1.1.7 and earlier) or maiko-launcher.exe.
            let destination = if target == Target::Windows
                && matches!(
                    name.as_str(),
                    "launcher.exe" | "maiko.exe" | "maiko-launcher.exe"
                ) {
                "maiko-launcher.exe"
            } else {
                name
            };
            files.insert(
                destination.into(),
                self.files[&format!("runtime/{name}")].clone(),
            );
        }
        files.insert(target.executable().into(), executable.to_vec());
        zip(&files, Some(target.executable()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_package_renames_the_launcher_and_omits_licence_notices() {
        for launcher in ["launcher.exe", "maiko.exe", "maiko-launcher.exe"] {
            let runtime = Files::from([
                (launcher.into(), b"launcher".to_vec()),
                ("README.txt".into(), b"Instructions".to_vec()),
                ("LICENSES.txt".into(), b"Notices".to_vec()),
            ]);
            let kit = Kit {
                manifest: Manifest {
                    format: FORMAT,
                    target: Target::Windows,
                    revision: "test".into(),
                    files: Default::default(),
                    package_files: runtime.keys().cloned().collect(),
                },
                files: runtime
                    .into_iter()
                    .map(|(name, bytes)| (format!("runtime/{name}"), bytes))
                    .collect(),
            };
            let package = unzip(&kit.package(b"game").unwrap()).unwrap();
            assert_eq!(
                package,
                Files::from([
                    ("maiko-launcher.exe".into(), b"launcher".to_vec()),
                    ("README.txt".into(), b"Instructions".to_vec()),
                    ("maiko.exe".into(), b"game".to_vec()),
                ])
            );
        }
    }

    fn macos_kit() -> (Vec<u8>, Vec<u8>) {
        let thin = |cpu, subtype| {
            [0xfeedfacfu32, cpu, subtype, 2, 0, 0, 0, 0]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>()
        };
        let executable =
            crate::macho::universal(&thin(0x01000007, 3), &thin(0x0100000c, 0)).unwrap();
        let mut files = Files::new();
        for tool in Target::Macos.tools() {
            files.insert(format!("tools/{tool}.wasm"), b"\0asm\x01\0\0\0".to_vec());
        }
        for name in ["llasm.d", "dlang.js"] {
            files.insert(format!("tools/{name}"), b"compiler source".to_vec());
        }
        for arch in crate::macos::ARCHITECTURES {
            for name in crate::macos::linker_inputs(arch).unwrap() {
                files.insert(name, b"runtime support".to_vec());
            }
        }
        files.insert("runtime/LICENSES.txt".into(), b"Licence notices".to_vec());
        files.insert("runtime/README.md".into(), b"Launch instructions".to_vec());
        let package_files = files
            .keys()
            .filter_map(|name| name.strip_prefix("runtime/").map(str::to_owned))
            .collect();
        let manifest = Manifest {
            format: FORMAT,
            target: Target::Macos,
            revision: "test".into(),
            files: files
                .iter()
                .map(|(name, bytes)| (name.clone(), hash(bytes)))
                .collect(),
            package_files,
        };
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        (zip(&files, None).unwrap(), executable)
    }

    #[test]
    fn web_kit_requires_the_runtime_and_instruction_helpers() {
        let (bytes, _) = macos_kit();
        let mac = Kit::load(&bytes, Target::Macos).unwrap();
        let mut files: Files = mac
            .files
            .into_iter()
            .filter(|(name, _)| name.starts_with("tools/") || name == "runtime/LICENSES.txt")
            .collect();
        let archive = |files: &Files| {
            let mut files = files.clone();
            let manifest = Manifest {
                format: FORMAT,
                target: Target::Web,
                revision: "test".into(),
                files: files
                    .iter()
                    .map(|(name, bytes)| (name.clone(), hash(bytes)))
                    .collect(),
                package_files: vec!["LICENSES.txt".into()],
            };
            files.insert(
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            );
            zip(&files, None).unwrap()
        };
        assert!(Kit::load(&archive(&files), Target::Web).is_err());
        files.insert("tools/llvm.wasm".into(), b"\0asm\x01\0\0\0".to_vec());
        for name in crate::web::linker_inputs() {
            files.insert(name, b"game-free runtime input".to_vec());
        }
        let bytes = archive(&files);
        assert!(Kit::load(&bytes, Target::Web).is_ok());
        assert!(Kit::load(&bytes, Target::Macos).is_err());
        files.remove("support/link/llasm_float.o");
        assert!(Kit::load(&archive(&files), Target::Web).is_err());
    }

    #[test]
    fn macos_package_contains_both_architectures_and_no_compiler() {
        let (bytes, executable) = macos_kit();
        let kit = Kit::load(&bytes, Target::Macos).unwrap();
        assert!(kit.package(b"").is_err());
        let package = kit.package(&executable).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(package)).unwrap();
        let names: Vec<_> = archive
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        assert!(names.iter().all(|name| !name.starts_with("tools/")
            && !name.starts_with("support/")
            && !name.ends_with(".command")
            && name != "LICENSES.txt"
            && name != "RGFX.EXE"));
        let mut binary = Vec::new();
        archive
            .by_name("redguard-native")
            .unwrap()
            .read_to_end(&mut binary)
            .unwrap();
        crate::macho::check_universal(&binary).unwrap();
        assert_eq!(binary, executable);
        assert_eq!(
            archive
                .by_name("redguard-native")
                .unwrap()
                .unix_mode()
                .unwrap()
                & 0o777,
            0o755
        );
    }

    #[test]
    fn kits_with_unknown_manifest_fields_are_refused() {
        let manifest = br#"{"format":2,"target":"macos","revision":"r","files":{},"package_files":[],"package_links":{"a":"b"}}"#;
        let bytes = zip(
            &Files::from([("manifest.json".into(), manifest.to_vec())]),
            None,
        )
        .unwrap();
        assert!(Kit::load(&bytes, Target::Macos).is_err());
    }

    #[test]
    fn refuses_escaping_and_windows_paths() {
        for name in ["../x", "/x", "x/../y", "C:/x", "x\\y", "", "x//y", "x\0y"] {
            assert!(!safe_path(name), "{name}");
        }
        assert!(safe_path("link/libasound.so.2"));
    }
    #[test]
    fn zip_roundtrip_retains_files_and_executable_permissions() {
        let files = Files::from([
            ("redguard-native".into(), b"\x7fELF".to_vec()),
            ("LICENSES.txt".into(), b"Notice".to_vec()),
        ]);
        let bytes = zip(&files, Some("redguard-native")).unwrap();
        assert_eq!(unzip(&bytes).unwrap(), files);
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(
            archive
                .by_name("redguard-native")
                .unwrap()
                .unix_mode()
                .unwrap()
                & 0o777,
            0o755
        );
    }
}
