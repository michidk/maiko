//! Run the pinned host SR binary between the same preparation and finishing
//! stages used by the CLI and browser. Keep all game-derived output local.
use crate::{
    SR_COMMIT,
    build::{checked, logged, sources},
};
use anyhow::{Context, Error, Result, ensure};
use clap::Parser;
use maiko_patcher::{
    finish,
    image::{Image, MAX_IMAGE, hash},
    llasm,
    native::{read_limited, write_files},
    prepare::{self, Options},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

#[derive(Parser)]
struct Args {
    #[arg(long, env = "REDGUARD_DIR", conflicts_with = "input")]
    install: Option<PathBuf>,
    #[arg(long)]
    input: Option<PathBuf>,
    /// Already patched SR executable for the selected backend.
    #[arg(long)]
    sr: Option<PathBuf>,
    #[arg(long)]
    v5_fixes: bool,
    #[arg(long)]
    llasm: bool,
}

fn compiler(llasm: bool) -> Result<PathBuf> {
    fs::create_dir_all(".cache")?;
    sources()?;
    // Use the committed tree even if a developer's SR checkout is already patched.
    let temp = tempfile::tempdir_in(".cache")?;
    let root = temp.path().canonicalize()?;
    let archive = root.join("sr.tar");
    checked(
        Command::new("git")
            .args(["-C", ".cache/sr", "archive", SR_COMMIT])
            .stdout(fs::File::create(&archive)?),
    )?;
    checked(
        Command::new("tar")
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(&root),
    )?;
    for patch in ["sr-x64", "sr-llasm"]
        .into_iter()
        .take(if llasm { 2 } else { 1 })
    {
        checked(
            Command::new("git")
                .current_dir(&root)
                .arg("apply")
                .arg(fs::canonicalize(format!("patches/{patch}.patch"))?)
                .env("GIT_CEILING_DIRECTORIES", root.parent().unwrap()),
        )?;
    }
    let dir = root.join("SR");
    let defs = dir.join("SR_defs.h");
    let original = "#define OUTPUT_TYPE  OUT_X86";
    let header = fs::read_to_string(&defs)?;
    ensure!(
        header.matches(original).count() == 1,
        "SR output configuration changed"
    );
    fs::write(
        defs,
        header.replace(
            original,
            if llasm {
                "#define OUTPUT_TYPE  OUT_LLASM"
            } else {
                "#define OUTPUT_TYPE  OUT_X64"
            },
        ),
    )?;
    let exe = root.join("SR.exe");
    compile_sr(&dir, &exe)?;
    let output = Path::new(".cache").join(if llasm { "sr-llasm" } else { "sr-native" });
    fs::rename(exe, &output)?;
    Ok(output.canonicalize()?)
}
fn inspect(image: &Image) -> Result<Value> {
    let objects:Vec<_>=image.objects.iter().map(|o|json!({"base":format!("{:#x}",o.base),"size":o.data.len(),"executable":o.flags&4!=0,"bits":if o.flags&0x2000!=0{32}else{16}})).collect();
    Ok(
        json!({"sha256":image.source_hash,"file_size":image.raw.len(),"entry":format!("{:#x}",image.entry_point().map_err(Error::msg)?),"objects":objects}),
    )
}
pub fn artifacts(prefix: &str) -> Result<PathBuf> {
    fs::create_dir_all("artifacts")?;
    Ok(tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in("artifacts")?
        .keep()
        .canonicalize()?)
}
pub fn run(args: &[String]) -> Result<()> {
    let a = Args::parse_from(args);
    let cpu = a.llasm || args[0] == "translate-llasm";
    if args[0] == "build-sr" {
        println!("{}", compiler(cpu)?.display());
        return Ok(());
    }
    let path = a
        .input
        .or_else(|| a.install.map(|dir| dir.join("RGFX.EXE")))
        .context("Set REDGUARD_DIR or pass --install or --input")?;
    let bytes = read_limited(&path, MAX_IMAGE as u64).map_err(Error::msg)?;
    let image = Image::load(&bytes).map_err(Error::msg)?;
    let info = inspect(&image)?;
    if args[0] == "inspect" {
        println!("{info:#}");
        return Ok(());
    }
    let options = Options {
        v5_fixes: a.v5_fixes,
    };
    let mut files = if cpu {
        llasm::prepare_input(&bytes, options)
    } else {
        prepare::prepare(&bytes, options)
    }
    .map_err(Error::msg)?;
    let sr = match a.sr {
        Some(path) => path.canonicalize()?,
        None => compiler(cpu)?,
    };
    let work = artifacts(if cpu { "llasm-analysis-" } else { "native-" })?;
    let start = Instant::now();
    let mut report = json!({"image":info,"sr_commit":SR_COMMIT,"translator_sha256":hash(&fs::read(&sr)?),"translator_input_sha256":hash(&files["RGFX.EXE"]),"v5_fixes":a.v5_fixes,"menu_verified":false,"native_windows_verified":false,"full_game_verified":false,"macos_runtime_verified":false,"mode":if cpu{"llasm"}else{"native"}});
    let result = (|| -> Result<()> {
        // Never retain an executable copy in the output, including on failure.
        let mut input = tempfile::NamedTempFile::new_in(&work)?;
        std::io::Write::write_all(&mut input, &files.remove("RGFX.EXE").unwrap())?;
        write_files(&work, &files).map_err(Error::msg)?;
        let log = work.join("translation.log");
        logged(
            Command::new("timeout")
                .current_dir(&work)
                .arg("60")
                .arg(sr)
                .arg(input.path())
                .arg(if cpu { "rgfx.llasm" } else { "rgfx.asm" }),
            &log,
        )?;
        if cpu {
            ensure!(
                fs::read_to_string(log)?.contains("Output type: LLasm version"),
                "Expected LLasm SR"
            );
        }
        for entry in fs::read_dir(&work)? {
            let entry = entry?;
            let path = entry.path();
            if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("asm" | "inc" | "llasm" | "llinc" | "h" | "sci")
            ) {
                files.insert(
                    entry
                        .file_name()
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("invalid SR filename"))?,
                    read_limited(&path, 256 * 1024 * 1024).map_err(Error::msg)?,
                );
            }
        }
        let output = if cpu {
            llasm::finish(files, image.build)
        } else {
            finish::finish(&bytes, files)
        }
        .map_err(Error::msg)?;
        write_files(&work, &output).map_err(Error::msg)?;
        for (name, data) in output {
            report["output_sha256"][name] = json!(hash(&data));
        }
        Ok(())
    })();
    report["translation_seconds"] = json!(start.elapsed().as_secs_f64());
    report["status"] = match &result {
        Err(e) => {
            report["error"] = json!(format!("{e:#}"));
            json!("blocked")
        }
        Ok(()) if cpu => json!("llasm_emitted_not_runtime_verified"),
        Ok(()) => json!("native_assembly_emitted"),
    };
    fs::write(work.join("report.json"), format!("{report:#}\n"))?;
    println!("{}", work.display());
    result
}

/// Compile a configured tree in a disposable build directory. The offline
/// fixture container uses the same source selection as local translations.
pub fn compile_sr(dir: &Path, exe: &Path) -> Result<()> {
    let dir = dir.canonicalize()?;
    // Match SR's default C++ container build, compiling C sources as C.
    let mut objects = Vec::new();
    for folder in [&dir, &dir.join("udis86-1.6/libudis86")] {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let cc = match path.extension().and_then(|v| v.to_str()) {
                Some("cpp") => "c++",
                Some("c") => "cc",
                _ => continue,
            };
            let obj = path.with_extension("o");
            checked(
                Command::new(cc)
                    .current_dir(&dir)
                    .args(["-O2", "-Iudis86-1.6", "-c"])
                    .arg(path)
                    .arg("-o")
                    .arg(&obj),
            )?;
            objects.push(obj);
        }
    }
    objects.sort();

    checked(Command::new("c++").args(objects).arg("-o").arg(exe))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Exercise both recognized retail hashes in memory. Never write a
    /// second executable or include input bytes in a test fixture.
    #[test]
    #[ignore = "requires an owned retail installation in REDGUARD_DIR"]
    fn retail_images_prepare_identical_translator_inputs() -> Result<()> {
        let path = PathBuf::from(std::env::var_os("REDGUARD_DIR").context("missing REDGUARD_DIR")?)
            .join("RGFX.EXE");
        let bytes = read_limited(&path, MAX_IMAGE as u64).map_err(Error::msg)?;
        let reference = Image::load(&bytes).map_err(Error::msg)?.raw;
        let mut alternate = reference.clone();
        let variants: Value =
            serde_json::from_str(include_str!("../../../metadata/image/image_variants.json"))?;
        for site in variants["differences"].as_array().unwrap() {
            let offset = usize::from_str_radix(
                site["file_offset"]
                    .as_str()
                    .unwrap()
                    .trim_start_matches("0x"),
                16,
            )?;
            let hex = site["user"].as_str().unwrap();
            for index in 0..hex.len() / 2 {
                alternate[offset + index] = u8::from_str_radix(&hex[2 * index..2 * index + 2], 16)?;
            }
        }
        ensure!(
            hash(&alternate) == maiko_patcher::image::ALTERNATE,
            "expected a retail image"
        );
        for backend in [prepare::prepare, llasm::prepare_input] {
            for v5_fixes in [false, true] {
                let options = Options { v5_fixes };
                let prepared = backend(&reference, options).map_err(Error::msg)?;
                ensure!(
                    prepared == backend(&alternate, options).map_err(Error::msg)?,
                    "retail translations diverged"
                );
            }
        }
        Ok(())
    }
}
