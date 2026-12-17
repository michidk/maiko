use super::*;

pub const CRATE_IMPORT_LIBRARIES: &[&str] = &[
    "windows.0.52.0",
    "winapi_ntdll",
    "winapi_advapi32",
    "winapi_credui",
    "winapi_kernel32",
    "winapi_secur32",
];

pub fn crate_import_libraries() -> Result<Vec<PathBuf>> {
    let meta = metadata(&["--filter-platform", WINDOWS])?;
    let folders: Vec<_> = meta["packages"]
        .as_array()
        .context("missing packages")?
        .iter()
        .filter(|pkg| {
            matches!(
                pkg["name"].as_str(),
                Some("windows_x86_64_gnu" | "winapi-x86_64-pc-windows-gnu")
            )
        })
        .filter_map(|pkg| {
            Some(
                Path::new(pkg["manifest_path"].as_str()?)
                    .parent()?
                    .join("lib"),
            )
        })
        .collect();
    CRATE_IMPORT_LIBRARIES
        .iter()
        .map(|name| {
            folders
                .iter()
                .map(|folder| folder.join(format!("lib{name}.a")))
                .find(|p| p.is_file())
                .with_context(|| format!("missing import library {name} in locked crates"))
        })
        .collect()
}
fn cross_tools(cmd: &mut Command) -> Result<()> {
    let path = env::var_os("PATH").unwrap_or_default();
    let tools = ["x86_64-w64-mingw32-dlltool", "x86_64-w64-mingw32-as"];
    if tools
        .iter()
        .all(|tool| env::split_paths(&path).any(|p| p.join(tool).is_file()))
    {
        return Ok(());
    }
    let bin = env::current_dir()?.join(".cache/toolchain/bin");
    fs::create_dir_all(&bin)?;
    if tools.iter().any(|tool| !bin.join(tool).exists()) {
        ensure_tool_image()?;
        let container = Container::start("rust-tools", IMAGE, "512m", 120, &[])?;
        for tool in tools {
            container.copy_out(&format!("/usr/bin/{tool}"), &bin.join(tool))?;
        }
    }
    cmd.env(
        "PATH",
        env::join_paths(std::iter::once(bin).chain(env::split_paths(&path)))?,
    );
    Ok(())
}

pub fn runtime(target: &str, component: &str, llasm: bool) -> Result<(PathBuf, Value)> {
    ensure!(
        matches!(component, "runtime" | "host" | "glide" | "launcher"),
        "unknown component {component}"
    );
    ensure!(
        matches!(target, LINUX | WINDOWS | ARM_MAC | INTEL_MAC),
        "unsupported target {target}"
    );
    let mut cargo = Command::new("cargo");
    if target == WINDOWS {
        cross_tools(&mut cargo)?
    }
    // Avoid embedding local home and workspace paths in panic messages.
    let home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|p| p.join(".cargo")))
        .context("Cargo home")?;
    let flags = env::var("RUSTFLAGS").unwrap_or_default();
    cargo.env(
        "RUSTFLAGS",
        format!(
            "{flags} --remap-path-prefix={}=/cargo --remap-path-prefix={}=/maiko",
            home.display(),
            env::current_dir()?.display()
        ),
    );
    cargo.args([
        "build",
        "--locked",
        "--profile",
        "runtime",
        "--target",
        target,
        "-p",
        &format!("maiko-{component}"),
    ]);
    let mut tag = target.to_owned();
    if component != "runtime" {
        tag.push_str(&format!("-{component}"));
    }
    if component == "launcher" {
        cargo.arg("--lib");
    }
    if llasm {
        let feature = if component == "host" {
            "llasm-entry"
        } else {
            "llasm"
        };
        cargo.args(["--features", &format!("maiko-{component}/{feature}")]);
        tag.push_str("-llasm");
    }
    let dir = Path::new(".cache/rust-runtime");
    fs::create_dir_all(dir)?;
    logged(&mut cargo, &dir.join(format!("{tag}.log")))?;
    let archive = target_dir()?
        .join(target)
        .join(format!("runtime/libmaiko_{component}.a"));
    let sources = manifest(
        Path::new(""),
        &["crates/launcher", "crates/runtime"],
        &["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"],
        |p| matches!(p.extension().and_then(|s| s.to_str()), Some("rs" | "toml")),
    )?;
    let report = json!({"target":target,"component":component,"llasm":llasm,"archive_sha256":digest(&archive)?,"source_sha256":sources});
    save(&dir.join(format!("{tag}.json")), &report)?;
    Ok((archive, report))
}
