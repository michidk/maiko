//! Developer commands and the standalone runner copied into offline test containers.
mod build;
mod desktop;
mod fixtures;
mod probes;
mod translate;
mod verify;

use anyhow::{Result, bail};
use maiko_patcher::SR_COMMIT;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("help" | "-h" | "--help") => println!(
            "cargo xtask <command> [options]

Source checks: verify, check-patch-tables, audit-runtime [--check]
Translation: inspect, build-sr, translate, translate-llasm
Development: build-linux, build-windows, macos, runtime
Packaging: kits, link-inputs, licenses
Scenarios: prepare-menu-scenario, check-linux-menu, check-startup-override,
           probe-gameplay, probe-world-wander, probe-island-doors
Fixtures: check-cd-image, extract-cd-fixture, check-movie-pcm, package-media,
          check-save-roundtrip, check-original-shutdown, check-crash-reporting,
          check-original-fault, check-linux-fault, llasm-opcodes

Run from the repository root. See docs/building.md for prerequisites."
        ),
        Some("compile-sr") if args.len() == 1 => {
            return translate::compile_sr(
                std::path::Path::new("SR"),
                std::path::Path::new("SR/SR.exe"),
            );
        }
        Some("verify" | "check-patch-tables" | "audit-runtime") => return verify::run(&args),
        Some("inspect" | "build-sr" | "translate" | "translate-llasm") => {
            return translate::run(&args);
        }
        Some("build-linux" | "build-windows") => return desktop::run(&args),
        Some("kits" | "runtime" | "licenses" | "macos" | "link-inputs") => {
            return build::run(&args);
        }
        Some(
            "prepare-menu-scenario"
            | "check-linux-menu"
            | "check-startup-override"
            | "probe-gameplay"
            | "probe-world-wander"
            | "probe-island-doors",
        ) => return probes::run(&args),
        Some(
            "check-cd-image"
            | "extract-cd-fixture"
            | "check-movie-pcm"
            | "package-media"
            | "check-save-roundtrip"
            | "check-original-shutdown"
            | "check-crash-reporting"
            | "check-original-fault"
            | "check-linux-fault"
            | "llasm-opcodes",
        ) => return fixtures::run(&args),
        Some(other) => bail!("Unknown command {other}, see cargo xtask --help"),
    }
    Ok(())
}
