//! Bounded X11 and Wine regressions. Only read game memory; send input through the window.
use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

mod gameplay;
mod host;
mod memory;
mod menu;
mod traces;
mod worlds;
pub use host::{movie_bundle, scenarios};

pub fn run(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("prepare-menu-scenario") => menu::prepare(args),
        Some("check-linux-menu") => menu::linux(args),
        Some("check-startup-override") => menu::startup(args),
        Some("probe-gameplay") => gameplay::run(args),
        Some("probe-world-wander" | "probe-island-doors") => worlds::run(args),
        _ => bail!("Unknown probe"),
    }
}

const WORK: &str = "/work";
const WINE: &str = "/usr/lib/wine/wine64";

fn sha(data: &[u8]) -> String {
    maiko_patcher::image::hash(data)
}
fn hash(path: impl AsRef<Path>) -> Result<String> {
    Ok(sha(&fs::read(path)?))
}
fn pause(ms: u64) {
    thread::sleep(Duration::from_millis(ms))
}
fn save(path: impl AsRef<Path>, report: &Value) -> Result<()> {
    let output = serde_json::to_string_pretty(report)?;
    fs::write(path, format!("{output}\n"))?;
    println!("{output}");
    Ok(())
}
fn clean_frames() -> Result<()> {
    for item in fs::read_dir(WORK)? {
        let path = item?.path();
        if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("game-frame-")
            && path.extension().is_some_and(|ext| ext == "ppm")
        {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
fn xdo(args: &[&str]) -> Result<()> {
    ensure!(
        Command::new("timeout")
            .args(["5", "xdotool"])
            .args(args)
            .status()?
            .success(),
        "xdotool {args:?} failed"
    );
    Ok(())
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

struct Game {
    child: Process,
    root: PathBuf,
    prefix: PathBuf,
    wine: bool,
    gap: u64,
    book: memory::Book,
}

impl Game {
    fn launch(
        command: &mut Command,
        root: &Path,
        label: &str,
        wine: bool,
        gap: u64,
    ) -> Result<Self> {
        let prefix = root.join(label);
        let log = File::create(prefix.with_extension("log"))?;
        let child = Process(
            command
                .env("LIBGL_ALWAYS_SOFTWARE", "1")
                .stdout(log.try_clone()?)
                .stderr(log)
                .spawn()?,
        );
        let symbols = root.join(if wine {
            "native-symbols.txt"
        } else {
            "linux-symbols.txt"
        });
        let book = memory::Book::new(child.0.id(), &symbols)?;
        Ok(Self {
            child,
            book,
            root: root.into(),
            prefix,
            wine,
            gap,
        })
    }
    fn running(&mut self) -> Result<bool> {
        Ok(self.child.0.try_wait()?.is_none())
    }
    fn alive(&mut self) -> Result<()> {
        ensure!(self.running()?, "Game ended unexpectedly");
        Ok(())
    }
    fn focus(&mut self, seconds: u64) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            self.alive()?;
            let result = Command::new("timeout")
                .args([
                    "5",
                    "xdotool",
                    "search",
                    "--name",
                    "^TESA: Redguard \\(Maiko v",
                ])
                .output()?;
            if result.status.success()
                && let Some(id) = std::str::from_utf8(&result.stdout)?.lines().next()
            {
                return xdo(&["windowfocus", "--sync", id]);
            }
            pause(100);
        }
        bail!("Native window creation timed out")
    }
    fn log(&self) -> Result<String> {
        Ok(String::from_utf8_lossy(&fs::read(self.prefix.with_extension("log"))?).into_owned())
    }
    fn latest(&self) -> PathBuf {
        self.root.join("game-frame-latest.ppm")
    }
    fn frame_path(&self, name: &str) -> PathBuf {
        self.root.join(format!(
            "{}-{name}.ppm",
            self.prefix.file_name().unwrap().to_string_lossy()
        ))
    }
    fn capture(&self, name: &str) -> Result<()> {
        fs::copy(self.latest(), self.frame_path(name))?;
        Ok(())
    }

    fn press(&self, key: &str, hold: u64) -> Result<()> {
        self.observe(key, hold, None)
    }
    fn observe(&self, key: &str, hold: u64, mut samples: Option<&mut Vec<Value>>) -> Result<()> {
        let mut sample_for = |ms| -> Result<()> {
            if let Some(output) = samples.as_mut() {
                let until = Instant::now() + Duration::from_millis(ms);
                while Instant::now() < until {
                    output.push(self.book.state()?);
                    pause(40);
                }
            } else {
                pause(ms)
            }
            Ok(())
        };
        if self.wine {
            let name = if key == "Return" {
                "enter".into()
            } else {
                key.to_lowercase()
            };
            let mut helper = Process(
                wine_command()
                    .args(["/work/menu-keys.exe", &name, &hold.to_string()])
                    .spawn()?,
            );
            let start = Instant::now();
            loop {
                if let Some(code) = helper.0.try_wait()? {
                    ensure!(code.success(), "Wine input helper failed");
                    break;
                }
                ensure!(
                    start.elapsed() < Duration::from_secs(10),
                    "Input helper timed out"
                );
                sample_for(40)?;
            }
        } else {
            xdo(&["keydown", key])?;
            let result = sample_for(hold);
            xdo(&["keyup", key])?;
            result?;
        }
        sample_for(self.gap)
    }
    fn ready(&mut self, seconds: u64) -> Result<()> {
        memory::wait_ready(
            Duration::from_secs(seconds),
            || Ok(self.child.0.try_wait()?.is_none()),
            || self.book.ready(),
        )
    }
    fn select(&mut self, action: i32) -> Result<()> {
        self.ready(20)?;
        for _ in 0..8 {
            if self.book.entry(false)? == (action, false) {
                return self.press("Return", 150);
            }
            self.press("Up", 150)?;
        }
        bail!("Original main action {action} unavailable")
    }
    fn wait_exit(&mut self, seconds: u64) -> Result<i32> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            if let Some(status) = self.child.0.try_wait()? {
                #[cfg(unix)]
                {
                    use std::os::unix::process::ExitStatusExt;
                    return Ok(status
                        .code()
                        .unwrap_or_else(|| -status.signal().unwrap_or_default()));
                }
                #[cfg(not(unix))]
                return Ok(status.code().unwrap_or(-1));
            }
            pause(50);
        }
        bail!("Game exit timed out")
    }
    fn quit(&mut self) -> Result<()> {
        self.select(-2)?;
        ensure!(self.wait_exit(15)? == 0, "Original Quit failed");
        Ok(())
    }
}
fn wine_command() -> Command {
    let mut command = Command::new(WINE);
    command.env("WINEDEBUG", "-all").env(
        "WINEPREFIX",
        std::env::var_os("WINEPREFIX").unwrap_or_else(|| "/tmp/rg-wine".into()),
    );
    command
}
