//! Runtime archives, cross-link checks and release kits.
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};

mod kits;
pub use kits::sources;
mod licenses;
mod macos;
mod runtime;
mod toolchain;
pub use runtime::{CRATE_IMPORT_LIBRARIES, crate_import_libraries, runtime};
pub use toolchain::*;

pub const WINDOWS: &str = "x86_64-pc-windows-gnu";
pub const LINUX: &str = "x86_64-unknown-linux-gnu";
const ARM_MAC: &str = "aarch64-apple-darwin";
const INTEL_MAC: &str = "x86_64-apple-darwin";
const ARM_LINUX: &str = "aarch64-unknown-linux-gnu";
const WEB: &str = "wasm32-unknown-unknown";

#[derive(Parser)]
#[command(name = "cargo xtask")]
struct Cli {
    #[command(subcommand)]
    command: Task,
}
#[derive(Subcommand)]
enum Task {
    /// Assemble and checksum the four game-free release kits.
    Kits {
        #[arg(long)]
        output: PathBuf,
        /// Build one platform group; macOS also produces the browser kit.
        #[arg(long, value_parser = ["linux", "windows", "macos"])]
        target: Option<String>,
        /// Also check the browser and CLI builds with the owned RGFX.EXE.
        #[arg(long)]
        exe: Option<PathBuf>,
        #[arg(long, default_value = "wasmtime")]
        wasmtime: PathBuf,
    },
    /// Build and fingerprint a runtime archive.
    Runtime {
        #[arg(long)]
        target: String,
        #[arg(long, default_value = "runtime")]
        component: String,
        #[arg(long)]
        llasm: bool,
    },
    /// Collect license notices from the locked dependency graph.
    Licenses {
        #[arg(long,default_value=WINDOWS)]
        target: String,
    },
    /// Cross-link the macOS fixtures and optionally build the game or kit inputs.
    Macos(macos::Options),
    /// Build link inputs and launcher for a Linux or Windows kit.
    LinkInputs {
        #[arg(long,value_parser=["windows","linux"])]
        target: String,
        #[arg(long)]
        output: PathBuf,
    },
}
pub fn run(args: &[String]) -> Result<()> {
    match Cli::parse_from(std::iter::once("xtask").chain(args.iter().map(String::as_str))).command {
        Task::Kits {
            output,
            target,
            exe,
            wasmtime,
        } => kits::build(&output, target.as_deref(), exe.as_deref(), &wasmtime)?,
        Task::Runtime {
            target,
            component,
            llasm,
        } => println!("{}", runtime(&target, &component, llasm)?.0.display()),
        Task::Licenses { target } => println!("{}", licenses::notices(&target)?),
        Task::Macos(options) => {
            macos::build(&options)?;
        }
        Task::LinkInputs { target, output } => {
            kits::link_inputs(&target, &output)?;
            println!("{}", output.display());
        }
    }
    Ok(())
}

pub fn checked(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("starting {cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} exited with {status}");
    Ok(())
}
pub fn logged(cmd: &mut Command, log: &Path) -> Result<()> {
    let f = File::create(log)?;
    checked(cmd.stdout(f.try_clone()?).stderr(f)).with_context(|| format!("see {}", log.display()))
}
fn capture(cmd: &mut Command) -> Result<String> {
    let out = cmd
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("starting {cmd:?}"))?;
    ensure!(out.status.success(), "{cmd:?} exited with {}", out.status);
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
fn metadata(options: &[&str]) -> Result<Value> {
    Ok(serde_json::from_str(&capture(
        Command::new("cargo")
            .args(["metadata", "--locked", "--format-version=1"])
            .args(options),
    )?)?)
}
fn target_dir() -> Result<PathBuf> {
    Ok(metadata(&["--no-deps"])?["target_directory"]
        .as_str()
        .context("missing Cargo target directory")?
        .into())
}
fn digest(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
fn manifest(
    root: &Path,
    directories: &[&str],
    files: &[&str],
    filter: fn(&Path) -> bool,
) -> Result<Value> {
    let mut paths: Vec<_> = directories
        .iter()
        .chain(files)
        .map(|p| root.join(p))
        .collect();
    let mut hashes = json!({});
    while let Some(p) = paths.pop() {
        if p.is_dir() {
            for entry in p.read_dir()? {
                let entry = entry?;
                if !entry.file_type()?.is_symlink()
                    && (entry.file_type()?.is_dir() || filter(&entry.path()))
                {
                    paths.push(entry.path());
                }
            }
        } else {
            hashes[p.strip_prefix(root)?.to_string_lossy().as_ref()] = json!(digest(&p)?);
        }
    }
    Ok(hashes)
}
fn save(path: &Path, data: &Value) -> Result<()> {
    Ok(fs::write(
        path,
        format!("{}\n", serde_json::to_string_pretty(data)?),
    )?)
}
fn download(url: &str, dest: &Path, expected: Option<&str>) -> Result<()> {
    let verify = |path: &Path| -> Result<()> {
        if let Some(expected) = expected {
            ensure!(
                digest(path)? == expected,
                "checksum mismatch for {}",
                dest.display()
            );
        }
        Ok(())
    };
    if dest.exists() {
        return verify(dest);
    }
    let temp = tempfile::NamedTempFile::new_in(dest.parent().context("download directory")?)?;
    checked(
        Command::new("curl")
            .args(["-fsSL", "--max-time", "300", url, "-o"])
            .arg(temp.path()),
    )?;
    verify(temp.path())?;
    temp.persist(dest)?;
    Ok(())
}

/// One release kit: its name, the Rust target whose license notices it ships and, for Linux and
/// Windows, how it is linked. The macOS kit comes from the macOS backend and the web kit from the
/// macOS kit; both need the browser's own tools.
pub struct Platform {
    pub name: &'static str,
    pub triple: &'static str,
    pub desktop: Option<Link>,
}
/// A desktop kit is linked from link inputs in this container image and carries this launcher.
pub struct Link {
    pub image: &'static str,
    pub memory: &'static str,
    pub launcher: &'static str,
}
pub const PLATFORMS: [Platform; 4] = [
    Platform {
        name: "linux",
        triple: LINUX,
        desktop: Some(Link {
            image: LINUX_IMAGE,
            memory: "3g",
            launcher: "maiko",
        }),
    },
    Platform {
        name: "windows",
        triple: WINDOWS,
        desktop: Some(Link {
            image: IMAGE,
            memory: "4g",
            launcher: "maiko-launcher.exe",
        }),
    },
    Platform {
        name: "macos",
        triple: ARM_MAC,
        desktop: None,
    },
    Platform {
        name: "web",
        triple: WEB,
        desktop: None,
    },
];
pub fn platform(name: &str) -> Result<&'static Platform> {
    PLATFORMS
        .iter()
        .find(|platform| platform.name == name)
        .with_context(|| format!("unknown kit platform {name}"))
}

/// Shared by the full desktop game build and game-free link input export.
pub struct Desktop {
    pub triple: &'static str,
    pub image: &'static str,
    pub memory: &'static str,
    pub base: Value,
    pub image_id: Value,
}
impl Desktop {
    pub fn load(name: &str) -> Result<Self> {
        let platform = platform(name)?;
        let link = platform
            .desktop
            .as_ref()
            .context("Expected a native desktop target")?;
        let base = ensure_tool_image()?;
        let image_id = if link.image == LINUX_IMAGE {
            json!(ensure_linux_image()?)
        } else {
            base["image_id"].clone()
        };
        Ok(Self {
            triple: platform.triple,
            image: link.image,
            memory: link.memory,
            base,
            image_id,
        })
    }
}
