//! Exercise the SR LLVM backend on Linux and cross-link both Darwin targets.
use super::*;

const MAC_IMAGE: &str = "redguard-recomp-macos:bookworm";
const PATCHES: [&str; 2] = ["sr-x64.patch", "sr-llasm.patch"];
const SDK: &str = "MacOSX11.3.sdk.tar.xz";
const SDK_HASH: &str = "9adc1373d3879e1973d28ad9f17c9051b02931674a3ec2a2498128989ece2cb1";
const SDK_URL: &str =
    "https://github.com/joseluisq/macosx-sdks/releases/download/11.3/MacOSX11.3.sdk.tar.xz";

#[derive(clap::Args, Default)]
pub(super) struct Options {
    /// Retain the bounded container for follow-up compilation.
    #[arg(long)]
    pub(super) keep_container: bool,
    #[arg(long)]
    pub(super) reuse_toolchain: bool,
    /// Build game-free kit inputs.
    #[arg(long)]
    pub(super) kit: bool,
    /// Cross-link the emitted LLasm translation for both Macs.
    #[arg(long)]
    pub(super) translation: Option<PathBuf>,
}

fn source_manifest(root: &Path) -> Result<Value> {
    let mut files = vec!["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"];
    let patches = PATCHES.map(|name| format!("patches/{name}"));
    files.extend(patches.iter().map(String::as_str));
    manifest(
        root,
        &[
            "platforms",
            "tests",
            "crates/xtask",
            "crates/runtime",
            "crates/launcher",
            "metadata/llasm",
        ],
        &files,
        |p| {
            p.file_name().is_some_and(|s| s == "Dockerfile")
                || matches!(
                    p.extension().and_then(|s| s.to_str()),
                    Some(
                        "c" | "cpp"
                            | "h"
                            | "sh"
                            | "asm"
                            | "inc"
                            | "cmd"
                            | "command"
                            | "rs"
                            | "toml"
                            | "sci"
                            | "json"
                            | "md"
                            | "tsv"
                    )
                )
        },
    )
}

fn verify_source_manifest(root: &Path, expected: &Value) -> Result<()> {
    ensure!(
        source_manifest(root)? == *expected,
        "Source inputs changed during the build, rerun from stable inputs"
    );
    Ok(())
}

fn translation_manifest(dir: &Path) -> Result<Value> {
    let mut map = json!({});
    for entry in dir.read_dir()? {
        let path = entry?.path();
        if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("llasm" | "llinc")
        ) {
            map[path
                .file_name()
                .unwrap()
                .to_str()
                .context("translation file name")?] = json!(digest(&path)?);
        }
    }
    ensure!(map["rgfx.llasm"].is_string(), "missing rgfx.llasm");
    Ok(map)
}

fn stage_rust(container: &Container, game: bool) -> Result<Value> {
    let mut reports = json!({});
    let directory = target_dir()?;
    for (name, target) in [
        ("linux", LINUX),
        ("linux-arm64", ARM_LINUX),
        ("x86_64", INTEL_MAC),
        ("arm64", ARM_MAC),
    ] {
        let destination = directory.join(target).join("release");
        fs::create_dir_all(&destination)?;
        let archive = destination.join("libmaiko_llasm_fixture.a");
        checked(
            Command::new("rustc")
                .args([
                    "--crate-type",
                    "staticlib",
                    "--edition",
                    "2024",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "panic=abort",
                    "--target",
                    target,
                    "crates/runtime/rust/llasm.rs",
                    "-o",
                ])
                .arg(&archive),
        )?;
        container.copy_in(&archive, &format!("/results/libmaiko-llasm-{name}.a"))?;
        reports[name] = json!({"target":target,"helper_sha256":digest(&archive)?});
        if target.ends_with("apple-darwin") {
            for component in ["runtime", "host", "launcher"] {
                if !game && component != "runtime" {
                    continue;
                }
                let (archive, report) = runtime(target, component, component == "host")?;
                container.copy_in(&archive, &format!("/results/libmaiko-{component}-{name}.a"))?;
                reports[name][component] = report;
            }
        }
    }
    Ok(reports)
}

fn compile(
    container: &Container,
    opts: &Options,
    output: &Path,
    report: &mut Value,
    sdk: &Path,
) -> Result<()> {
    checked(Command::new("docker").args([
        "exec",
        &container.name,
        "mkdir",
        "-p",
        "/results",
        "/game",
        "/work/metadata",
    ]))?;
    report["rust_archives"] = stage_rust(container, opts.translation.is_some() || opts.kit)?;
    if let Some(dir) = &opts.translation {
        for name in report["translation_sha256"]
            .as_object()
            .context("translation manifest")?
            .keys()
        {
            container.copy_in(&dir.join(name), &format!("/game/{name}"))?;
        }
    }
    let archive = sdk.with_file_name("sr-backend.tar");
    checked(
        Command::new("git")
            .args([
                "-C",
                ".cache/sr",
                "archive",
                crate::SR_COMMIT,
                "SR",
                "llasm",
            ])
            .stdout(File::create(&archive)?),
    )?;
    container.copy_in(&archive, "/work/sr.tar")?;
    report["sr_source_archive_sha256"] = json!(digest(&archive)?);
    container.copy_in(sdk, &format!("/work/{SDK}"))?;
    for (src, dst) in [
        ("platforms", "platforms"),
        ("tests", "tests"),
        ("crates/runtime", "runtime"),
        ("metadata/llasm", "metadata/llasm"),
    ] {
        container.copy_in(Path::new(src), &format!("/work/{dst}"))?;
    }
    for patch in PATCHES {
        container.copy_in(&Path::new("patches").join(patch), &format!("/work/{patch}"))?;
    }
    let mut cmd = Command::new("docker");
    cmd.arg("exec");
    if opts.kit {
        cmd.args(["--env", "MAIKO_KIT=1"]);
    }
    let timeout = if opts.translation.is_some() {
        "1200"
    } else {
        "900"
    };
    logged(
        cmd.args([
            &container.name,
            "timeout",
            timeout,
            "sh",
            "/work/platforms/macos/check_backend.sh",
        ]),
        &output.join("build-test.log"),
    )
}

fn execute(opts: &Options, output: &Path, report: &mut Value) -> Result<()> {
    let cache = Path::new(".cache/macos");
    fs::create_dir_all(cache)?;
    kits::sources()?;
    let sdk = cache.join(SDK);
    download(SDK_URL, &sdk, Some(SDK_HASH))?;
    report["downloads_sha256"] = json!({(SDK):SDK_HASH});
    for patch in PATCHES {
        report["patch_sha256"][patch] = json!(digest(&Path::new("patches").join(patch))?);
    }
    if !opts.reuse_toolchain {
        build_image(MAC_IMAGE, "macos", &output.join("toolchain-build.log"))?;
    }
    report["toolchain_image_reused"] = json!(opts.reuse_toolchain);
    report["toolchain_image"] = json!(image_id(MAC_IMAGE)?);
    let game = opts.translation.is_some();
    let seconds = if game || opts.kit || opts.keep_container {
        3600
    } else {
        900
    };
    let mut container = Container::start(
        "macos",
        MAC_IMAGE,
        if game { "6g" } else { "3g" },
        seconds,
        &[],
    )?;
    if opts.keep_container {
        container.keep = true;
        report["development_container"] = json!(container.name);
    }
    let result = compile(&container, opts, output, report, &sdk);
    // Keep diagnostic files even when compilation failed.
    let exported = container.copy_out("/results/.", output);
    result?;
    exported?;
    verify_source_manifest(Path::new(""), &report["source_sha256"])?;
    report["linux_translated_fixture_verified"] = json!(true);
    report["linux_arm64_emulated_fixture_verified"] = json!(true);
    report["darwin_rust_runtime_cross_linked"] = json!(true);
    report["status"] = if let Some(dir) = &opts.translation {
        ensure!(
            translation_manifest(dir)? == report["translation_sha256"],
            "Translation changed during the build"
        );
        report["macos_game_built"] = json!(true);
        json!("synthetic_execution_and_macos_game_cross_link_passed")
    } else if opts.kit {
        json!("synthetic_execution_and_macos_kit_inputs_built")
    } else {
        json!("synthetic_linux_execution_and_macos_cross_link_passed")
    };
    Ok(())
}

pub(super) fn build(opts: &Options) -> Result<PathBuf> {
    let mut report = json!({
        "status":"started","sr_commit":crate::SR_COMMIT,"macos_runtime_verified":false,
        "macos_game_built":false,"full_game_verified":false,
        "source_control":"Working-tree inputs identified by source manifest",
        "source_sha256":source_manifest(Path::new(""))?,
        "llasm_flags":["-m64","-inline-idiv","-pic","-ptrofs","-O"],
        "llvm_driver":"opt -O3 then llc -O=3 -filetype=obj --relocation-model=pic, with target-specific -mtriple"
    });
    if let Some(dir) = &opts.translation {
        let free = capture(Command::new("df").args(["-B1", "--output=avail", "."]))?;
        ensure!(
            free.lines()
                .last()
                .context("free disk space")?
                .trim()
                .parse::<u64>()?
                >= 60_000_000_000,
            "Less than 60 GB free, clean disposable output before building"
        );
        let original: Value = serde_json::from_slice(&fs::read(dir.join("report.json"))?)?;
        ensure!(
            original["status"] == "llasm_emitted_not_runtime_verified",
            "requires successfully emitted LLasm output"
        );
        report["translation_image_sha256"] = original["image"]["sha256"].clone();
        report["translation_sha256"] = translation_manifest(dir)?;
        report["game_llvm_driver"] = json!(
            "opt -O2 then llc -O=2 -filetype=obj --relocation-model=pic, with target-specific -mtriple"
        );
    }
    let stamp = capture(Command::new("date").args(["-u", "+%Y%m%dT%H%M%S%6NZ"]))?;
    let output = Path::new("artifacts").join(format!("{stamp}-macos-backend"));
    fs::create_dir_all(&output)?;
    save(
        &output.join("source-manifest.json"),
        &report["source_sha256"],
    )?;
    let start = Instant::now();
    let result = execute(opts, &output, &mut report);
    if let Err(e) = &result {
        report["status"] = json!("failed");
        report["error"] = json!(format!("{e:#}"));
    }
    report["elapsed_seconds"] = json!(start.elapsed().as_secs_f64());
    report["artifact_sha256"] = manifest(&output, &[""], &[], |_| true)?;
    save(&output.join("report.json"), &report)?;
    println!("{}", output.display());
    result?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_and_added_sources_are_rejected_but_build_output_is_ignored() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for path in [
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "platforms/macos/test.c",
            "tests/test.c",
            "crates/runtime/test.h",
            "crates/xtask/src/build/macos.rs",
            "crates/xtask/src/build/runtime.rs",
            "crates/launcher/lib.rs",
            "metadata/llasm/input.sci",
            "patches/sr-x64.patch",
            "patches/sr-llasm.patch",
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, "original input\n")?;
        }
        let expected = source_manifest(root)?;
        verify_source_manifest(root, &expected)?;
        let source = root.join("platforms/macos/test.c");
        fs::write(&source, "changed input\n")?;
        assert!(
            verify_source_manifest(root, &expected)
                .unwrap_err()
                .to_string()
                .contains("Source inputs changed")
        );
        fs::write(source, "original input\n")?;
        let added = root.join("crates/runtime/new.h");
        fs::write(&added, "new input\n")?;
        assert!(
            verify_source_manifest(root, &expected)
                .unwrap_err()
                .to_string()
                .contains("Source inputs changed")
        );
        fs::remove_file(added)?;
        fs::create_dir(root.join("platforms/macos/generated"))?;
        fs::write(
            root.join("platforms/macos/generated/test.o"),
            "not a build input",
        )?;
        verify_source_manifest(root, &expected)
    }
}
