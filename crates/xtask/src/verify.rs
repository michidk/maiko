use anyhow::{Context, Result, anyhow, ensure};
use maiko_patcher::prepare::{backend_table, parse_table};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn tables() -> Result<()> {
    let image = "metadata/image/instruction_replacements.sci";
    let bytes = fs::read(image)?;
    let entries = parse_table(&bytes).map_err(|e| anyhow!(e)).context(image)?;
    println!("{image}: {} entries", entries.len());
    for name in ["instruction_replacements", "v5_fixes"] {
        let path = format!("metadata/shared/{name}.sci");
        let bytes = fs::read(&path)?;
        for backend in ["native", "llasm"] {
            let table = backend_table(&bytes, backend)
                .and_then(|table| parse_table(table.as_bytes()).map(|e| e.len()))
                .map_err(|e| anyhow!(e))
                .with_context(|| format!("{path} ({backend})"))?;
            println!("{path} ({backend}): {table} entries");
        }
    }
    let good = format!(
        "# Original: a\n# Replacement: b\n# Effect: c\n# Why: d\n# Evidence: e\n# sha256: {}\nloc_1,2,RET\n",
        "0".repeat(64)
    );
    let entry = parse_table(good.as_bytes()).map_err(|e| anyhow!(e))?;
    ensure!(
        (entry[0].address, entry[0].len, entry[0].text) == (1, 2, "RET"),
        "replacement parse mismatch"
    );
    for bad in [
        good.replace("# Why: d\n", ""),
        good.replace("# sha256:", "# absent:"),
        good.replace("# sha256", "\n# sha256"),
        good.repeat(2),
    ] {
        ensure!(
            parse_table(bad.as_bytes()).is_err(),
            "accepted malformed patch table"
        );
    }
    let shared = format!(
        "# sha256: {}\nloc_1,2\nnative: RET\nllasm: tcall loc_3|endp\n",
        "0".repeat(64)
    );
    ensure!(
        backend_table(shared.as_bytes(), "native").map_err(|e| anyhow!(e))?
            == format!("# sha256: {}\nloc_1,2,RET\n", "0".repeat(64)),
        "shared table split mismatch"
    );
    for bad in [
        shared.replace("llasm: tcall loc_3|endp\n", ""),
        shared.replace("native: RET\nllasm: tcall loc_3|endp\n", ""),
        shared.replace("loc_1,2\n", "loc_1,2,RET\n"),
        shared.replace("llasm:", "native:"),
    ] {
        ensure!(
            backend_table(bad.as_bytes(), "native").is_err(),
            "accepted malformed shared table"
        );
    }
    Ok(())
}

fn collect(dir: &Path, files: &mut Vec<Value>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect(&path, files)?;
        } else if matches!(path.extension().and_then(|v| v.to_str()), Some("c" | "cpp")) {
            files.push(json!({"path":path,"lines":fs::read_to_string(&path)?.lines().count()}));
        }
    }
    Ok(())
}
fn audit(check: bool) -> Result<()> {
    let mut groups = json!({});
    let (mut total, mut production, mut lines) = (0, 0, 0);
    for dir in ["crates/runtime", "platforms", "tests"] {
        let mut files = Vec::new();
        collect(Path::new(dir), &mut files)?;
        files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        total += files.len();
        if dir != "tests" {
            production += files.len();
        }
        lines += files
            .iter()
            .map(|f| f["lines"].as_u64().unwrap())
            .sum::<u64>();
        groups[dir] = Value::Array(files);
    }
    println!(
        "{:#}",
        json!({"owned_c_cpp":groups,"production_files":production,"fixture_files":total-production,"total_files":total,"total_lines":lines,"fixture_policy":"Independent C ABI and renderer contract programs; never shipped in the game executable","excluded":["external SR sources","translated/handwritten assembly"]})
    );
    ensure!(!check || production == 0, "Owned production C/C++ remains");
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let command = &args[0];
    ensure!(
        args.len() == 1 || (command == "audit-runtime" && args[1..] == ["--check"]),
        "Unexpected arguments"
    );
    if command != "audit-runtime" {
        tables()?;
    }
    if command != "check-patch-tables" {
        audit(command == "verify" || args.len() > 1)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use maiko_patcher::prepare::{backend_table, parse_table};

    #[test]
    fn tables_and_guards() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let image =
            std::fs::read(root.join("metadata/image/instruction_replacements.sci")).unwrap();
        assert!(!parse_table(&image).unwrap().is_empty());
        let shared =
            std::fs::read(root.join("metadata/shared/instruction_replacements.sci")).unwrap();
        for backend in ["native", "llasm"] {
            let table = backend_table(&shared, backend).unwrap();
            assert!(!parse_table(table.as_bytes()).unwrap().is_empty());
        }
    }
}

#[cfg(test)]
mod ci_configuration {
    use regex::Regex;
    use std::{fs, path::PathBuf};

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn workflows_install_the_repository_compiler() {
        let root = root();
        let toolchain = fs::read_to_string(root.join("rust-toolchain.toml")).unwrap();
        let channel = Regex::new(r#"(?m)^channel = "([^"]+)""#).unwrap();
        let channel = &channel.captures(&toolchain).unwrap()[1];
        let version = Regex::new(r#"toolchain: ['"]([^'"]+)['"]"#).unwrap();
        for entry in fs::read_dir(root.join(".github/workflows")).unwrap() {
            let path = entry.unwrap().path();
            let source = fs::read_to_string(&path).unwrap();
            for capture in version.captures_iter(&source) {
                assert_eq!(&capture[1], channel, "{}", path.display());
            }
        }
        let source = fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap();
        assert!(source.contains("targets: wasm32-unknown-unknown"));
    }

    #[test]
    fn renovate_updates_exact_binding_dependencies_together() {
        let source = fs::read_to_string(root().join(".github/renovate.json5")).unwrap();
        let config: serde_json::Value = serde_json::from_str(&source).unwrap();
        let rules = config["packageRules"].as_array().unwrap();
        let family = rules
            .iter()
            .find(|r| r["groupSlug"] == "webassembly-bindings")
            .unwrap();
        for name in [
            "wasm-bindgen",
            "wasm-bindgen-cli-support",
            "wasm-bindgen-cli",
            "wasm-bindgen-futures",
            "js-sys",
            "web-sys",
        ] {
            assert!(
                family["matchPackageNames"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p == name),
                "{name}"
            );
        }
        assert_eq!(config["ignoreTests"], false);
        assert_eq!(
            rules
                .iter()
                .find(|r| r["groupSlug"] == "rust-toolchain")
                .unwrap()["automerge"],
            false
        );
    }

    #[test]
    fn title_validation_uses_the_normal_pr_event() {
        let source = fs::read_to_string(root().join(".github/workflows/pr-title.yml")).unwrap();
        assert!(source.contains("  pull_request:"));
        assert!(!source.contains("pull_request_target:"));
        assert!(!source.contains("statuses: write"));
        assert!(source.contains("PR_TITLE: ${{ github.event.pull_request.title }}"));
    }
}
