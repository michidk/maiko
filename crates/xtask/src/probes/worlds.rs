//! Exercise original console loads and island activation through X11 keys.
use super::*;
use std::collections::HashSet;
use std::time::SystemTime;

// ENTCAVE has a proximity trigger and no prompt at its marker.
const DOORS: [(&str, u32, &str); 8] = [
    ("ENTTAVE1", 8, "tavern.rgm"),
    ("ENTGERR1", 21, "gerricks.rgm"),
    ("ENTROLL1", 16, "rollos.rgm"),
    ("ENTBELL1", 0, "belltowr.rgm"),
    ("ENTHARB1", 22, "harbtowr.rgm"),
    ("ENTJFFE1", 14, "jffers.rgm"),
    ("ENTOBSRV", 6, "observe.rgm"),
    ("ENTCATA1", 45, "catacomb.rgm"),
];

#[derive(Parser)]
struct Options {
    #[arg(long, default_value = "/work")]
    root: PathBuf,
    #[arg(long, default_value = "/work/island-reload-scenario")]
    game_dir: PathBuf,
    #[arg(long)]
    user_dir: PathBuf,
    #[arg(long)]
    label: Option<String>,
    #[arg(long, default_value_t = 20)]
    seconds: u64,
    #[arg(long, value_delimiter = ',')]
    worlds: Vec<u32>,
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
}

fn world_maps(a: &Options) -> Result<Vec<(u32, String)>> {
    let mut ini = a.game_dir.join("WORLD.INI");
    if !ini.exists() {
        ini = "/game/WORLD.INI".into();
    }
    let bytes = fs::read(ini)?;
    let mut worlds = vec![];
    for caps in regex::Regex::new(r"world_map\[(\d+)\]=(\S+)")?
        .captures_iter(&String::from_utf8_lossy(&bytes))
    {
        let number = caps[1].parse()?;
        // World 99 raises the game's own "Bad world number" error.
        if number < 32 && (a.worlds.is_empty() || a.worlds.contains(&number)) {
            worlds.push((
                number,
                caps[2].rsplit(['/', '\\']).next().unwrap().to_lowercase(),
            ));
        }
    }
    Ok(worlds)
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let a = Options::try_parse_from(args)?;
    let doors = args[0] == "probe-island-doors";
    ensure!(
        !a.user_dir.try_exists()?,
        "Use a fresh isolated user directory"
    );
    ensure!(
        if doors {
            a.worlds.is_empty()
        } else {
            a.only.is_empty()
        },
        "Wrong world or door filter"
    );
    let label = a.label.as_deref().unwrap_or(if doors {
        "island-doors"
    } else {
        "world-wander"
    });
    ensure!(
        Path::new(label)
            .file_name()
            .is_some_and(|part| part == label),
        "Invalid output label"
    );
    let exe = a.root.join("redguard-native");
    let mut report = json!({"full_game_verified":false,"native_windows_verified":false,"wine_used":false,
        "driver_sha256":hash(std::env::current_exe()?)?,"exe_sha256":hash(&exe)?});
    let worlds = if doors {
        vec![]
    } else {
        report["seconds_per_world"] = json!(a.seconds);
        world_maps(&a)?
    };
    let mut game = Game::launch(
        Command::new(exe)
            .arg("--game-dir")
            .arg(&a.game_dir)
            .arg("--user-dir")
            .arg(&a.user_dir)
            .env("RG_CAPTURE_DIR", &a.root),
        &a.root,
        label,
        false,
        if doors { 200 } else { 150 },
    )?;
    let mut entries = vec![];
    let result = (|| -> Result<()> {
        game.focus(30)?;
        game.ready(40)?;
        game.select(-1)?;
        game.wait_world()?;
        if doors {
            for (name, marker, dest) in DOORS {
                if !a.only.is_empty() && !a.only.iter().any(|entry| entry == name) {
                    continue;
                }
                let mut entry = json!({"door":name,"marker":marker,"destination":dest});
                let result = door(&mut game, name, marker, dest, &mut entry);
                entry["ok"] = json!(result.is_ok());
                if let Err(error) = result {
                    entry["error"] = json!(format!("{error:#}"));
                    if game.running()?
                        && let Ok(data) = game.frame()
                    {
                        let _ = fs::write(game.frame_path(&format!("{name}-failed")), data);
                    }
                }
                entries.push(entry);
                if !game.running()? {
                    break;
                }
            }
        } else {
            // Original cheat prevents hostile actors and hazards ending the test.
            game.console("drevil")?;
            report["death_prevented"] = json!(true);
            for (number, map) in worlds {
                let mut entry = json!({"world":number,"map":map});
                let result = wander(&mut game, number, &map, a.seconds, &mut entry);
                entry["ok"] = json!(result.is_ok());
                if let Err(error) = result {
                    entry["error"] = json!(format!("{error:#}"));
                    entry["exited"] = json!(!game.running()?);
                }
                println!("{entry}");
                let died = entry["died"] == true;
                entries.push(entry);
                if !game.running()? {
                    break;
                }
                if died {
                    let _ = game.console("load 1,0,0").and_then(|_| game.wait_world());
                }
            }
        }
        Ok(())
    })();
    if game.running()? {
        let _ = Command::new("kill")
            .args(["-TERM", &game.child.0.id().to_string()])
            .status();
    }
    report["exit"] = json!(game.wait_exit(10).ok());
    report["all_ok"] =
        json!(result.is_ok() && !entries.is_empty() && entries.iter().all(|e| e["ok"] == true));
    report[if doors { "doors" } else { "worlds" }] = Value::Array(entries);
    save(a.root.join(format!("{label}.json")), &report)?;
    result
}

impl Game {
    fn player(&self) -> Result<(usize, Value, bool)> {
        for _ in 0..10 {
            if let Ok(snapshot) = self.book.snapshot()
                && let Some(actors) = snapshot["actors"].as_array()
                && let Some(player) = actors.iter().find(|actor| actor["selected"] == true)
            {
                let ready = player["health"].as_u64().unwrap_or(0) > 0
                    && !player["animation"].is_null()
                    && snapshot["ui_mode"] == 31
                    && snapshot["startup_remaining"] == 0;
                return Ok((actors.len(), player.clone(), ready));
            }
            pause(50);
        }
        bail!("No player snapshot")
    }
    fn wait_world(&mut self) -> Result<(usize, Value)> {
        let start = Instant::now();
        let mut since = None;
        while start.elapsed() < Duration::from_secs(60) {
            self.alive()?;
            if let Ok((count, player, true)) = self.player() {
                if since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(1) {
                    return Ok((count, player));
                }
            } else {
                since = None;
            }
            pause(100);
        }
        bail!("World initialization timed out")
    }
    fn frame(&self) -> Result<Vec<u8>> {
        let requested = SystemTime::now();
        let src = self.latest();
        for _ in 0..100 {
            if src
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|stamp| stamp > requested)
            {
                pause(100);
                let bytes = fs::read(src)?;
                ensure!(bytes.len() >= 1024 * 768 * 3, "Incomplete frame");
                return Ok(bytes);
            }
            pause(50);
        }
        bail!("Frame timed out")
    }
    fn console(&self, command: &str) -> Result<()> {
        self.press("F12", 200)?;
        pause(1500);
        // xdotool type drops characters. Send each key separately.
        for ch in command.chars() {
            let raw = ch.to_string();
            let key = match ch {
                ' ' => "space",
                ',' => "comma",
                '*' => "asterisk",
                '_' => "underscore",
                _ => &raw,
            };
            xdo(&["keydown", key])?;
            pause(90);
            xdo(&["keyup", key])?;
            pause(220);
        }
        pause(400);
        self.press("Return", 150)?;
        pause(1200);
        self.press("Escape", 200)?;
        pause(1000);
        Ok(())
    }
    fn opens(&self, map: &str) -> Result<usize> {
        Ok(self.log()?.to_lowercase().matches(map).count())
    }
    fn opened(&mut self, map: &str, before: usize, seconds: u64) -> Result<bool> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            self.alive()?;
            if self.opens(map)? > before {
                return Ok(true);
            }
            pause(500);
        }
        Ok(self.opens(map)? > before)
    }
}

fn wander(game: &mut Game, number: u32, map: &str, seconds: u64, entry: &mut Value) -> Result<()> {
    let blocked = game.log()?.matches("BLOCKED").count();
    let opens = game.opens(map)?;
    game.console(&format!("load {number},0,0"))?;
    ensure!(game.opened(map, opens, 45)?, "Map never opened");
    let (count, player) = game.wait_world()?;
    entry["start"] = player["position"].clone();
    entry["actors"] = json!(count);
    let moves = [
        ("Up", 1000),
        ("Up", 1000),
        ("Left", 400),
        ("Right", 400),
        ("space", 150),
        ("Control_L", 200),
    ];
    let mut positions = HashSet::new();
    let mut health = vec![];
    let start = Instant::now();
    // Stable per-world input sequence, independent of host random state.
    let mut sequence = MoveSequence::new(number);
    while start.elapsed() < Duration::from_secs(seconds) {
        game.alive()?;
        let (key, hold) = moves[sequence.choose()];
        game.press(key, hold)?;
        if let Ok((_, player, _)) = game.player() {
            let hp = player["health"].as_u64().context("Missing health")?;
            health.push(hp);
            positions.insert(player["position"].clone());
            if hp == 0 {
                break;
            }
        }
    }
    if let Ok(frame) = game.frame() {
        fs::write(game.frame_path(&format!("w{number}")), frame)?;
    }
    game.alive()?;
    let died = health.contains(&0);
    entry["samples"] = json!(health.len());
    entry["min_health"] = json!(health.iter().min());
    entry["died"] = json!(died);
    entry["positions_seen"] = json!(positions.len());
    entry["frozen"] = json!(!health.is_empty() && positions.len() <= 1 && !died);
    ensure!(
        game.log()?.matches("BLOCKED").count() == blocked,
        "Native fault reported"
    );
    Ok(())
}

fn prompt_pixels(rgb: &[u8]) -> usize {
    // Orange activation prompt occupies the bottom-left of the 1024x768 buffer.
    rgb.as_chunks::<{ 1024 * 3 }>()
        .0
        .iter()
        .skip(715)
        .flat_map(|row| row.as_chunks::<3>().0.iter().take(420))
        .filter(|px| px[0] > 200 && px[1] > 120 && px[1] < 230 && px[2] < 90)
        .count()
}
fn mean_luma(rgb: &[u8]) -> f64 {
    let samples: Vec<_> = rgb.iter().step_by(97 * 3).copied().collect();
    let total: f64 = samples
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| f64::from(p[0]) * 0.3 + f64::from(p[1]) * 0.59 + f64::from(p[2]) * 0.11)
        .sum();
    (total * 10.0 / (samples.len() / 3) as f64).round() / 10.0
}
fn door(game: &mut Game, name: &str, marker: u32, dest: &str, entry: &mut Value) -> Result<()> {
    let islands = game.opens("island.rgm")?;
    game.console(&format!("load 1,{marker},0"))?;
    game.opened("island.rgm", islands, 20)?;
    entry["start"] = game.wait_world()?.1;
    if name == "ENTCATA1" {
        game.console("setflag after_catacombs,1")?;
    }
    let before = game.opens(dest)?;
    for turn in 0..14 {
        let data = game.frame()?;
        if prompt_pixels(&data[data.len() - 1024 * 768 * 3..]) > 30 {
            entry["prompt_after_turns"] = json!(turn);
            fs::write(game.frame_path(&format!("{name}-prompt")), data)?;
            break;
        }
        game.press("Right", 300)?;
        pause(500);
    }
    ensure!(
        !entry["prompt_after_turns"].is_null(),
        "Activation prompt never appeared"
    );
    game.press("Control_L", 250)?;
    entry["opened"] = json!(game.opened(dest, before, 60)?);
    ensure!(entry["opened"] == true, "{dest} did not open");
    let (count, player) = game.wait_world()?;
    pause(3000);
    let data = game.frame()?;
    fs::write(game.frame_path(&format!("{name}-arrival")), &data)?;
    let start = Instant::now();
    entry["lockout_cleared_after_s"] = Value::Null;
    while start.elapsed() < Duration::from_secs(20) {
        if game.book.lockout()? == 0 {
            entry["lockout_cleared_after_s"] =
                json!((start.elapsed().as_secs_f64() * 10.0).round() / 10.0);
            break;
        }
        pause(500);
    }
    let here = game.player()?.1;
    game.press("Up", 1500)?;
    pause(500);
    let there = game.player()?.1;
    entry["moved_after_up"] = json!(here["position"] != there["position"]);
    entry["arrival"] = player;
    entry["actors"] = json!(count);
    entry["arrival_mean_luma"] = json!(mean_luma(&data[data.len() - 1024 * 768 * 3..]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orange_prompt_region() {
        let mut frame = vec![0; 1024 * 768 * 3];
        for i in [714 * 1024, 715 * 1024, 715 * 1024 + 419, 715 * 1024 + 420] {
            frame[i * 3..i * 3 + 3].copy_from_slice(&[255, 160, 40]);
        }
        assert_eq!(prompt_pixels(&frame), 2);
    }
}

// Preserve the original per-world Random(number).choice sequence. The world 14
// patch evidence in the translation tables depends on these exact inputs.
// MT19937 with a single-word array seed and rejection sampling of three bits.
struct MoveSequence {
    state: [u32; 624],
    index: usize,
}
impl MoveSequence {
    fn new(world: u32) -> Self {
        let mut state = [0u32; 624];
        state[0] = 19650218;
        for i in 1..624 {
            let last = state[i - 1];
            state[i] = (last ^ (last >> 30))
                .wrapping_mul(1812433253)
                .wrapping_add(i as u32);
        }
        let mut i = 1;
        for (rounds, multiplier) in [(624, 1664525), (623, 1566083941)] {
            for _ in 0..rounds {
                let last = state[i - 1];
                state[i] ^= (last ^ (last >> 30)).wrapping_mul(multiplier);
                state[i] = if rounds == 624 {
                    state[i].wrapping_add(world)
                } else {
                    state[i].wrapping_sub(i as u32)
                };
                i += 1;
                if i == 624 {
                    state[0] = state[623];
                    i = 1;
                }
            }
        }
        state[0] = 1 << 31;
        Self { state, index: 0 }
    }
    fn choose(&mut self) -> usize {
        loop {
            let i = self.index;
            self.index = (i + 1) % 624;
            let pair = (self.state[i] & 0x80000000) | (self.state[self.index] & 0x7fffffff);
            let mut word = self.state[(i + 397) % 624] ^ (pair >> 1);
            if pair & 1 != 0 {
                word ^= 0x9908b0df;
            }
            self.state[i] = word;
            word ^= word >> 11;
            word ^= (word << 7) & 0x9d2c5680;
            word ^= (word << 15) & 0xefc60000;
            word ^= word >> 18;
            let choice = (word >> 29) as usize;
            if choice < 6 {
                return choice;
            }
        }
    }
}

#[test]
fn vile_regression_input_sequence() {
    let mut moves = MoveSequence::new(14);
    for expected in [
        0, 4, 5, 5, 4, 1, 2, 5, 2, 2, 5, 0, 5, 3, 2, 3, 5, 3, 3, 0, 2, 1, 2, 2, 2, 2, 5, 5, 4, 1,
        1, 4, 5, 5, 2, 1, 0, 5, 0, 0,
    ] {
        assert_eq!(moves.choose(), expected);
    }
}
