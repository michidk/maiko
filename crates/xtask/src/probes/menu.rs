use super::*;
#[derive(Parser)]
struct Prepare {
    #[arg(long)]
    sound: bool,
    #[arg(long)]
    redbook: bool,
}
fn symlink_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir(dst)?;
    for item in fs::read_dir(src)? {
        let entry = item?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            symlink_tree(&path, &target)?;
        } else {
            #[cfg(unix)]
            std::os::unix::fs::symlink(path, target)?;
            #[cfg(not(unix))]
            fs::copy(path, target)?;
        }
    }
    Ok(())
}
pub(super) fn prepare(args: &[String]) -> Result<()> {
    let options = Prepare::try_parse_from(args)?;
    let root = Path::new("/work/menu-scenario");
    symlink_tree(Path::new("/game"), root)?;
    let system = root.join("SYSTEM.INI");
    let mut contents = fs::read_to_string(&system)?;
    for (key, enabled) in [("sound", options.sound), ("redbook", options.redbook)] {
        let pattern = regex::Regex::new(&format!(r"(?m)^{key}\s*=.*$"))?;
        ensure!(
            pattern.find_iter(&contents).count() == 1,
            "Expected exactly one {key} entry"
        );
        contents = pattern
            .replace(&contents, format!("{key}={}", u8::from(enabled)))
            .into_owned();
    }
    fs::remove_file(&system)?;
    fs::write(system, contents)?;
    let slot = root.join("SAVEGAME/SAVEGAME.001");
    fs::create_dir_all(&slot)?;
    let save = slot.join("SAVEGAME.SAV");
    if save.is_symlink() || save.exists() {
        fs::remove_file(&save)?;
    }
    let source = "/work/menu-autosave.sav";
    fs::copy(source, &save)?;
    ensure!(hash(save)? == hash(source)?, "Autosave copy mismatch");
    println!(
        "Prepared isolated startup autosave scenario sound={} redbook={}",
        options.sound, options.redbook
    );
    Ok(())
}

#[derive(Parser)]
struct Linux {
    #[arg(long)]
    fresh_start: bool,
}
fn settled(game: &mut Game, name: &str) -> Result<String> {
    let mut previous = None;
    let mut stamp = None;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(18) {
        game.alive()?;
        let latest = game.latest();
        let current = latest.metadata()?.modified()?;
        if Some(current) != stamp {
            let data = fs::read(latest)?;
            if data
                .strip_prefix(b"P6\n1024 768\n255\n")
                .is_some_and(|pixels| pixels.len() == 1024 * 768 * 3)
            {
                let digest = sha(&data);
                println!("Observed book capture {name} {digest}");
                if previous.as_ref() == Some(&digest) {
                    fs::write(game.frame_path(name), data)?;
                    return Ok(digest);
                }
                previous = Some(digest);
                stamp = Some(current);
            }
        }
        pause(50);
    }
    bail!("Book did not settle before {name}")
}

pub(super) fn linux(args: &[String]) -> Result<()> {
    let fresh = Linux::try_parse_from(args)?.fresh_start;
    clean_frames()?;
    let root = Path::new(WORK);
    let exe = root.join("redguard-native");
    let mut game = Game::launch(
        Command::new(&exe)
            .args(["--game-dir", "/work/menu-scenario"])
            .env("RG_CAPTURE_DIR", root),
        root,
        "linux-menu",
        false,
        500,
    )?;
    let start = Instant::now();
    while !game.log()?.contains("CLIP entry=7") {
        game.alive()?;
        ensure!(
            start.elapsed() < Duration::from_secs(40),
            "Book initialization timed out"
        );
        pause(100);
    }
    pause(3000);
    game.focus(5)?;
    game.ready(20)?;
    let available = game.book.available()?;
    if fresh {
        ensure!(!available, "Continue available without valid autosave");
        ensure!(
            game.book.entry(false)? == (10, false),
            "Fresh book must select New Game"
        );
        game.press("Escape", 150)?;
        game.ready(20)?;
        ensure!(
            game.book.entry(false)? == (10, false),
            "Fresh Escape must remain in book"
        );
    }
    let before = settled(&mut game, "before")?;
    game.select(4)?;
    pause(3000);
    let options = settled(&mut game, "options")?;
    game.press("Escape", 150)?;
    pause(3000);
    let returned = settled(&mut game, "return")?;
    ensure!(
        before != options && options != returned,
        "Options frame did not change"
    );
    game.quit()?;
    let log = game.log()?;
    ensure!(
        !log.contains("BLOCKED")
            && log.contains("reason=original-dos-termination status=0")
            && log.contains("Native Glide window 1024x768 opened=1"),
        "Unexpected menu log"
    );
    save(
        root.join("linux-menu-verification.json"),
        &json!({"exe_sha256":hash(exe)?,"wine_used":false,"original_quit_exit":0,
        "keyboard_events":"X11 XTest through winit","menu_navigation_exercised":true,
        "captured_frame_sha256":{"before":before,"options":options,"return":returned},
        "startup_continue_available":available,"fresh_start_escape_verified":fresh,"fresh_start_new_selected_verified":fresh,
        "capture_settle":"two successive complete matching back buffers","visual_review_required":true,"native_windows_verified":false}),
    )
}
pub(super) fn startup(args: &[String]) -> Result<()> {
    ensure!(args.len() == 1, "Unexpected startup override arguments");
    let root = Path::new(WORK);
    let scenario = root.join("override-scenario");
    let ini = fs::read_to_string(scenario.join("MENU.INI"))?;
    let mut general = false;
    let mut ignore = None;
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            general = line == "[general]";
        }
        if general
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("ignore_autosave")
        {
            ignore = Some(value.trim());
        }
    }
    ensure!(
        ignore == Some("1") && !scenario.join("SAVEGAME/SAVEGAME.001/SAVEGAME.SAV").exists(),
        "Invalid override scenario"
    );
    let began = Instant::now();
    let exe = root.join("redguard-native");
    let mut game = Game::launch(
        Command::new(&exe)
            .arg("--game-dir")
            .arg(scenario)
            .args(["--user-dir", "/work/override-user"]),
        root,
        "startup-override",
        false,
        500,
    )?;
    loop {
        ensure!(
            began.elapsed() < Duration::from_secs(45),
            "Original direct-world startup timed out"
        );
        game.alive()?;
        if let Ok(snapshot) = game.book.snapshot() {
            ensure!(
                snapshot["ui_mode"] != 30,
                "Override unexpectedly entered startup book"
            );
            if snapshot["ui_mode"] == 31 && snapshot["selected"] != "0x0" {
                break;
            }
        }
        pause(50);
    }
    game.focus(5)?;
    pause(1000);
    game.press("Escape", 150)?;
    game.quit()?;
    let log = game.log()?;
    ensure!(
        !log.to_uppercase().contains(r"OPEN D:\INTRO.SMK") && !log.contains("BLOCKED"),
        "Unexpected startup log"
    );
    save(
        root.join("startup-override.json"),
        &json!({"exe_sha256":hash(exe)?,"ignore_autosave_direct_start_verified":true,
        "original_quit_exit":0,"elapsed_seconds":began.elapsed().as_secs_f64(),"wine_used":false,"native_windows_verified":false}),
    )
}
