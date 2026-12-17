use super::*;
use crate::build::copy_out;

pub fn movie_bundle(install: &Path, mount_root: &Path) -> Result<PathBuf> {
    let root = install.canonicalize()?;
    for directory in root.ancestors().take(2) {
        let mut candidate = None;
        for entry in fs::read_dir(directory)? {
            let item = entry?;
            if item
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("game.gog")
                && item.path().is_file()
            {
                ensure!(
                    candidate.is_none(),
                    "Ambiguous GOG movie data in {}",
                    directory.display()
                );
                candidate = Some(item.path().canonicalize()?);
            }
        }
        if let Some(path) = candidate {
            ensure!(
                path.starts_with(mount_root),
                "Docker movie data must resolve under {}",
                mount_root.display()
            );
            return Ok(path);
        }
    }
    bail!("No installed GOG movie data beside the selected game folder")
}

struct Runner<'a> {
    name: &'a str,
    output: &'a Path,
    wine: bool,
}
impl Runner<'_> {
    fn docker(&self, pcm: bool) -> Command {
        let mut command = Command::new("docker");
        command.arg("exec");
        if pcm {
            command.args(["-e", "RG_MOVIE_PCM_CAPTURE=/work/movie-source.pcm"]);
        }
        command.arg(self.name);
        command
    }
    fn probe(&self, label: &str, seconds: u64, args: &[&str], suffixes: &[&str]) -> Result<Value> {
        let mut command = self.docker(!self.wine && label == "movie");
        command
            .args([
                "timeout",
                "-k",
                "5",
                &seconds.to_string(),
                "xvfb-run",
                "-a",
                "/usr/local/bin/xtask",
            ])
            .args(args);
        if self.wine {
            command.arg("--wine");
        }
        let log = File::create(self.output.join(format!("{label}-runner.log")))?;
        let result = command.stdout(log.try_clone()?).stderr(log).status()?;
        // Export partial evidence even on error. Captures depend on the selected input sequence.
        let source = if label == "movie" {
            "gameplay-new"
        } else {
            label
        };
        let mut report = None;
        for suffix in suffixes {
            let target = self.output.join(format!("{label}{suffix}"));
            if copy_out(self.name, &format!("/work/{source}{suffix}"), &target).is_ok()
                && *suffix == ".json"
            {
                report = Some(serde_json::from_slice(&fs::read(target)?)?);
            }
        }
        ensure!(
            result.success(),
            "{label} failed, inspect exported evidence"
        );
        report.context("No probe report")
    }
}

pub fn scenarios(
    name: &str,
    output: &Path,
    options: &crate::desktop::Args,
    wine: bool,
    report: &mut Value,
) -> Result<()> {
    let runner = Runner { name, output, wine };
    if let Some(gameplay) = options.gameplay.as_deref() {
        let seconds = options.gameplay_seconds.to_string();
        let mut reports = json!({});
        for action in ["continue", "new"] {
            if gameplay != "both" && gameplay != action {
                continue;
            }
            let mut probe = vec!["probe-gameplay", "--action", action, "--seconds", &seconds];
            if action == "continue" && options.world_controls {
                probe.push("--controls");
            }
            if options.exercise && (gameplay != "both" || action == "new") {
                probe.push("--exercise");
            }
            if action == "continue" && options.modal_ui {
                probe.push("--modal-ui");
            }
            let user = format!("/work/gameplay-{action}-user");
            if options.writable_gameplay {
                probe.extend(["--user-dir", &user]);
            }
            reports[action] = runner.probe(
                &format!("gameplay-{action}"),
                options.gameplay_seconds as u64 + 60,
                &probe,
                &[
                    ".log",
                    ".json",
                    "-menu.ppm",
                    "-latest.ppm",
                    "-world-before.ppm",
                    "-world-after.ppm",
                    "-world-book.ppm",
                    "-inventory.ppm",
                    "-inventory-close.ppm",
                    "-sword.ppm",
                    "-attack.ppm",
                    "-attack-2.ppm",
                    "-attack-3.ppm",
                    "-jump.ppm",
                    "-logbook.ppm",
                    "-logbook-close.ppm",
                    "-map.ppm",
                    "-map-close.ppm",
                ],
            )?;
        }
        ensure!(
            !reports.as_object().unwrap().is_empty(),
            "Unknown gameplay action"
        );
        report[if wine {
            "wine_gameplay_probes"
        } else {
            "gameplay_probes"
        }] = reports;
        if !wine {
            report["status"] = json!("linux_menu_passed_gameplay_probed");
        }
    }
    if options.save_roundtrip {
        runner.probe(
            "save-roundtrip",
            220,
            &["check-save-roundtrip"],
            &[".json", "-1.log", "-2.log", "-1.json", "-2.json"],
        )?;
        report[if wine {
            "wine_original_save_reload_verified"
        } else {
            "linux_original_save_reload_verified"
        }] = json!(true);
    }
    if options.movie_skip {
        if wine && options.installed_gog {
            ensure!(
                runner
                    .docker(false)
                    .args(["ln", "-s", "/media/game.gog", "/work/game.gog"])
                    .status()?
                    .success(),
                "Could not stage GOG data"
            );
        }
        let mut probe = vec![
            "probe-gameplay",
            "--action",
            "new",
            "--movie-skip",
            "--seconds",
            "50",
            "--user-dir",
            "/work/movie-user",
        ];
        if options.cd_image.is_some() {
            probe.extend(["--cd-image", "/media/game.gog"]);
        }
        report["movie_probe"] = runner.probe(
            "movie",
            100,
            &probe,
            &[
                ".json",
                ".log",
                "-movie-skip-0.ppm",
                "-movie-skip-1.ppm",
                "-movie-skip-2.ppm",
                "-movie-skip-3.ppm",
            ],
        )?;
        report["movie_video_skip_to_ship_verified"] = json!(true);
        let mixed = report["movie_probe"]["movie_audio_mixed_verified"] == true;
        report["movie_audio_mixed_verified"] = json!(mixed);
        ensure!(
            !options.sound || mixed,
            "Movie audio did not mix nonzero PCM while video advanced"
        );
        report["movie_audio_verified"] = json!(false);
        report["cd_image_files_verified"] = json!(options.cd_image.is_some());
        report["installed_gog_movies_verified"] = json!(options.installed_gog);
        if options.installed_gog {
            ensure!(
                fs::read_to_string(output.join("movie.log"))?
                    .contains("GOG movies: using bundled installed data"),
                "Movie probe did not discover installed GOG data"
            );
        }
        if !wine && options.sound {
            let log = File::create(output.join("movie-pcm-reference.log"))?;
            ensure!(
                runner
                    .docker(false)
                    .args(["/usr/local/bin/xtask", "check-movie-pcm"])
                    .stdout(log.try_clone()?)
                    .stderr(log)
                    .status()?
                    .success(),
                "Movie PCM reference failed"
            );
            copy_out(
                name,
                "/work/movie-pcm-reference.json",
                &output.join("movie-pcm-reference.json"),
            )?;
            report["original_movie_pcm_reference_verified"] = json!(true);
        }
    }
    Ok(())
}
