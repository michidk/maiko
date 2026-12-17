use anyhow::{Context, Result, anyhow, ensure};
use maiko_patcher::prepare::parse_table;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn tables() -> Result<()> {
    let mut fixes = None;
    for name in [
        "native/instruction_replacements",
        "image/instruction_replacements",
        "llasm/instruction_replacements",
        "native/v5_fixes",
        "llasm/v5_fixes",
    ] {
        let path = format!("metadata/{name}.sci");
        let bytes = fs::read(&path)?;
        let entries = parse_table(&bytes)
            .map_err(|e| anyhow!(e))
            .with_context(|| path.clone())?;
        println!("{path}: {} entries", entries.len());
        if name.ends_with("v5_fixes") {
            let sites: Vec<_> = entries
                .iter()
                .map(|e| (e.address, e.len, e.digest.to_owned()))
                .collect();
            if let Some(previous) = fixes.replace(sites.clone()) {
                ensure!(previous == sites, "v5 fix sites differ between backends");
            }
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
    #[test]
    fn tables_and_guards() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for name in ["native", "image", "llasm"] {
            let table =
                std::fs::read(root.join(format!("metadata/{name}/instruction_replacements.sci")))
                    .unwrap();
            assert!(
                !maiko_patcher::prepare::parse_table(&table)
                    .unwrap()
                    .is_empty()
            );
        }
    }
}
