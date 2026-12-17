use super::*;

#[derive(Parser)]
#[command(group(clap::ArgGroup::new("mode").args(["controls","exercise","modal_ui","movie_skip","jump_cycle"])))]
struct Options {
    #[arg(long, default_value = "/work")]
    runtime_dir: PathBuf,
    #[arg(long, default_value = "/work/menu-scenario")]
    game_dir: String,
    #[arg(long)]
    cd_image: Option<String>,
    #[arg(long,default_value="continue",value_parser=["continue","new"])]
    action: String,
    #[arg(long)]
    fresh_start: bool,
    #[arg(long, default_value_t = 30.0)]
    seconds: f64,
    #[arg(long)]
    wine_game_dir: Option<String>,
    #[arg(long)]
    wine: bool,
    #[arg(long)]
    controls: bool,
    #[arg(long)]
    uncaptured: bool,
    #[arg(long)]
    jump_cycle: bool,
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u8).range(1..=5))]
    jump_count: u8,
    #[arg(long,requires_all=["jump_cycle","wine"])]
    window_close: bool,
    #[arg(long)]
    movie_skip: bool,
    #[arg(long, default_value_t = 2.0)]
    movie_lead_seconds: f64,
    #[arg(long)]
    modal_ui: bool,
    #[arg(long)]
    exercise: bool,
    #[arg(long)]
    user_dir: Option<String>,
}
impl Options {
    fn validate(&self) -> Result<()> {
        ensure!(
            (0.0..=10.0).contains(&self.movie_lead_seconds),
            "Invalid movie lead time"
        );
        ensure!(
            !self.controls || self.action == "continue",
            "Controls require Continue"
        );
        ensure!(
            !self.fresh_start || self.action == "new",
            "Fresh start requires New Game"
        );
        ensure!(
            self.jump_count == 1 || self.jump_cycle,
            "Multiple jumps require --jump-cycle"
        );
        Duration::try_from_secs_f64(self.seconds)?;
        Ok(())
    }
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let options = Options::try_parse_from(args)?;
    options.validate()?;
    // Serialize all captures before touching shared files.
    let lock = File::create("/tmp/redguard-game-probe.lock")?;
    lock.try_lock()
        .context("Another gameplay probe is active")?;
    let root = Path::new(WORK);
    let label = format!("gameplay-{}", options.action);
    let wine = options.wine;
    let exe = options.runtime_dir.canonicalize()?.join(if wine {
        "maiko.exe"
    } else {
        "redguard-native"
    });
    let mut report = json!({"action":options.action,"full_game_verified":false,"wine_used":wine,
        "native_windows_verified":false,"exe_sha256":hash(&exe)?});
    let path = |value: &str| {
        if wine {
            format!("Z:{}", value.replace('/', "\\"))
        } else {
            value.to_string()
        }
    };
    let mut command = if wine {
        let mut command = wine_command();
        command.arg(&exe);
        command
    } else {
        Command::new(&exe)
    };
    let game = if wine {
        options
            .wine_game_dir
            .clone()
            .unwrap_or_else(|| path(&options.game_dir))
    } else {
        options.game_dir.clone()
    };
    command.args(["--game-dir", &game]);
    if let Some(user) = &options.user_dir {
        command.arg("--user-dir").arg(path(user));
        report["writable_user_storage"] = json!(true);
    }
    if let Some(cd) = &options.cd_image {
        command.arg("--cd-image").arg(path(cd));
        report["cd_image_requested"] = json!(true);
    }
    if options.uncaptured {
        command.env_remove("RG_CAPTURE_DIR");
    } else {
        command.env("RG_CAPTURE_DIR", path(WORK));
    }
    clean_frames()?;
    let began = Instant::now();
    let mut peak = 0;
    let result = (|| -> Result<()> {
        let mut game = Game::launch(&mut command, root, &label, wine, 500)?;
        observe(&mut game, &options, &mut report, &mut peak)
    })();
    if let Err(error) = &result {
        report["harness_error"] = json!(format!("{error:#}"));
    }
    let latest = root.join("game-frame-latest.ppm");
    if latest.exists() {
        fs::copy(latest, root.join(format!("{label}-latest.ppm")))?;
    }
    report["elapsed_seconds"] = json!(began.elapsed().as_secs_f64());
    report["peak_rss_kib"] = json!(peak);
    report["blocked"] =
        json!(fs::read_to_string(root.join(format!("{label}.log")))?.contains("BLOCKED"));
    save(root.join(format!("{label}.json")), &report)?;
    result
}

fn observe(game: &mut Game, a: &Options, r: &mut Value, peak: &mut u64) -> Result<()> {
    if !a.wine {
        game.focus(40)?;
    }
    game.ready(40)?;
    r["startup_book_before_input_verified"] = json!(true);
    r["startup_continue_available"] = json!(game.book.available()?);
    ensure!(
        !a.fresh_start || r["startup_continue_available"] == false,
        "Continue available without valid autosave"
    );
    if !a.uncaptured {
        game.capture("menu")?;
    }
    game.select(if a.action == "new" { 10 } else { -1 })?;
    r["selection_sent"] = json!(true);
    let started = Instant::now();
    let mut world = None;
    let mut completed = false;
    let scripted = a.controls || a.jump_cycle || a.modal_ui || a.exercise;
    while game.running()? && started.elapsed() < Duration::from_secs_f64(a.seconds) {
        if a.movie_skip {
            let state = game.book.movie()?;
            r["movie_last_seen"] = state.clone();
            if state["handle"] != 0 && state["width"] == 640 && state["height"] == 240 {
                movie(game, a, r, state)?;
                completed = true;
                break;
            }
        }
        let status = fs::read_to_string(format!("/proc/{}/status", game.child.0.id()))?;
        for line in status
            .lines()
            .filter_map(|line| line.strip_prefix("VmRSS:"))
        {
            *peak = (*peak).max(
                line.split_whitespace()
                    .next()
                    .context("Missing RSS")?
                    .parse()?,
            );
        }
        if scripted
            && !game.book.state()?.is_null()
            && world.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(4)
        {
            if a.jump_cycle {
                jumps(game, a, r)?;
            }
            if a.controls {
                controls(game, r)?;
            }
            if a.modal_ui || a.exercise {
                inputs(game, a, r)?;
            }
            completed = true;
            break;
        }
        pause(200);
    }
    ensure!(
        completed || !(scripted || a.movie_skip),
        "Requested probe sequence was not reached"
    );
    let running = game.running()?;
    r["natural_exit"] = if running {
        Value::Null
    } else {
        json!(game.wait_exit(1)?)
    };
    r["observation_timeout"] = json!(running && !a.exercise);
    if running {
        r["intentional_termination_reason"] = json!(if a.exercise {
            "exercise_complete"
        } else {
            "observation_deadline"
        });
    }
    Ok(())
}

fn controls(game: &mut Game, r: &mut Value) -> Result<()> {
    r["world_before"] = game.book.state()?;
    game.capture("world-before")?;
    game.press("Up", 2000)?;
    pause(2000);
    r["world_after_walk"] = game.book.state()?;
    let before = &r["world_before"]["position"];
    let after = &r["world_after_walk"]["position"];
    ensure!(
        before.is_array() && after.is_array() && (before[0] != after[0] || before[2] != after[2]),
        "Original player did not move horizontally"
    );
    r["world_movement_verified"] = json!(true);
    game.capture("world-after")?;
    game.press("Right", 1000)?;
    pause(2000);
    r["world_after_turn"] = game.book.state()?;
    game.press("Escape", 600)?;
    game.ready(20)?;
    game.capture("world-book")?;
    game.quit()?;
    r["world_controls_verified"] = json!(true);
    Ok(())
}

fn inputs(game: &mut Game, a: &Options, r: &mut Value) -> Result<()> {
    let (snapshots, steps): (&str, &[(&str, &str, u64, u64)]) = if a.modal_ui {
        let user = a
            .user_dir
            .as_ref()
            .context("Modal fixture requires --user-dir")?;
        fs::write(
            Path::new(user).join("LOGBOOK.TXT"),
            "7,Native compatibility interface test\n",
        )?;
        r["synthetic_logbook_entry"] = json!(true);
        (
            "modal_snapshots",
            &[
                ("logbook", "l", 150, 3000),
                ("logbook-close", "Escape", 600, 3000),
                ("map", "m", 600, 3000),
                ("map-close", "Escape", 600, 3000),
            ],
        )
    } else {
        (
            "exercise_snapshots",
            &[
                ("inventory", "i", 150, 2000),
                ("inventory-close", "i", 150, 2000),
                ("sword", "s", 150, 2000),
                ("attack", "Control_L", 400, 1000),
                ("attack-2", "Control_L", 400, 1000),
                ("attack-3", "Control_L", 400, 1000),
                ("jump", "space", 200, 2000),
            ],
        )
    };
    r[snapshots] = json!([{"step":"initial","state":game.book.state()?}]);
    for &(label, key, hold, delay) in steps {
        if label == "map-close" && r["map_open_observed"] != true {
            continue;
        }
        let mut samples = vec![];
        game.observe(key, hold, a.exercise.then_some(&mut samples))?;
        pause(delay);
        if a.exercise {
            r["action_observations"][label] = Value::Array(samples);
        }
        game.alive()?;
        let state = game.book.state()?;
        r[snapshots]
            .as_array_mut()
            .unwrap()
            .push(json!({"step":label,"state":state}));
        game.capture(label)?;
        if label == "map" {
            r["map_open_observed"] = json!(game.log()?.contains(r"OPEN SYSTEM\MAPMAP.GXA"));
        }
        let expected = match label {
            "inventory" => 28,
            "logbook" => 30,
            "inventory-close" | "logbook-close" => 31,
            _ => continue,
        };
        ensure!(
            state["ui_mode"] == expected,
            "Unexpected UI mode during {label}"
        );
    }
    if a.modal_ui {
        r["map_open_observed"] = json!(game.log()?.contains(r"OPEN SYSTEM\MAPMAP.GXA"));
        game.press("Escape", 600)?;
        game.quit()?;
        r["modal_ui_verified"] = json!(true);
    } else {
        let heights = r["action_observations"]["jump"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["position"][1].as_i64())
            .collect::<std::collections::HashSet<_>>();
        r["jump_vertical_motion_observed"] = json!(heights.len() > 1);
        r["exercise_inputs_delivered"] = json!(true);
        r["visual_review_required"] = json!(true);
    }
    Ok(())
}

fn jumps(game: &mut Game, a: &Options, r: &mut Value) -> Result<()> {
    r["jump_cycles"] = json!([]);
    for trial in 0..a.jump_count {
        let mut samples = vec![game.book.state()?];
        game.observe("space", 150, Some(&mut samples))?;
        let start = Instant::now();
        while game.running()? && start.elapsed() < Duration::from_secs(8) {
            let sample = game.book.state()?;
            if !sample.is_null() {
                samples.push(sample);
            }
            pause(40);
        }
        if trial == 0 {
            r["jump_samples"] = json!(samples);
        }
        r["jump_cycles"]
            .as_array_mut()
            .unwrap()
            .push(json!({"trial":trial+1,"samples":samples}));
        game.alive()?;
        let assessment = traces::assess_jump(&samples)?;
        r["jump_cycles"][trial as usize]["assessment"] = assessment.clone();
        ensure!(
            assessment["landed"] == true,
            "Jump must rise, descend and land after release: {assessment}"
        );
    }
    for key in [
        "jump_ascent_observed",
        "jump_descent_observed",
        "jump_landed_observed",
    ] {
        r[key] = json!(true);
    }
    r["repeated_jumps_verified"] = json!(a.jump_count > 1);
    if a.window_close {
        game.press("close", 150)?;
        r["window_close_exit"] = json!(game.wait_exit(15)?);
        ensure!(r["window_close_exit"] == 0, "Window close failed");
        r["window_close_verified"] = json!(true);
    } else {
        game.press("Escape", 150)?;
        game.quit()?;
    }
    r["jump_cycle_verified"] = json!(true);
    Ok(())
}

fn movie(game: &mut Game, a: &Options, r: &mut Value, state: Value) -> Result<()> {
    r["movie_snapshots"] = json!([state]);
    r["movie_open_observed"] = json!(true);
    thread::sleep(Duration::from_secs_f64(a.movie_lead_seconds));
    r["movie_uninterrupted_lead_seconds"] = json!(a.movie_lead_seconds);
    for index in 0..4 {
        game.press("Escape", 600)?;
        pause(2000);
        game.alive()?;
        r["movie_snapshots"]
            .as_array_mut()
            .unwrap()
            .push(game.book.movie()?);
        game.capture(&format!("movie-skip-{index}"))?;
    }
    let snapshots = r["movie_snapshots"].as_array().unwrap();
    for (pair, point) in snapshots.windows(2).zip([1508, 4502, 5801]) {
        let frame = pair[1]["frame"].as_u64().unwrap_or_default();
        ensure!(
            pair[1]["handle"] != 0
                && frame >= point
                && frame > pair[0]["frame"].as_u64().unwrap_or_default(),
            "Movie skip did not advance to {point}"
        );
    }
    ensure!(
        snapshots[4]["handle"] == 0,
        "Original movie handle remained open"
    );
    let mixed = snapshots[..4].iter().any(|s| {
        s["audio_track"]
            .as_u64()
            .is_some_and(|track| track != u32::MAX as u64)
    }) && ["stream_buffers", "stream_nonzero"]
        .iter()
        .all(|&key| snapshots[3][key].as_u64() > snapshots[0][key].as_u64());
    r["movie_audio_mixed_verified"] = json!(mixed);
    let start = Instant::now();
    let mut ready = None;
    loop {
        ensure!(
            start.elapsed() < Duration::from_secs(30),
            "World warm-up timed out"
        );
        game.alive()?;
        let current = game.book.state()?;
        if current["ui_mode"] == 31
            && current["health"].as_u64().unwrap_or_default() > 0
            && !current["animation_group"].is_null()
            && current["timing"]["loc_1A4624"] == 0
        {
            if ready.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(300) {
                r["world_after_movie"] = current;
                break;
            }
        } else {
            ready = None;
        }
        pause(40);
    }
    r["movie_world_warmup_finished_verified"] = json!(true);
    // Escape during the opening ship scene reloads the world.
    pause(4000);
    game.press("Escape", 600)?;
    let start = Instant::now();
    while game.book.state()?["ui_mode"] != 30 {
        ensure!(
            start.elapsed() < Duration::from_secs(10),
            "Book did not open after movie"
        );
        game.alive()?;
        pause(100);
    }
    r["movie_quit_book_observed"] = json!(true);
    game.quit()?;
    r["movie_skip_to_world_verified"] = json!(true);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_modes() {
        for flags in [
            "--controls --exercise",
            "--window-close",
            "--jump-count 6",
            "--fresh-start",
            "--action new --controls",
            "--movie-lead-seconds 11",
        ] {
            let args = std::iter::once("probe-gameplay").chain(flags.split_whitespace());
            assert!(
                Options::try_parse_from(args)
                    .map_err(anyhow::Error::from)
                    .and_then(|a| a.validate())
                    .is_err()
            );
        }
    }
}
