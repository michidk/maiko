<h1 align="center">Maiko</h1>

<p align="center">
  Run <em>The Elder Scrolls Adventures: Redguard</em> natively on Windows, Linux and macOS, without DOSBox.<br>
  Built from your own copy of the game. No game files included.
</p>

<p align="center">
  <a href="#setup">Get started</a> ·
  <a href="https://michidk.github.io/maiko/">Browser builder</a> ·
  <a href="docs/playing.md">Playing guide</a> ·
  <a href="#for-developers">Development</a>
</p>

<p align="center">
  <a href="https://github.com/michidk/maiko/releases/latest"><img src="https://img.shields.io/github/v/release/michidk/maiko?color=green" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-4a1a2a" alt="MIT license"></a>
  <a href="https://discord.com/invite/xjCCyqbxkp"><img src="https://img.shields.io/badge/Discord-Redguard%20community-5865F2?logo=discord&amp;logoColor=white" alt="Redguard community on Discord"></a>
</p>

<p align="center">
  <img src="docs/images/screenshot.png" width="642" alt="Cyrus on the docks of Stros M'Kai, running natively in Maiko on Windows">
</p>

Join the [Discord](https://discord.com/invite/xjCCyqbxkp) and discuss Maiko in `#redguard-maiko-recomp`.

**Disclaimer:** AI was used heavily in this reverse engineering project; without AI it would not have been possible.

## Features

- **Native, no DOSBox:** the original game code runs as a native 64-bit program.
- **Hardware rendering** by [rustyglide](https://github.com/michidk/rustyglide) through Vulkan, Direct3D 12, Metal or OpenGL, in a resizable window or fullscreen.
- **The original launcher**, drawn from your installation's `REDGUARD.EXE`, with options for fullscreen, window size, renderer, textures and skipping movies.
- **Original sound, CD music and movies** from your GOG `game.gog` or the Redguard disc.
- **Controller support:** Xbox, PlayStation and other gamepads on Windows, Linux and macOS, plugged in at any time and used alongside keyboard and mouse ([button layout](docs/playing.md#game-controllers)).
- **Finds your game itself** and shares its saves and settings with the GOG/DOSBox version: the game reads and writes them in its own folder.
- **Optional [version 5 fixes](docs/playing.md#version-5-fixes)** from the later build 5.0 executable.

## Why a recompilation and not an emulator

DOSBox and other PC emulators recreate a whole 1990s computer: the processor, DOS, the timer, the sound card and, for Redguard, a 3dfx Voodoo card. Maiko does none of that. It translates the game's code into a native program once, when you build your package, and replaces the hardware with direct calls to modern systems.

- **No emulation cost:** nothing is interpreted or recompiled while you play. The game runs as ordinary 64-bit code on Windows and Linux. On macOS, LLVM compiles it for both Intel and Apple Silicon.
- **No emulated graphics card:** an emulator catches every write the game makes to the Voodoo card's registers and passes it through a software model of the chip. Maiko sends each Glide call straight to the GPU through Vulkan, Direct3D 12, Metal or OpenGL.
- **No emulated clock:** the game takes its timing from your system, not from an emulated processor speed, so there is no cycle setting to tune.
- **A normal app:** it uses your window, fullscreen, controllers, sound device and file system directly, with crash reports, logs and an in-game overlay.
- **Fixable:** every change to the original code is a small patch, documented and checked against the original bytes. That is how Maiko fixes bugs, adds the version 5 fixes and supports modern displays without changing your installation.

The trade-off is scope. An emulator runs thousands of games unchanged; Maiko supports one game and the recognized builds of its executable, and each patch has to be written and checked by hand. For a single game that people want to keep playing, we think that trade is worth it.

## Setup

You need the **GOG release** of Redguard (or the original CD): its `RGFX.EXE` is the Glide executable Maiko is built from. The Steam release ships only the software-rendered `RG.EXE` and does not work. Maiko recognizes three builds of `RGFX.EXE` and refuses any other.

### Recommended: use the website

1. Open the [Maiko builder](https://michidk.github.io/maiko/) and choose Windows, Linux or macOS.
2. Select your owned `RGFX.EXE` and click **Build package**. Everything runs locally in your browser; nothing is uploaded or changed in your installation.
3. Download the generated **`maiko-windows.zip`**, **`maiko-linux.zip`** or **`maiko-macos.zip`**. Extract the entire ZIP into its own writable folder, then start `maiko-launcher.exe` on Windows or `./maiko` on Linux and macOS.

To play on the website instead, choose **Browser**, select your game folder, build and click **Play Redguard**.

### What should I download from Releases?

**To play, use the website above. Release attachments are build tools, not ready-to-play packages.** The game executable must be built from your own `RGFX.EXE`; we do not distribute it.

| Download | Who needs it? |
|---|---|
| `maiko-builder-windows-x86_64.tar.gz` / `maiko-builder-linux-x86_64.tar.gz` | Advanced users who want the command-line **Maiko Builder** (called `maiko-patcher` in older releases). Also requires Wasmtime and the matching runtime kit from the same release. |
| `maiko-runtime-kit-{windows,linux,macos,web}.zip` | Build inputs used by the website or CLI. **Not playable on their own:** desktop kits include a launcher, but not the generated game executable. Do not start the launcher from a kit's `runtime` folder. |
| `maiko-browser.tar.gz` | People self-hosting the builder website, not players installing the desktop game. |
| Source code archives | Developers building Maiko from source. |

The website fetches the build inputs automatically. You do not need to download any release attachment when using it.

[Watch the video guide](https://www.youtube.com/watch?v=EP6OcLl9wWo) for building, installing and playing on Windows, Mac and Linux.

<p align="center">
  <a href="https://www.youtube.com/watch?v=EP6OcLl9wWo"><img src="docs/images/video-guide.webp" width="640" alt="Play the video guide: build and play Redguard with Maiko"></a>
</p>

**On the command line:** download Maiko Builder and the runtime kit for your system from the [latest release](https://github.com/michidk/maiko/releases/latest), install [Wasmtime](https://wasmtime.dev/), then:

```sh
maiko-builder build --input /path/to/Redguard/RGFX.EXE --target linux \
  --kit maiko-runtime-kit-linux.zip --output maiko-linux.zip
```

Use `--target windows` with the Windows kit, and `--v5-fixes` for the version 5 fixes. Mac packages come from the browser builder only. See [docs/client-builder.md](docs/client-builder.md) for details.

## Play

Extract the ZIP into **its own writable folder** (not the game folder) and start the launcher: `maiko-launcher.exe` on Windows, `./maiko` on Linux and macOS. It finds your game in the usual GOG, Wine, Heroic and Lutris folders and only asks if it finds nothing. Click **Play Redguard**.

- **Windows:** 64-bit Windows 10 or newer.
- **Linux:** x86-64 with glibc 2.36 or newer, Wayland or X11, and a Vulkan or OpenGL driver.
- **macOS:** 11 or newer, Intel or Apple Silicon. Follow the [launch instructions](platforms/macos/LAUNCH.md) for the quarantine warning.

Use **Game Options** in the launcher to configure fullscreen, window size, renderer, textures and skipping movies. The [playing guide](docs/playing.md) covers controllers, movies, saves and logs.

**In a browser:** choose **Browser** in the [Maiko builder](https://michidk.github.io/maiko/), select your own Redguard folder, build and play in a Chrome or Edge tab. Your files stay on your device and browser saves stay in that profile. See [docs/web.md](docs/web.md) for requirements and limitations.

## Problems

If the screen stays black, choose another **Renderer** in the launcher's Game Options. When the game crashes, the launcher saves a crash report and offers to open an [issue](https://github.com/michidk/maiko/issues); attach it and say what you were doing. See [troubleshooting](docs/playing.md#if-something-goes-wrong) and [known limitations](docs/playing.md#known-limitations).

## Related projects

- [rustyglide](https://github.com/michidk/rustyglide): the 3dfx Glide API in Rust on wgpu, and Maiko's renderer. Use it as a Rust library or as a drop-in `glide2x.dll` / `libglide2x.so` for any game that needed a Voodoo card.
- [Redguard Preservation](https://github.com/michidk/redguard-preservation): file format, engine and configuration [documentation](https://michidk.github.io/redguard-preservation/) and the `rgpre` asset tool.
- [Cyrus](https://github.com/michidk/cyrus): Redguard rebuilt in Rust and Bevy, with an [asset viewer](https://michidk.github.io/cyrus/viewer/).

## For developers

[docs/building.md](docs/building.md) (source checks), [docs/architecture.md](docs/architecture.md) (runtime structure) and [AGENTS.md](AGENTS.md) (workflow and rules for contributors and coding agents).

## Name

Maiko is named after [Maiko](https://en.uesp.net/wiki/Redguard:Maiko), the cartographer in *Redguard*. The name reflects how the project maps the original DOS executable to native code for modern systems.

## Advanced use

To start the game directly, run `redguard-native` on Linux or macOS, or `maiko.exe` on Windows. Command-line options apply to this game executable, **not the launcher**. For example, on Windows:

```bat
maiko.exe --fullscreen --skip-intro --load-save 1
```

See the [command-line reference](docs/playing.md#command-line-options) for all options and environment variables. For normal play, configure the game through the launcher's **Game Options**.

## Legal

Maiko is released under the [MIT licence](LICENSE). It is an independent fan project, not affiliated with or endorsed by Bethesda Softworks or ZeniMax; *The Elder Scrolls* and *Redguard* belong to their owners. Generated packages contain content derived from your own installation and must not be redistributed. Third-party licences are listed in [THIRD_PARTY.md](THIRD_PARTY.md).
