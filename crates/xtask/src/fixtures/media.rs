use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::Command;

fn report(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn save(path: &Path, value: Value) -> Result<()> {
    fs::write(path, format!("{}\n", serde_json::to_string_pretty(&value)?))?;
    Ok(())
}

fn sha(bytes: &[u8]) -> String {
    maiko_patcher::image::hash(bytes)
}

// Optional movie claims must have source, video and mixed PCM evidence together.
fn movie_evidence(report: &Value) -> Result<Value> {
    ensure!(report.is_object(), "expected a JSON object");
    let source = if report["installed_gog_movies_verified"] == true {
        "installed-gog"
    } else if report["loose_movie_files_verified"] == true {
        "installed"
    } else if report["cd_image_files_verified"] == true {
        "image"
    } else {
        "none"
    };
    let verified = source != "none";
    let video = report["movie_video_skip_to_ship_verified"] == true;
    let audio = report["movie_audio_mixed_verified"] == true;
    ensure!(
        verified == video && verified == audio,
        "Movie claims require a tested installed-file or optional-image source, video/skip/ship and mixed PCM evidence"
    );
    Ok(json!({"source":source,"verified":verified}))
}

pub fn package(path: &Path) -> Result<()> {
    println!("{}", movie_evidence(&report(path)?)?);
    Ok(())
}

pub fn pcm() -> Result<()> {
    let root = Path::new("/work");
    let probe = report(&root.join("gameplay-new.json"))?;
    ensure!(
        probe["movie_uninterrupted_lead_seconds"]
            .as_f64()
            .is_some_and(|s| s >= 2.0),
        "need two uninterrupted seconds of original movie playback"
    );
    ensure!(
        fs::read_to_string(root.join("gameplay-new.log"))?
            .contains("Native movie PCM source_rate=22050 format=2 flags=0 "),
        "unexpected original PCM format"
    );

    let tmp = tempfile::tempdir_in(root)?;
    let movie = tmp.path().join("reference-intro.smk");
    let reference = tmp.path().join("reference-intro.pcm");
    ensure!(
        super::bounded(30, false)
            .arg(std::env::current_exe()?)
            .args(["extract-cd-fixture", "/media/game.gog", "INTRO.SMK"])
            .arg(&movie)
            .status()?
            .success(),
        "failed to extract INTRO.SMK"
    );
    ensure!(
        super::bounded(30, false)
            .args(["ffmpeg", "-v", "error", "-i"])
            .arg(&movie)
            .args([
                "-map", "0:a:0", "-t", "1", "-acodec", "pcm_u8", "-f", "u8", "-y"
            ])
            .arg(&reference)
            .status()?
            .success(),
        "FFmpeg decode failed"
    );

    let mut actual = [0; 32768];
    let mut expected = [0; 32768];
    fs::File::open(root.join("movie-source.pcm"))?.read_exact(&mut actual)?;
    fs::File::open(reference)?.read_exact(&mut expected)?;
    ensure!(
        actual == expected,
        "Original Smacker PCM differs from independent FFmpeg decode"
    );
    let version = Command::new("ffmpeg").arg("-version").output()?;
    ensure!(version.status.success(), "ffmpeg -version failed");
    let result = json!({
        "bytes_compared":actual.len(),"source_rate":22050,"channels":2,"format":"unsigned8",
        "sha256":sha(&actual),"ffmpeg_version":String::from_utf8(version.stdout)?.lines().next().context("missing FFmpeg version")?,
        "original_pcm_reference_verified":true,"hardware_audio_verified":false,"synchronization_verified":false
    });
    println!("{result:#}");
    save(&root.join("movie-pcm-reference.json"), result)
}

pub fn saves(user: &Path, wine: bool) -> Result<()> {
    ensure!(
        !user.try_exists()?,
        "Use a fresh isolated save-roundtrip directory"
    );
    let root = Path::new("/work");
    let slot = "SAVEGAME/SAVEGAME.001/SAVEGAME.SAV";
    let source = root.join("menu-scenario").join(slot);
    let original = sha(&fs::read(&source)?);
    let mut runs = Vec::new();
    for number in 1..=2 {
        let mut command = super::bounded(100, false);
        command
            .arg(std::env::current_exe()?)
            .args(["probe-gameplay", "--controls", "--user-dir"])
            .arg(user)
            .args(["--seconds", "45"]);
        if wine {
            command.arg("--wine");
        }
        let status = command.status()?;
        for suffix in [
            ".log",
            ".json",
            "-world-before.ppm",
            "-world-after.ppm",
            "-world-book.ppm",
        ] {
            let path = root.join(format!("gameplay-continue{suffix}"));
            if path.try_exists()? {
                fs::copy(path, root.join(format!("save-roundtrip-{number}{suffix}")))?;
            }
        }
        let mut evidence = report(&root.join("gameplay-continue.json"))?;
        ensure!(
            status.success()
                && evidence["natural_exit"] == 0
                && evidence["world_controls_verified"] == true
                && evidence["blocked"] == false,
            "failed gameplay run {number}: {evidence}"
        );
        ensure!(sha(&fs::read(&source)?) == original, "source save changed");
        let digest = sha(&fs::read(user.join(slot))?);
        ensure!(
            digest != original,
            "autosave unchanged after original player movement"
        );
        evidence["saved_sha256"] = Value::String(digest);
        runs.push(evidence);
    }
    let position = &runs[0]["world_after_turn"]["position"];
    ensure!(
        !position.is_null() && runs[1]["world_before"]["position"] == *position,
        "position did not persist across reload: {runs:?}"
    );
    ensure!(
        runs[0]["saved_sha256"] != runs[1]["saved_sha256"],
        "second original autosave did not change"
    );
    save(
        &root.join("save-roundtrip.json"),
        json!({
            "original_save_sha256":original,"runs":runs,"original_player_state_reload_verified":true,
            "source_save_unchanged":true,"wine_used":wine,"full_game_verified":false,"native_windows_verified":false
        }),
    )?;
    println!(
        "PASS original player movement, autosave, clean Quit, separate-process Continue and exact position reload twice with source save unchanged"
    );
    Ok(())
}

#[test]
fn optional_media_needs_complete_evidence() -> Result<()> {
    assert_eq!(
        movie_evidence(&json!({}))?,
        json!({"source":"none","verified":false})
    );
    for (field, source) in [
        ("installed_gog_movies_verified", "installed-gog"),
        ("loose_movie_files_verified", "installed"),
        ("cd_image_files_verified", "image"),
    ] {
        let mut report = json!({});
        report[field] = json!(true);
        assert!(movie_evidence(&report).is_err());
        report["movie_video_skip_to_ship_verified"] = json!(true);
        assert!(movie_evidence(&report).is_err());
        report["movie_audio_mixed_verified"] = json!(true);
        assert_eq!(
            movie_evidence(&report)?,
            json!({"source":source,"verified":true})
        );
    }
    assert!(movie_evidence(&json!({"movie_video_skip_to_ship_verified":true})).is_err());
    Ok(())
}
