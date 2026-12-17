//! Build the translated desktop game and run bounded, disposable scenarios.
use crate::{SR_COMMIT, build::*, probes, translate::artifacts};
use anyhow::{Context, Result, ensure};
use clap::Parser;
use maiko_patcher::image::hash;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

#[derive(Parser)]
pub(crate) struct Args {
    /// Output directory printed by cargo xtask translate.
    translation: PathBuf,
    #[arg(long)]
    install: PathBuf,
    #[arg(long)]
    link_only: bool,
    #[arg(long)]
    menu_autosave: Option<PathBuf>,
    #[arg(long)]
    test_image: Option<PathBuf>,
    #[arg(long, conflicts_with = "installed_gog")]
    pub(crate) cd_image: Option<PathBuf>,
    #[arg(long, requires = "movie_skip")]
    pub(crate) installed_gog: bool,
    #[arg(long)]
    pub(crate) movie_skip: bool,
    #[arg(long,value_parser=["continue","new","both"],requires="menu_autosave")]
    pub(crate) gameplay: Option<String>,
    #[arg(long)]
    pub(crate) modal_ui: bool,
    #[arg(long, requires = "gameplay", conflicts_with = "world_controls")]
    pub(crate) exercise: bool,
    #[arg(long)]
    pub(crate) world_controls: bool,
    #[arg(long, default_value_t = 30.0)]
    pub(crate) gameplay_seconds: f64,
    #[arg(long,default_value_t=45,value_parser=clap::value_parser!(u32).range(1..=180))]
    run_seconds: u32,
    #[arg(long)]
    pub(crate) writable_gameplay: bool,
    #[arg(long)]
    pub(crate) sound: bool,
    #[arg(long)]
    redbook: bool,
    #[arg(long)]
    pub(crate) save_roundtrip: bool,
    #[arg(long)]
    keep_container: bool,
}

fn boundaries(symbols: &str, log: &str) -> Result<Vec<Value>> {
    let mut map = BTreeMap::new();
    let line = regex::Regex::new(r"(?m)^([0-9a-fA-F]+) [tTdD] loc_([0-9A-F]+)$")?;
    for c in line.captures_iter(symbols) {
        map.insert(
            u64::from_str_radix(&c[1], 16)?,
            u64::from_str_radix(&c[2], 16)?,
        );
    }
    let mut result = Vec::new();
    for c in regex::Regex::new(r"(?:host_pc=|return=|CALLSITE )([0-9a-fA-F]+)")?.captures_iter(log)
    {
        let pc = u64::from_str_radix(&c[1], 16)?;
        if let Some((&start, &original)) = map.range(..=pc).next_back()
            && pc - start < 0x10000
        {
            result.push(json!({"host_pc":format!("{pc:#x}"),"original_label":format!("{original:#x}"),"translated_byte_offset":pc-start}));
        }
    }
    Ok(result)
}
fn exec(container: &Container) -> Command {
    let mut cmd = Command::new("docker");
    cmd.args(["exec", &container.name]);
    cmd
}
fn wine_run(c: &Container, a: &Args, out: &Path, report: &mut Value) -> Result<()> {
    let file = fs::File::create(out.join("native-wine.log"))?;
    let game = if a.menu_autosave.is_some() {
        r"Z:\work\menu-scenario"
    } else {
        r"Z:\game"
    };
    let start = Instant::now();
    let status = exec(c)
        .args([
            "timeout",
            "-k",
            "5",
            &a.run_seconds.to_string(),
            "env",
            "WINEDEBUG=-all",
            "WINEPREFIX=/tmp/rg-wine",
            "LIBGL_ALWAYS_SOFTWARE=1",
            r"RG_CAPTURE_DIR=Z:\work",
            "xvfb-run",
            "-a",
            "/usr/lib/wine/wine64",
            "maiko.exe",
            "--game-dir",
            game,
        ])
        .stdout(file.try_clone()?)
        .stderr(file)
        .status()?;
    report["native_run_seconds"] = json!(start.elapsed().as_secs_f64());
    report["native_run_limit_seconds"] = json!(a.run_seconds);
    for name in ["game-frame-first.ppm", "game-frame-latest.ppm"] {
        let _ = c.copy_out(&format!("/work/{name}"), &out.join(name));
    }
    let log = fs::read_to_string(out.join("native-wine.log"))?;
    report["native_wine_exit"] = json!(status.code());
    report["native_crt_verified"] = json!(log.contains("CRT complete"));
    report["native_glide_window_verified"] =
        json!(regex::Regex::new(r"Native Glide window \d+x\d+ opened=1")?.is_match(&log));
    report["native_config_verified"] =
        json!(log.contains("Original SYSTEM.INI parsed final_version=1 memory_manager=0"));
    report["native_boundary_symbols"] = json!(boundaries(
        &fs::read_to_string(out.join("native-symbols.txt"))?,
        &log
    )?);
    report["native_build_status"] = json!(match status.code() {
        Some(0) => "original_main_returned",
        Some(124) => "run_limit_reached",
        _ => "blocked",
    });
    Ok(())
}
fn linux_menu(c: &Container, out: &Path, report: &mut Value) -> Result<()> {
    let start = Instant::now();
    let result = logged(
        exec(c).args([
            "timeout",
            "75",
            "xvfb-run",
            "-a",
            "xtask",
            "check-linux-menu",
        ]),
        &out.join("menu-test.log"),
    );
    for file in [
        "linux-menu.log",
        "linux-menu-verification.json",
        "linux-menu-before.ppm",
        "linux-menu-options.ppm",
        "linux-menu-return.ppm",
    ] {
        let copied = c.copy_out(&format!("/work/{file}"), &out.join(file));
        if result.is_ok() {
            copied?;
        }
    }
    result?;
    report["menu_test_seconds"] = json!(start.elapsed().as_secs_f64());
    report["linux_menu_sequence_verified"] = json!(true);
    report["status"] = json!("linux_menu_sequence_passed");
    Ok(())
}
fn execute(a: &Args, wine: bool, out: &Path, report: &mut Value) -> Result<()> {
    let mut mounts = vec![(a.install.as_path(), "/game")];
    let media = if a.installed_gog {
        Some(probes::movie_bundle(&a.install, &mount_root()?)?)
    } else {
        a.cd_image.clone()
    };
    if let Some(path) = &media {
        mounts.push((path, "/media/game.gog"));
    }
    for (path, _) in &mounts {
        ensure!(
            is_mountable(path)?,
            "{} outside Docker mount root",
            path.display()
        );
    }
    let platform = if wine { "windows" } else { "linux" };
    let spec = Desktop::load(platform)?;
    let (target, image, mem) = (spec.triple, spec.image, spec.memory);
    report["base_toolchain"] = spec.base;
    report["toolchain_image"] = spec.image_id;
    let runtime_lib = runtime(target, "runtime", false)?;
    let host_lib = runtime(target, "host", false)?;
    let lease = if a.link_only {
        3600
    } else if a.keep_container {
        1800
    } else if wine {
        600
    } else {
        480
    };
    let mut c = Container::start(platform, image, mem, lease, &mounts)?;
    if a.keep_container {
        c.keep = true;
        report["development_container"] = json!(c.name);
    }
    if !wine {
        c.copy_in(Path::new("platforms/linux/."), "/linux")?;
        if a.installed_gog {
            checked(exec(&c).args(["ln", "-s", "/media/game.gog", "/work/game.gog"]))?;
        }
    }
    for (src, dst) in [
        ("crates/runtime/.", "/work"),
        (&format!("platforms/{platform}/."), "/work"),
        ("tests/.", "/tests"),
        (".cache/sr/SR/x64-support/.", "/support"),
    ] {
        c.copy_in(Path::new(src), dst)?;
    }
    for entry in fs::read_dir(&a.translation)? {
        let path = entry?.path();
        if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("asm" | "inc" | "h")
        ) {
            c.copy_in(&path, "/work/")?;
        }
    }
    let header = out.join("game_build.h");
    game_build_header(&header, &report["image_variants"])?;
    c.copy_in(&header, "/work/game_build.h")?;
    for (name, (path, record)) in [("runtime", runtime_lib), ("host", host_lib)] {
        c.copy_in(&path, &format!("/work/libmaiko_{name}.a"))?;
        report[format!("rust_{name}")] = record;
    }
    let mut command = exec(&c);
    command.args([
        "timeout",
        if a.link_only {
            "1800"
        } else if wine {
            "360"
        } else {
            "240"
        },
        "env",
    ]);
    if a.link_only {
        command.arg("MAIKO_LINK_ONLY=1");
    }
    if wine {
        collect_tool_notices(
            &c,
            Path::new(".cache/sr/SR/x64-support"),
            &out.join("notices"),
        )?;
        for lib in crate_import_libraries()? {
            c.copy_in(&lib, "/work/")?;
        }
        command.arg(format!(
            "CRATE_LIBRARIES=-l{}",
            CRATE_IMPORT_LIBRARIES.join(" -l")
        ));
    }
    let start = Instant::now();
    logged(
        command.args([
            "sh",
            if wine {
                "/work/build_runtime.sh"
            } else {
                "/linux/build_runtime.sh"
            },
        ]),
        &out.join(if wine {
            "native-build.log"
        } else {
            "build.log"
        }),
    )?;
    report["build_test_seconds"] = json!(start.elapsed().as_secs_f64());
    report["original_function_tests_verified"] = json!(true);
    let products: &[&str] = if wine {
        &["maiko.exe", "native.map", "native-symbols.txt"]
    } else {
        &[
            "redguard-native",
            "linux.map",
            "linux-symbols.txt",
            "linux-dependencies.txt",
        ]
    };
    for product in products {
        c.copy_out(&format!("/work/{product}"), &out.join(product))?;
    }
    report[if wine {
        "native_exe_sha256"
    } else {
        "exe_sha256"
    }] = json!(hash(&fs::read(out.join(products[0]))?));
    report[if wine {
        "native_build_status"
    } else {
        "status"
    }] = json!("linked");
    if a.link_only {
        return Ok(());
    }
    if let Some(save) = &a.menu_autosave {
        c.copy_in(save, "/work/menu-autosave.sav")?;
        let mut setup = exec(&c);
        setup.args(["xtask", "prepare-menu-scenario"]);
        if a.sound {
            setup.arg("--sound");
        }
        if a.redbook {
            setup.arg("--redbook");
        }
        logged(&mut setup, &out.join("scenario.log"))?;
        report["scenario"] = json!({"name":"startup-autosave","sound":a.sound,"redbook":a.redbook,"autosave_sha256":hash(&fs::read(save)?)});
    }
    if let Some(path) = &a.test_image {
        let digest = hash(&fs::read(path)?);
        ensure!(
            recognized(&report["image_variants"], &digest),
            "Unrecognized test image"
        );
        checked(exec(&c).args(["rm", "/work/menu-scenario/RGFX.EXE"]))?;
        c.copy_in(path, "/work/menu-scenario/RGFX.EXE")?;
        report["scenario_image_sha256"] = json!(digest);
    }
    if wine {
        wine_run(&c, a, out, report)?;
    } else {
        linux_menu(&c, out, report)?;
    }
    probes::scenarios(&c.name, out, a, wine, report)?;
    let packages: &[&str] = if wine {
        &["nasm", "gcc-mingw-w64-x86-64-posix", "wine-stable-amd64"]
    } else {
        &[
            "gcc",
            "g++",
            "nasm",
            "libasound2-dev",
            "libudev-dev",
            "libssl-dev",
            "mesa-vulkan-drivers",
        ]
    };
    let versions = exec(&c)
        .args(["dpkg-query", "-W"])
        .args(packages)
        .output()?;
    ensure!(
        versions.status.success(),
        "Could not inventory tool versions"
    );
    report["tool_versions"] = json!(
        String::from_utf8(versions.stdout)?
            .lines()
            .collect::<Vec<_>>()
    );
    Ok(())
}
fn recognized(variants: &Value, digest: &str) -> bool {
    ["translated_image_sha256", "alternate_image_sha256"]
        .iter()
        .any(|key| variants[key] == digest)
}
pub fn run(args: &[String]) -> Result<()> {
    let a = Args::parse_from(args);
    let wine = args[0] == "build-windows";
    ensure!(
        wine || a.link_only || a.menu_autosave.is_some(),
        "--menu-autosave required for Linux scenarios"
    );
    ensure!(
        !a.movie_skip || a.cd_image.is_some() || a.installed_gog,
        "--movie-skip requires media"
    );
    ensure!(
        !a.world_controls || matches!(a.gameplay.as_deref(), Some("continue" | "both")),
        "--world-controls requires Continue"
    );
    ensure!(
        (1.0..=180.0).contains(&a.gameplay_seconds),
        "--gameplay-seconds outside 1..180"
    );
    ensure!(
        a.test_image.is_none() || a.menu_autosave.is_some(),
        "--test-image requires scenario"
    );
    let original: Value = serde_json::from_slice(&fs::read(a.translation.join("report.json"))?)?;
    let variants: Value =
        serde_json::from_str(include_str!("../../../metadata/image/image_variants.json"))?;
    ensure!(
        original["status"] == "native_assembly_emitted"
            && original["sr_commit"] == SR_COMMIT
            && recognized(
                &variants,
                original["image"]["sha256"]
                    .as_str()
                    .context("missing image hash")?
            ),
        "Expected a checked native translation"
    );
    sources()?;
    let head = Command::new("git")
        .args(["-C", ".cache/sr", "rev-parse", "HEAD"])
        .output()?;
    ensure!(
        head.status.success() && String::from_utf8(head.stdout)?.trim() == SR_COMMIT,
        "Mounted SR checkout differs from translation"
    );
    let out = if wine {
        a.translation.canonicalize()?
    } else {
        artifacts("linux-")?
    };
    let mut report = if wine {
        original
    } else {
        json!({"translation_image_sha256":original["image"]["sha256"],"sr_commit":SR_COMMIT,"target":"linux-x86_64","status":"started","audio_test_device":"dummy"})
    };
    for key in [
        "native_wine_exit",
        "native_exe_sha256",
        "native_boundary_symbols",
    ] {
        report.as_object_mut().unwrap().remove(key);
    }
    for key in [
        "full_game_verified",
        "native_windows_verified",
        "menu_verified",
        "native_crt_verified",
        "native_config_verified",
        "native_glide_window_verified",
    ] {
        report[key] = json!(false);
    }
    report["image_variants"] = variants;
    report["wine_used"] = json!(wine && !a.link_only);
    for file in fs::read_dir("patches")? {
        let path = file?.path();
        if path.extension().is_some_and(|s| s == "patch") {
            report["patch_sha256"][path.file_name().unwrap().to_string_lossy().as_ref()] =
                json!(hash(&fs::read(&path)?));
        }
    }
    let start = Instant::now();
    let result = execute(&a, wine, &out, &mut report);
    if let Err(e) = &result {
        report[if wine {
            "native_build_status"
        } else {
            "status"
        }] = json!("failed");
        report["error"] = json!(format!("{e:#}"));
    }
    report["elapsed_seconds"] = json!(start.elapsed().as_secs_f64());
    fs::write(out.join("report.json"), format!("{report:#}\n"))?;
    println!("{}", out.display());
    result?;
    ensure!(
        !wine || a.link_only || report["native_wine_exit"] == 0,
        "Wine game did not exit successfully"
    );
    Ok(())
}
