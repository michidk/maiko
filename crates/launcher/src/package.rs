use std::path::Path;

pub const BUILDER: &str = "https://michidk.github.io/maiko/";

pub fn missing_game(program: &Path) -> Option<String> {
    let executable = program.join(crate::settings::GAME);
    if executable.is_file() {
        return None;
    }
    let manifest = program
        .parent()
        .filter(|_| program.file_name().is_some_and(|name| name == "runtime"))
        .and_then(|parent| std::fs::read(parent.join("manifest.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let target = manifest.as_ref().and_then(|manifest| {
        matches!(manifest["format"].as_u64(), Some(1 | 2))
            .then(|| manifest["target"].as_str())
            .flatten()
            .filter(|target| matches!(*target, "windows" | "linux" | "macos"))
    });
    let guidance = if let Some(target) = target {
        format!(
            "This is a runtime kit, not a playable package. It contains only build inputs, not the generated game executable.\n\nOpen the Maiko website, choose your system and your owned RGFX.EXE, then build your package. Download and extract maiko-{target}.zip, or choose Browser to build and play on the website."
        )
    } else {
        "The game executable is missing. Extract the entire generated package ZIP and keep its files together. If you only downloaded build tools, use the Maiko website with your owned RGFX.EXE to build a playable package, or choose Browser to build and play on the website.".into()
    };
    Some(format!(
        "{guidance}\n\n{BUILDER}\n\nMissing: {}",
        executable.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::GAME;

    #[test]
    fn extracted_kit_explains_the_build_step() {
        for format in [1, 2] {
            for target in ["windows", "linux", "macos"] {
                let root = tempfile::tempdir().unwrap();
                let program = root.path().join("runtime");
                std::fs::create_dir(&program).unwrap();
                std::fs::write(
                    root.path().join("manifest.json"),
                    format!(r#"{{"format":{format},"target":"{target}"}}"#),
                )
                .unwrap();
                let message = missing_game(&program).unwrap();
                assert!(message.contains("runtime kit"));
                assert!(message.contains("not a playable package"));
                assert!(message.contains("RGFX.EXE"));
                assert!(message.contains(&format!("maiko-{target}.zip")));
            }
        }
    }

    #[test]
    fn incomplete_package_recommends_extracting_or_rebuilding() {
        let root = tempfile::tempdir().unwrap();
        let message = missing_game(root.path()).unwrap();
        assert!(message.contains(GAME));
        assert!(message.contains("Extract the entire"));
        assert!(message.contains("https://michidk.github.io/maiko/"));
        assert!(!message.contains("This is a runtime kit"));
    }

    #[test]
    fn completed_package_is_not_rejected_even_inside_a_kit() {
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("runtime");
        std::fs::create_dir(&program).unwrap();
        std::fs::write(
            root.path().join("manifest.json"),
            br#"{"format":2,"target":"linux"}"#,
        )
        .unwrap();
        std::fs::write(program.join(GAME), b"game").unwrap();
        assert!(missing_game(&program).is_none());
    }

    #[test]
    fn directory_in_place_of_executable_is_incomplete() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join(GAME)).unwrap();
        assert!(missing_game(root.path()).is_some());
    }

    #[test]
    fn unrelated_manifest_does_not_identify_a_kit() {
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("runtime");
        std::fs::create_dir(&program).unwrap();
        for manifest in [
            "{}",
            "not JSON",
            r#"{"format":2,"target":"other"}"#,
            r#"{"format":"2","target":"windows"}"#,
        ] {
            std::fs::write(root.path().join("manifest.json"), manifest).unwrap();
            let message = missing_game(&program).unwrap();
            assert!(!message.contains("This is a runtime kit"));
        }
    }
}
