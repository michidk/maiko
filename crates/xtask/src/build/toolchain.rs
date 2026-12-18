use super::*;
pub const IMAGE: &str = "redguard-recomp-tools:trixie";
pub const LINUX_IMAGE: &str = "redguard-recomp-linux:bookworm";

pub fn mount_root() -> Result<PathBuf> {
    Ok(env::var_os("MAIKO_MOUNT_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".."))
        .canonicalize()?)
}
pub fn is_mountable(path: &Path) -> Result<bool> {
    Ok(path.canonicalize()?.starts_with(mount_root()?))
}

/// Host tools may depend on a newer libc than the development images.
pub fn container_xtask() -> Result<PathBuf> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && (cfg!(target_env = "musl")
            || fs::read_to_string("/etc/os-release")
                .unwrap_or_default()
                .lines()
                .any(|s| s == "VERSION_CODENAME=bookworm"))
    {
        return Ok(env::current_exe()?);
    }
    let target = "x86_64-unknown-linux-musl";
    checked(Command::new("rustup").args(["target", "add", target]))?;
    checked(Command::new("cargo").args(["build", "--locked", "-p", "xtask", "--target", target]))?;
    Ok(target_dir()?.join(target).join("debug/xtask"))
}

pub struct Container {
    pub name: String,
    pub keep: bool,
}
impl Container {
    pub fn start(
        purpose: &str,
        image: &str,
        memory: &str,
        seconds: u32,
        mounts: &[(&Path, &str)],
    ) -> Result<Self> {
        let xtask = container_xtask()?;
        let name = format!("rg-{purpose}-{}", std::process::id());
        let mut cmd = Command::new("docker");
        cmd.args([
            "run",
            "-d",
            "--network",
            "none",
            "--memory",
            memory,
            "--memory-swap",
            memory,
            "--cpus",
            "2",
            "--name",
            &name,
        ]);
        for &(src, dst) in mounts {
            let path = src.canonicalize()?;
            ensure!(
                is_mountable(&path)?,
                "{} outside Docker mount root",
                path.display()
            );
            ensure!(
                !path.to_string_lossy().contains(',') && !dst.contains(','),
                "comma in Docker mount"
            );
            cmd.arg("--mount").arg(format!(
                "type=bind,src={},dst={dst},readonly",
                path.display()
            ));
        }
        checked(
            cmd.args([image, "sleep", &seconds.to_string()])
                .stdout(Stdio::null()),
        )?;
        let container = Self { name, keep: false };
        container.copy_in(&xtask, "/usr/local/bin/xtask")?;
        Ok(container)
    }
    pub fn copy_in(&self, src: &Path, dst: &str) -> Result<()> {
        checked(
            Command::new("docker")
                .arg("cp")
                .arg(src)
                .arg(format!("{}:{dst}", self.name)),
        )
    }
    pub fn copy_out(&self, src: &str, dst: &Path) -> Result<()> {
        copy_out(&self.name, src, dst)
    }
}
pub fn copy_out(name: &str, src: &str, dst: &Path) -> Result<()> {
    checked(
        Command::new("docker")
            .arg("cp")
            .arg(format!("{name}:{src}"))
            .arg(dst),
    )
}
impl Drop for Container {
    fn drop(&mut self) {
        if !self.keep {
            let _ = Command::new("docker")
                .args(["rm", "-f", &self.name])
                .stdout(Stdio::null())
                .status();
        }
    }
}

pub(super) fn image_id(image: &str) -> Result<String> {
    capture(Command::new("docker").args(["image", "inspect", image, "--format", "{{.Id}}"]))
}
pub(super) fn build_image(image: &str, platform: &str, log: &Path) -> Result<()> {
    logged(
        Command::new("timeout").args([
            "2400",
            "docker",
            "build",
            "-t",
            image,
            &format!("platforms/{platform}"),
        ]),
        log,
    )
}
pub fn ensure_tool_image() -> Result<Value> {
    let start = Instant::now();
    let label = Command::new("docker")
        .args([
            "image",
            "inspect",
            "--format",
            r#"{{index .Config.Labels "org.maiko.wine-version"}}"#,
            IMAGE,
        ])
        .output()?;
    let rebuilt = !label.status.success() || label.stdout != b"10.0\n";
    let log = if rebuilt {
        fs::create_dir_all(".cache")?;
        let path = PathBuf::from(format!(".cache/toolchain-build-{}.log", std::process::id()));
        eprintln!("Restoring {IMAGE}, see {}", path.display());
        build_image(IMAGE, "windows", &path)?;
        Some(path)
    } else {
        None
    };
    Ok(
        json!({"image_id":image_id(IMAGE)?,"rebuilt":rebuilt,"seconds":start.elapsed().as_secs_f64(),"log":log}),
    )
}
pub fn ensure_linux_image() -> Result<String> {
    checked(Command::new("docker").args(["build", "-t", LINUX_IMAGE, "platforms/linux"]))?;
    image_id(LINUX_IMAGE)
}
pub fn game_build_header(path: &Path, variants: &Value) -> Result<()> {
    let hash = |k: &str| variants[k].as_str().context("missing game image hash");
    fs::write(
        path,
        format!(
            "#define RGFX_SHA256 \"{}\"\n#define RGFX_ALTERNATE_SHA256 \"{}\"\n",
            hash("translated_image_sha256")?,
            hash("alternate_image_sha256")?
        ),
    )?;
    Ok(())
}
pub fn collect_tool_notices(
    container: &Container,
    support: &Path,
    destination: &Path,
) -> Result<()> {
    fs::create_dir_all(destination)?;
    fs::write(
        destination.join("SR-MIT.txt"),
        fs::read_to_string(support.join("asm_call.inc"))?
            .split("%macro")
            .next()
            .unwrap(),
    )?;
    for pkg in ["mingw-w64-common", "gcc-mingw-w64-x86-64-posix-runtime"] {
        container.copy_out(
            &format!("/usr/share/doc/{pkg}/copyright"),
            &destination.join(format!("{pkg}.txt")),
        )?;
    }
    for license in ["GPL-3", "LGPL-2", "LGPL-2.1"] {
        container.copy_out(
            &format!("/usr/share/common-licenses/{license}"),
            &destination.join(format!("{license}.txt")),
        )?;
    }
    Ok(())
}
