//! Build the WebAssembly tools and export game-free runtime kits.
use maiko_patcher::{
    image::hash,
    kit::{FORMAT, Kit, MAX_KIT_FILE, Manifest, Target, zip},
    native::read_limited,
    prepare::Files,
};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[path = "maiko-kit/macos_export.rs"]
mod macos_export;
#[path = "maiko-kit/macos_tools.rs"]
mod macos_tools;
#[path = "maiko-kit/tools.rs"]
mod tools;
#[path = "maiko-kit/web_export.rs"]
mod web_export;
const SR: &str = "ac690ddf3010bc3d2c875cb1b5e8da4f53a8d5b3";
/// Parallel build jobs: MAIKO_JOBS, or 2 so a shared machine stays responsive.
fn jobs() -> String {
    format!(
        "-j{}",
        env::var("MAIKO_JOBS")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(2)
    )
}
fn run(command: &mut Command) -> Result<Vec<u8>> {
    eprintln!("Running {command:?}");
    let result = command.stderr(Stdio::inherit()).output()?;
    if !result.status.success() {
        eprint!("{}", String::from_utf8_lossy(&result.stdout));
        return Err(format!("Command failed: {command:?}: {}", result.status).into());
    }
    Ok(result.stdout)
}
fn download(url: &str, path: &Path, expected: &str) -> Result<()> {
    if !path.exists() {
        let temporary = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        run(Command::new("curl")
            .args([
                "--fail",
                "--location",
                "--retry",
                "2",
                "--connect-timeout",
                "20",
                "--max-time",
                "300",
                "--speed-limit",
                "1024",
                "--speed-time",
                "30",
                "--output",
            ])
            .arg(temporary.path())
            .arg(url))?;
        if hash(&fs::read(temporary.path())?) != expected {
            return Err(format!("Checksum mismatch: {}", path.display()).into());
        }
        temporary.persist(path)?;
    }
    if hash(&fs::read(path)?) != expected {
        return Err(format!("Checksum mismatch: {}", path.display()).into());
    }
    Ok(())
}
/// The pinned WASI SDK folder, downloaded once for both browser toolchains.
fn wasi_sdk() -> Result<PathBuf> {
    let cache = Path::new(".cache/wasi-sdk");
    fs::create_dir_all(cache)?;
    let archive = cache.join("wasi-sdk.tar.gz");
    download(
        "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-29/wasi-sdk-29.0-x86_64-linux.tar.gz",
        &archive,
        "87d1d1a2879d139cdc624b968efad3d4a97b8078cdff95e63ac88ecafd1a0171",
    )?;
    let sdk = cache.join("wasi-sdk-29.0-x86_64-linux");
    if !sdk.exists() {
        run(Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(cache))?;
    }
    Ok(fs::canonicalize(sdk)?)
}
/// A file from the pinned SR checkout.
fn sr_file(path: &str) -> Result<Vec<u8>> {
    run(Command::new("git").args(["-C", ".cache/sr", "show", &format!("{SR}:{path}")]))
}
/// SR's licence header and its bundled udis86 licence.
fn sr_notices() -> Result<String> {
    let main = String::from_utf8(sr_file("SR/SR_main.c")?)?;
    let header = main.split("#include").next().ok_or("Missing SR licence")?;
    Ok(header.to_owned() + &String::from_utf8(sr_file("SR/udis86-1.6/LICENSE")?)?)
}
fn archive(repo: &Path, revision: &str, directory: &Path) -> Result<()> {
    fs::create_dir_all(directory)?;
    let bytes = run(Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["archive", revision]))?;
    let mut process = Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(directory)
        .stdin(Stdio::piped())
        .spawn()?;
    process
        .stdin
        .take()
        .ok_or("Missing tar stdin")?
        .write_all(&bytes)?;
    if !process.wait()?.success() {
        return Err("Cannot extract pinned source".into());
    }
    Ok(())
}
fn patch(directory: &Path, name: &str) -> Result<()> {
    let mut process = Command::new("patch")
        .args(["-p1", "-d"])
        .arg(directory)
        .stdin(Stdio::piped())
        .spawn()?;
    process
        .stdin
        .take()
        .ok_or("Missing patch stdin")?
        .write_all(&fs::read(name)?)?;
    if !process.wait()?.success() {
        return Err(format!("Cannot apply {name}").into());
    }
    Ok(())
}

/// The compilers every kit carries: SR and NASM, plus LLVM's LLD from the Mac toolchain.
fn compiler_tools(files: &mut Files) -> Result<()> {
    for tool in ["sr", "nasm"] {
        files.insert(
            format!("tools/{tool}.wasm"),
            fs::read(format!(".cache/client-toolchain/{tool}.wasm"))?,
        );
    }
    files.insert(
        "tools/lld.wasm".into(),
        read_limited(
            Path::new(".cache/client-macos-toolchain/ld64.wasm"),
            256 * 1024 * 1024,
        )?,
    );
    let mut notices = fs::read(".cache/client-toolchain/LICENSES.txt")?;
    notices.extend(b"\n\n");
    notices.extend(fs::read(".cache/client-macos-toolchain/LICENSES.txt")?);
    files.insert("tools/LICENSES.txt".into(), notices);
    Ok(())
}

fn export(
    target: Target,
    link: &Path,
    runtime: &Path,
    revision: &str,
    output: &Path,
) -> Result<()> {
    if matches!(target, Target::Macos | Target::Web) {
        return Err("Use export-macos or export-web for LLVM runtime kits".into());
    }
    if output.exists() {
        return Err("Output already exists".into());
    }
    let mut files = Files::new();
    compiler_tools(&mut files)?;
    let support = String::from_utf8(run(Command::new("git").args([
        "-C",
        ".cache/sr",
        "ls-tree",
        "-r",
        "--name-only",
        SR,
        "SR/x64-support",
    ]))?)?;
    for path in support
        .lines()
        .filter(|p| p.ends_with(".inc") || p.ends_with(".asm"))
    {
        let name = Path::new(path)
            .file_name()
            .ok_or("Invalid support name")?
            .to_string_lossy();
        files.insert(format!("support/{name}"), sr_file(path)?);
    }
    // Link inputs are start files, libraries and runtime objects. None is built from the game.
    for entry in fs::read_dir(link)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid link input name")?;
        if !path.is_file()
            || !(name.ends_with(".o")
                || name.ends_with(".obj")
                || name.ends_with(".a")
                || name.contains(".so"))
        {
            return Err(format!("Unexpected link input: {name}").into());
        }
        files.insert(
            format!("support/link/{name}"),
            read_limited(&path, 128 * 1024 * 1024)?,
        );
    }
    // This directory is deliberately curated. Never copy a build directory recursively.
    let mut package_files = Vec::new();
    for entry in fs::read_dir(runtime)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid runtime name")?;
        if !path.is_file()
            || !(maiko_patcher::kit::LAUNCHERS.contains(&name)
                || name.ends_with(".so")
                || name.contains(".so.")
                || name.ends_with(".txt"))
        {
            return Err(format!("Unexpected curated runtime file: {name}").into());
        }
        files.insert(
            format!("runtime/{name}"),
            read_limited(&path, 128 * 1024 * 1024)?,
        );
        package_files.push(name.to_owned());
    }
    write_kit(target, revision, files, package_files, output)
}

/// Add the manifest, repeat the consumer validation, and write the kit without overwriting.
fn write_kit(
    target: Target,
    revision: &str,
    mut files: Files,
    mut package_files: Vec<String>,
    output: &Path,
) -> Result<()> {
    package_files.sort();
    let manifest = Manifest {
        format: FORMAT,
        target,
        revision: revision.into(),
        files: files.iter().map(|(n, b)| (n.clone(), hash(b))).collect(),
        package_files,
    };
    files.insert(
        "manifest.json".into(),
        serde_json::to_vec_pretty(&manifest)?,
    );
    let bytes = zip(&files, None)?;
    Kit::load(&bytes, target)?;
    write_new(output, &bytes)?;
    println!("{}  {}", hash(&bytes), output.display());
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)?;
    Ok(())
}

fn web_tools(kit: &Path, output: &Path, target: Target) -> Result<()> {
    let kit = Kit::load(&read_limited(kit, MAX_KIT_FILE)?, target)?;
    fs::create_dir_all(output)?;
    write_new(
        &output.join("dlang.js"),
        kit.files
            .get("tools/dlang.js")
            .ok_or("Missing D compiler driver")?,
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("tools") if args.len() == 2 => tools::build(),
        Some("tools-macos") if args.len() == 2 => macos_tools::build(),
        Some("tools-web-helpers") if args.len() == 2 => web_export::helpers().map(|_| ()),
        Some("web-tools") if matches!(args.len(), 4 | 5) => web_tools(Path::new(&args[2]), Path::new(&args[3]), Target::parse(args.get(4).map(String::as_str).unwrap_or("macos"))?),
        Some("export-macos") if args.len() == 6 => macos_export::export(Path::new(&args[2]), Path::new(&args[3]), &args[4], Path::new(&args[5])),
        Some("export-web") if args.len() == 5 => web_export::export(Path::new(&args[2]), &args[3], Path::new(&args[4])),
        Some("export") if args.len() == 7 => export(Target::parse(&args[2])?, Path::new(&args[3]), Path::new(&args[4]), &args[5], Path::new(&args[6])),
        _ => Err("Usage: maiko-kit tools | tools-macos | tools-web-helpers | web-tools KIT DIST_DIRECTORY [macos|web] | export linux|windows LINK_INPUTS CURATED_RUNTIME REVISION OUTPUT.zip | export-macos CHECKED_BUILD CURATED_RUNTIME REVISION OUTPUT.zip | export-web MACOS_KIT REVISION OUTPUT.zip".into()),
    }
}
