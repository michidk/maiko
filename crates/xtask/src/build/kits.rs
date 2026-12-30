use super::*;
use std::io::Read;
use zip::ZipArchive;

const RELEASE: &str = "https://github.com/michidk/maiko/releases/latest/download";
fn asset(platform: &str) -> String {
    format!("maiko-runtime-kit-{platform}.zip")
}

/// Keep the upstream checkout pinned even when creating a kit without an owned game.
pub fn sources() -> Result<()> {
    if !Path::new(".cache/sr").exists() {
        checked(Command::new("git").args([
            "clone",
            "--no-checkout",
            "https://github.com/M-HT/SR.git",
            ".cache/sr",
        ]))?;
        checked(Command::new("git").args([
            "-C",
            ".cache/sr",
            "checkout",
            "--detach",
            crate::SR_COMMIT,
        ]))?;
    }
    Ok(())
}
pub(super) fn link_inputs(platform: &str, output: &Path) -> Result<()> {
    ensure!(!output.exists(), "--output must not exist");
    let spec = Desktop::load(platform)?;
    let target = spec.triple;
    let host = runtime(target, "host", false)?.0;
    let launcher = runtime(target, "launcher", false)?.0;
    let container = Container::start("link", spec.image, spec.memory, 1800, &[])?;
    container.copy_in(&host, "/work/libmaiko_host.a")?;
    container.copy_in(&launcher, "/work/libmaiko_launcher.a")?;
    let scratch = tempfile::tempdir()?;
    let main = scratch.path().join("launcher_main.c");
    fs::write(
        &main,
        "int maiko_launcher_main(void);\nint main(void) { return maiko_launcher_main(); }\n",
    )?;
    container.copy_in(&main, "/work/launcher_main.c")?;
    container.copy_in(
        &Path::new("platforms").join(platform).join("link_inputs.sh"),
        "/work/link_inputs.sh",
    )?;
    let mut cmd = Command::new("docker");
    cmd.args([
        "exec",
        "-e",
        concat!("MAIKO_VERSION=", env!("CARGO_PKG_VERSION")),
        &container.name,
        "timeout",
        "1200",
        "sh",
        "/work/link_inputs.sh",
    ]);
    if target == WINDOWS {
        for lib in crate_import_libraries()? {
            container.copy_in(&lib, "/work/")?;
        }
        container.copy_in(Path::new("platforms/windows/maiko.ico"), "/work/maiko.ico")?;
        cmd.args(CRATE_IMPORT_LIBRARIES);
    }
    checked(&mut cmd)?;
    fs::create_dir_all(output)?;
    container.copy_out("/out/.", output)
}

fn seed(scratch: &Path, platform: &str) -> Result<ZipArchive<File>> {
    let sums = scratch.join("SHA256SUMS");
    download(&format!("{RELEASE}/SHA256SUMS"), &sums, None)?;
    let name = asset(platform);
    let list = fs::read_to_string(sums)?;
    let expected = list
        .lines()
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let hash = words.next()?;
            (words.next()?.trim_start_matches('*') == name).then_some(hash)
        })
        .with_context(|| format!("no release checksum for {name}"))?;
    let path = scratch.join(&name);
    download(&format!("{RELEASE}/{name}"), &path, Some(expected))?;
    Ok(ZipArchive::new(File::open(path)?)?)
}

fn refresh_notices(seed: &mut ZipArchive<File>, target: &str, dest: &Path) -> Result<()> {
    let mut old = String::new();
    seed.by_name("runtime/LICENSES.txt")?
        .read_to_string(&mut old)?;
    let prefix = old.split("\n===== Rust standard library").next().unwrap();
    // The v1.0.2 Mac seed still carries SDL notices.
    let sdl = regex::Regex::new(r"^===== SDL(_mixer)? [0-9.]+ =====$")?;
    let mut skip = false;
    let mut result = String::new();
    for line in prefix.lines() {
        if line.starts_with("===== ") {
            skip = sdl.is_match(line);
        }
        if !skip {
            result.push_str(line);
            result.push('\n');
        }
    }
    let sysroot = capture(Command::new("rustc").args(["--print", "sysroot"]))?;
    let library =
        fs::read_to_string(Path::new(&sysroot).join("share/doc/rust/COPYRIGHT-library.html"))?;
    fs::write(
        dest.join("LICENSES.txt"),
        format!(
            "{}\n\n===== Rust standard library and bundled dependencies =====\n{library}\n\n{}\n",
            result.trim_end_matches('\n'),
            licenses::notices(target)?
        ),
    )?;
    Ok(())
}

fn native_runtime(scratch: &Path, platform: &str, built: &Path, dest: &Path) -> Result<()> {
    fs::create_dir(dest)?;
    let mut seed = seed(scratch, platform)?;
    for index in 0..seed.len() {
        let mut file = seed.by_index(index)?;
        if file.is_dir() || !file.name()?.starts_with("runtime/") {
            continue;
        }
        let path = file.enclosed_name().context("unsafe release kit path")?;
        let leaf = path.strip_prefix("runtime")?;
        ensure!(
            leaf.components().count() == 1,
            "unexpected runtime directory"
        );
        // Older seeds include obsolete launcher names, SDL and the pthread DLL.
        if matches!(
            leaf.to_str(),
            Some(
                "LICENSES.txt"
                    | "README.txt"
                    | "maiko.exe"
                    | "maiko-launcher.exe"
                    | "launcher.exe"
                    | "libwinpthread-1.dll"
                    | "SDL-BUILD.txt"
                    | "maiko"
            )
        ) {
            continue;
        }
        std::io::copy(&mut file, &mut File::create(dest.join(leaf))?)?;
    }
    let platform = super::platform(platform)?;
    refresh_notices(&mut seed, platform.triple, dest)?;
    fs::copy(
        Path::new("platforms")
            .join(platform.name)
            .join("README.txt"),
        dest.join("README.txt"),
    )?;
    let launcher = platform
        .desktop
        .as_ref()
        .context("Expected a native desktop target")?
        .launcher;
    fs::copy(built.join(launcher), dest.join(launcher))?;
    Ok(())
}

fn selected_platforms(target: Option<&str>) -> Vec<&'static Platform> {
    PLATFORMS
        .iter()
        .filter(|platform| {
            target.is_none_or(|target| {
                platform.name == target || (target == "macos" && platform.name == "web")
            })
        })
        .collect()
}

pub(super) fn build(
    output: &Path,
    target: Option<&str>,
    exe: Option<&Path>,
    wasmtime: &Path,
) -> Result<()> {
    let platforms = selected_platforms(target);
    ensure!(!output.exists(), "--output must not exist");
    if exe.is_some() {
        checked(Command::new(wasmtime).arg("--version"))?;
    }
    let revision = capture(Command::new("git").args(["rev-parse", "--short=12", "HEAD"]))?;
    fs::create_dir_all(".cache")?;
    let temp = tempfile::Builder::new()
        .prefix("kit-build-")
        .tempdir_in(".cache")?;
    let scratch = temp.path();
    sources()?;
    let mut targets = vec![WEB];
    if platforms.iter().any(|platform| platform.name == "windows") {
        targets.push(WINDOWS);
    }
    if platforms.iter().any(|platform| platform.name == "macos") {
        targets.extend([ARM_LINUX, ARM_MAC, INTEL_MAC]);
    }
    checked(Command::new("rustup").args(["target", "add"]).args(targets))?;
    checked(Command::new("cargo").args([
        "build",
        "--locked",
        "--release",
        "-p",
        "maiko-patcher",
        "--bin",
        "maiko-kit",
        "--bin",
        "maiko-builder",
    ]))?;
    checked(Command::new("cargo").args(["fetch", "--locked"]))?;
    let tool = target_dir()?.join("release/maiko-kit");
    for (path, action) in [
        (".cache/client-toolchain/sr.wasm", "tools"),
        (".cache/client-macos-toolchain/ld64.wasm", "tools-macos"),
    ] {
        if action == "tools" && !platforms.iter().any(|platform| platform.desktop.is_some()) {
            continue;
        }
        if !Path::new(path).exists() {
            checked(Command::new(&tool).arg(action))?;
        }
    }
    fs::create_dir_all(output)?;
    for platform in platforms
        .iter()
        .filter(|platform| platform.desktop.is_some())
    {
        let platform = platform.name;
        let inputs = scratch.join(format!("inputs-{platform}"));
        link_inputs(platform, &inputs)?;
        let runtime = scratch.join(format!("runtime-{platform}"));
        native_runtime(scratch, platform, &inputs.join("runtime"), &runtime)?;
        checked(
            Command::new(&tool)
                .args(["export", platform])
                .arg(inputs.join("link"))
                .arg(runtime)
                .arg(&revision)
                .arg(output.join(asset(platform))),
        )?;
    }
    if platforms.iter().any(|platform| platform.name == "macos") {
        let backend = macos::build(&macos::Options {
            kit: true,
            ..Default::default()
        })?;
        let runtime = backend.join("runtime");
        refresh_notices(
            &mut seed(scratch, "macos")?,
            super::platform("macos")?.triple,
            &runtime,
        )?;
        let mac = output.join(asset("macos"));
        checked(
            Command::new(&tool)
                .arg("export-macos")
                .arg(&backend)
                .arg(runtime)
                .arg(&revision)
                .arg(&mac),
        )?;
        fs::remove_dir_all(backend)?;
        checked(
            Command::new(&tool)
                .arg("export-web")
                .arg(mac)
                .arg(revision)
                .arg(output.join(asset("web"))),
        )?;
    }
    if let Some(exe) = exe {
        verify(&tool, output, exe, wasmtime, scratch, &platforms)?;
    }
    let mut sums = String::new();
    for platform in &platforms {
        let name = asset(platform.name);
        sums.push_str(&format!("{}  {name}\n", digest(&output.join(&name))?));
    }
    fs::write(output.join("SHA256SUMS"), &sums)?;
    print!("{sums}");
    Ok(())
}

fn verify(
    tool: &Path,
    output: &Path,
    exe: &Path,
    wasmtime: &Path,
    scratch: &Path,
    platforms: &[&Platform],
) -> Result<()> {
    checked(Command::new("cargo").args([
        "build",
        "--locked",
        "--release",
        "-p",
        "maiko-patcher",
        "--lib",
        "--target",
        WEB,
    ]))?;
    let pkg = scratch.join("pkg");
    checked(
        Command::new("wasm-bindgen")
            .args(["--target", "web", "--out-dir"])
            .arg(&pkg)
            .arg(target_dir()?.join(WEB).join("release/maiko_patcher.wasm")),
    )?;
    for platform in platforms {
        let target = platform.name;
        let kit = output.join(asset(target));
        let work = scratch.join(format!("worker-{target}"));
        fs::create_dir(&work)?;
        for name in ["worker.js", "wasi.js", "builder.js"] {
            fs::copy(Path::new("web").join(name), work.join(name))?;
        }
        checked(Command::new("cp").arg("-R").arg(&pkg).arg(work.join("pkg")))?;
        if platform.desktop.is_none() {
            checked(
                Command::new(tool)
                    .arg("web-tools")
                    .arg(&kit)
                    .arg(&work)
                    .arg(target),
            )?;
        }
        let suffix = if target == "web" { "" } else { ".zip" };
        checked(
            Command::new("bun")
                .arg("tools/browser_build.mjs")
                .arg(work)
                .arg(target)
                .arg(&kit)
                .arg(exe)
                .arg(scratch.join(format!("browser-{target}{suffix}"))),
        )?;
        if platform.desktop.is_some() {
            checked(
                Command::new(tool.with_file_name("maiko-builder"))
                    .args(["build", "--input"])
                    .arg(exe)
                    .args(["--target", target, "--kit"])
                    .arg(&kit)
                    .arg("--wasmtime")
                    .arg(wasmtime)
                    .arg("--output")
                    .arg(scratch.join(format!("cli-{target}.zip"))),
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn platform_groups_partition_all_release_kits() {
        let names = |target| {
            selected_platforms(target)
                .iter()
                .map(|platform| platform.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(Some("linux")), ["linux"]);
        assert_eq!(names(Some("windows")), ["windows"]);
        assert_eq!(names(Some("macos")), ["macos", "web"]);
        let grouped: Vec<_> = ["linux", "windows", "macos"]
            .into_iter()
            .flat_map(|target| names(Some(target)))
            .collect();
        assert_eq!(grouped, names(None));
    }

    #[test]
    fn every_patcher_target_has_exactly_one_kit_platform() {
        use maiko_patcher::kit::Target;
        let targets: Vec<_> = PLATFORMS
            .iter()
            .map(|p| Target::parse(p.name).unwrap())
            .collect();
        for target in [Target::Linux, Target::Windows, Target::Macos, Target::Web] {
            assert_eq!(targets.iter().filter(|t| **t == target).count(), 1);
        }
    }
    #[test]
    fn release_seed_must_match_its_own_checksum() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let name = asset("linux");
        let archive = root.join(&name);
        let mut writer = ZipWriter::new(File::create(&archive)?);
        writer.start_file("runtime/LICENSES.txt", SimpleFileOptions::default())?;
        writer.write_all(b"fixture")?;
        writer.finish()?;
        let sums = root.join("SHA256SUMS");
        let hash = digest(&archive)?;
        fs::write(&sums, format!("{hash}  {}\n", asset("windows")))?;
        assert!(seed(root, "linux").is_err());
        fs::write(&sums, format!("{hash} *{name}\n"))?;
        assert_eq!(seed(root, "linux")?.len(), 1);
        fs::write(&archive, b"changed")?;
        assert!(
            seed(root, "linux")
                .unwrap_err()
                .to_string()
                .contains("checksum mismatch")
        );
        Ok(())
    }
}
