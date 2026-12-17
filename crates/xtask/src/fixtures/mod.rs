//! Independent fixtures for the native interface tests and translator.
mod cd;
mod llasm;
mod media;

use anyhow::{Result, ensure};
use clap::Parser;
use std::io::{Read, Seek};
use std::path::PathBuf;
use std::process::Command;

#[derive(Parser)]
#[command(name = "xtask")]
enum FixtureCommand {
    CheckCdImage {
        executable: PathBuf,
        #[arg(long)]
        wine: bool,
    },
    ExtractCdFixture {
        image: PathBuf,
        name: String,
        output: PathBuf,
    },
    CheckMoviePcm,
    PackageMedia {
        report: PathBuf,
    },
    CheckSaveRoundtrip {
        #[arg(long, default_value = "/work/save-roundtrip-user")]
        user_dir: PathBuf,
        #[arg(long)]
        wine: bool,
    },
    CheckOriginalShutdown {
        #[arg(long)]
        wine: bool,
    },
    CheckCrashReporting,
    CheckOriginalFault,
    CheckLinuxFault,
    LlasmOpcodes {
        translator: PathBuf,
        output: PathBuf,
    },
}

pub fn run(args: &[String]) -> Result<()> {
    use FixtureCommand::*;
    match FixtureCommand::parse_from(
        std::iter::once("xtask").chain(args.iter().map(String::as_str)),
    ) {
        CheckCdImage { executable, wine } => cd::check(&executable, wine),
        ExtractCdFixture {
            image,
            name,
            output,
        } => cd::extract(&image, &name, &output),
        CheckMoviePcm => media::pcm(),
        PackageMedia { report } => media::package(&report),
        CheckSaveRoundtrip { user_dir, wine } => media::saves(&user_dir, wine),
        CheckOriginalShutdown { wine } => shutdown(wine),
        CheckCrashReporting => crash_reporting(),
        CheckOriginalFault => original_fault(),
        CheckLinuxFault => linux_fault(),
        LlasmOpcodes { translator, output } => llasm::translate(&translator, &output),
    }
}

fn bounded(seconds: u32, wine: bool) -> Command {
    let mut command = Command::new("timeout");
    command.args(["-k", "2", &seconds.to_string()]);
    if wine {
        command
            .env("WINEDEBUG", "-all")
            .env("WINEPREFIX", "/tmp/rg-wine")
            .arg("/usr/lib/wine/wine64");
    }
    command
}

fn diagnostic(seconds: u32, wine: bool, args: &[&str], expected: i32) -> Result<String> {
    // Keep diagnostics from both streams in order. A surviving Wine helper
    // must not hold a pipe open after the timeout expires.
    let mut capture = tempfile::tempfile()?;
    let status = bounded(seconds, wine)
        .args(args)
        .stdout(capture.try_clone()?)
        .stderr(capture.try_clone()?)
        .status()?;
    capture.rewind()?;
    let mut log = String::new();
    capture.read_to_string(&mut log)?;
    println!("{log}");
    ensure!(
        status.code() == Some(expected),
        "{args:?} returned {status}, expected {expected}"
    );
    Ok(log)
}

fn shutdown(wine: bool) -> Result<()> {
    let exe = if wine {
        "original-close-test.exe"
    } else {
        "./original-close"
    };
    for (mode, status, line) in [
        ("--close", 0, "PASS native close ran exit cleanup"),
        ("--exit", 7, "PASS native DOS exit runs host cleanup"),
    ] {
        let log = diagnostic(15, wine, &[exe, mode], status)?;
        ensure!(
            log.contains(line)
                && log.contains("PASS native shutdown preserves the window through exit callbacks"),
            "missing shutdown callbacks for {mode}"
        );
    }
    println!("PASS original close and DOS exit preserve callbacks and the window");
    Ok(())
}

fn crash_reporting() -> Result<()> {
    let exe = "crash-reporting-test.exe";
    let handled = diagnostic(50, true, &[exe, "--handled"], 0)?;
    ensure!(
        handled.contains("PASS component handles") && !handled.contains("BLOCKED exception="),
        "first-chance dispatch failed"
    );
    let fatal = diagnostic(50, true, &[exe, "--fatal-busy"], 3)?;
    ensure!(
        fatal.matches("BLOCKED exception=").count() == 1
            && fatal.contains("exception=c000001d")
            && fatal.matches("CALLSITE ").count() == 32
            && !fatal.contains("UNEXPECTED crash cleanup ran"),
        "unexpected concurrent crash report"
    );
    println!("PASS first-chance dispatch, bounded concurrent dump and immediate fatal shutdown");
    Ok(())
}

fn original_fault() -> Result<()> {
    let exe = "original-fault-test.exe";
    for mode in ["--main", "--worker"] {
        let log = diagnostic(20, true, &[exe, mode], 3)?;
        ensure!(
            log.contains("PASS original translated trap has covering Windows unwind entry")
                && log.matches("BLOCKED exception=c000001d").count() == 1,
            "unexpected fault report for {mode}"
        );
    }
    let log = diagnostic(20, true, &[exe, "--exit"], 7)?;
    ensure!(
        log.contains("PASS native DOS exit runs host cleanup")
            && log.contains("reason=original-dos-termination status=7"),
        "missing original DOS exit cleanup"
    );
    println!("PASS translated traps on both threads and original DOS exit status and cleanup");
    Ok(())
}

fn linux_fault() -> Result<()> {
    for args in [&["./linux-fault"][..], &["./linux-fault", "--worker"]] {
        let log = diagnostic(10, false, args, 3)?;
        ensure!(
            log.matches("BLOCKED Linux signal=0000000000000004").count() == 1,
            "unexpected Linux fault report for {args:?}"
        );
    }
    println!("PASS Linux original UD2 diagnostic and exit3 on main and worker threads");
    Ok(())
}
