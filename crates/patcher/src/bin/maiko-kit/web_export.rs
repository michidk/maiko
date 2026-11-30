//! Build a game-free web kit. This command has no game input argument.
use super::{Result, run};
use maiko_patcher::{
    kit::{Kit, MAX_KIT_FILE, Target},
    native::read_limited,
    prepare::Files,
    web::HELPERS,
};
use std::{fs, path::Path, process::Command};

pub(super) fn export(mac_kit: &Path, revision: &str, output: &Path) -> Result<()> {
    if output.exists() {
        return Err("Output already exists".into());
    }
    let compiler = Path::new(".cache/llvm-box-19.1.0.wasm");
    super::download(
        "https://github.com/breeze833/clang-wasi/releases/download/v19.1.0-build1/llvm-box.wasm",
        compiler,
        "e7114f7aeb9d2a0ce10b66bf59dafb248771f40591b3f80225299632bdc15426",
    )?;
    let mac = Kit::load(&read_limited(mac_kit, MAX_KIT_FILE)?, Target::Macos)?;
    let mut files: Files = mac
        .files
        .into_iter()
        .filter(|(name, _)| {
            matches!(
                name.as_str(),
                "tools/sr-llasm.wasm"
                    | "tools/dmd.wasm"
                    | "tools/dlang.js"
                    | "tools/llasm.d"
                    | "tools/LICENSES.txt"
            ) || name.starts_with("support/llasm/")
        })
        .collect();
    files.insert(
        "tools/llvm.wasm".into(),
        read_limited(compiler, 128 * 1024 * 1024)?,
    );
    let metadata: serde_json::Value = serde_json::from_slice(&run(Command::new("cargo").args([
        "metadata",
        "--locked",
        "--no-deps",
        "--format-version=1",
    ]))?)?;
    run(Command::new("cargo").args([
        "build",
        "--locked",
        "--release",
        "-p",
        "maiko-host",
        "--features",
        "llasm",
        "--target",
        "wasm32-unknown-unknown",
    ]))?;
    let target = Path::new(
        metadata["target_directory"]
            .as_str()
            .ok_or("Missing Cargo target directory")?,
    );
    files.insert(
        "support/link/host.a".into(),
        read_limited(
            &target.join("wasm32-unknown-unknown/release/libmaiko_host.a"),
            256 * 1024 * 1024,
        )?,
    );
    // Bindgen needs its descriptors and allocation helpers, while exporting Rust's
    // internal WasmDescribe implementations keeps compile-time-only imports alive.
    let sdk = super::wasi_sdk()?;
    let symbols = String::from_utf8(run(Command::new(sdk.join("bin/llvm-nm"))
        .args(["--defined-only", "--extern-only"])
        .arg(target.join("wasm32-unknown-unknown/release/libmaiko_host.a")))?)?;
    let exports: std::collections::BTreeSet<_> = symbols
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .filter(|name| name.starts_with("__wbindgen_") || name.starts_with("__externref_"))
        .collect();
    files.insert(
        "support/link/exports.txt".into(),
        exports
            .into_iter()
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes(),
    );

    files.extend(helpers()?);
    let mut notices = fs::read("LICENSE")?;
    notices.extend(
        files
            .get("tools/LICENSES.txt")
            .ok_or("Missing compiler notices")?,
    );
    notices.extend(b"\nLLVM-box v19.1.0-build1, breeze833/clang-wasi, LLVM 19.1.0, Apache-2.0 WITH LLVM-exception.\nhttps://github.com/breeze833/clang-wasi/releases/tag/v19.1.0-build1\n");
    notices.extend(run(Command::new("python3").args([
        "-c",
        "from tools.rust_licenses import notices; print(notices('wasm32-unknown-unknown'))",
    ]))?);
    files.insert("runtime/LICENSES.txt".into(), notices);
    super::write_kit(
        Target::Web,
        revision,
        files,
        vec!["LICENSES.txt".into()],
        output,
    )
}

/// Cached instruction helpers are game-free and checked against their pinned inputs.
pub(super) fn helpers() -> Result<Files> {
    use maiko_patcher::image::hash;
    let cache = Path::new(".cache/client-web-helpers");
    let source = format!(
        "{}:{}:1",
        super::SR,
        hash(&fs::read("patches/sr-llasm.patch")?)
    );
    if let Ok(bytes) = fs::read(cache.join("manifest.json"))
        && let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && manifest["source"].as_str() == Some(&source)
    {
        let mut files = Files::new();
        for name in HELPERS {
            let name = format!("{name}.o");
            if let Ok(bytes) = fs::read(cache.join(&name))
                && manifest["files"][&name].as_str() == Some(&hash(&bytes))
            {
                files.insert(format!("support/link/{name}"), bytes);
            }
        }
        if files.len() == HELPERS.len() {
            return Ok(files);
        }
    }
    let mut files = Files::new();
    let scratch = tempfile::tempdir_in(".cache")?;
    super::archive(Path::new(".cache/sr"), super::SR, scratch.path())?;
    run(Command::new("git")
        .args(["init", "-q"])
        .current_dir(scratch.path()))?;
    run(Command::new("git")
        .args(["apply", "--include=SR/llasm-support/*"])
        .arg(fs::canonicalize("patches/sr-llasm.patch")?)
        .current_dir(scratch.path()))?;
    let sdk = super::wasi_sdk()?;
    for name in HELPERS {
        let object = scratch.path().join(format!("{name}.o"));
        let mut command = Command::new(sdk.join("bin/clang++"));
        command
            .args([
                "--target=wasm32-unknown-unknown",
                "-x",
                "c++",
                "-std=c++11",
                "-O2",
                "-fno-exceptions",
                "-isystem",
            ])
            .arg(sdk.join("share/wasi-sysroot/include/wasm32-wasip1"))
            .arg("-I")
            .arg(scratch.path().join("SR/llasm-support"));
        // The WebAssembly C ABI passes float unions by pointer; Rust supplies the by-value wrappers.
        for helper in [
            "fadd", "fcom", "fcomp", "fdiv", "fdivr", "fld", "fmul", "fsub", "fsubr",
        ] {
            command.arg(format!("-Dx87_{helper}_float=x87_{helper}_float_indirect"));
        }
        command
            .arg("-c")
            .arg(scratch.path().join(format!("SR/llasm-support/{name}.c")))
            .arg("-o")
            .arg(&object);
        run(&mut command)?;
        files.insert(format!("support/link/{name}.o"), fs::read(object)?);
    }

    fs::create_dir_all(cache)?;
    let mut hashes = std::collections::BTreeMap::new();
    for (name, bytes) in &files {
        let name = name
            .strip_prefix("support/link/")
            .ok_or("Invalid helper path")?;
        fs::write(cache.join(name), bytes)?;
        hashes.insert(name, hash(bytes));
    }
    fs::write(
        cache.join("manifest.json"),
        serde_json::to_vec(&serde_json::json!({"source":source,"files":hashes}))?,
    )?;
    Ok(files)
}
