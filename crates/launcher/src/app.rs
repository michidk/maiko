//! The launcher window: the original Redguard launcher, recreated, with its artwork read from the
//! player's `REDGUARD.EXE`. Without that file it shows plain buttons instead.
use crate::artwork::{Artwork, BUTTON_POSITIONS, Image};
use crate::font::Font;
use crate::{locate, report, settings};
use egui::{Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Vec2};
use settings::Settings;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod dialogs;
mod gpu;
mod session;
mod shell;
mod theme;
mod widgets;
use dialogs::*;
use session::{End, Session};
use theme::{GOLD, GOLD_DIM, PARCHMENT};
use widgets::Title;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;
const PROJECT: &str = "https://github.com/michidk/maiko";
const ISSUES: &str = "https://github.com/michidk/maiko/issues";
const BETHESDA: &str = "https://bethesda.net/";

/// The original's buttons, in order. Uninstall has nothing to do here and is not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Play,
    Options,
    Support,
    Website,
    Uninstall,
    Quit,
}
const ACTIONS: [Action; 6] = [
    Action::Play,
    Action::Options,
    Action::Support,
    Action::Website,
    Action::Uninstall,
    Action::Quit,
];
const LABELS: [&str; 6] = [
    "Play Redguard",
    "Game Options",
    "Technical Support",
    "www.bethesda.net",
    "",
    "Cancel",
];

fn shown(action: Action) -> bool {
    action != Action::Uninstall
}

#[derive(Debug, Clone, PartialEq)]
enum Dialog {
    None,
    /// The game folder was not found; the text is the path typed so far.
    ChooseGame {
        typed: String,
        error: Option<String>,
    },
    Options(Settings),
    Support,
    /// A report was written (or failed); `true` when the game had stopped unexpectedly.
    Report(bool, Result<PathBuf, String>),
    BuildRequired(String),
    Error(String),
}

struct Textures {
    background: TextureHandle,
    /// Up, focus, down for each button.
    buttons: Vec<[TextureHandle; 3]>,
}

struct App {
    program: PathBuf,
    game: Option<PathBuf>,
    settings: Settings,
    art: Option<Artwork>,
    textures: Option<Textures>,
    /// The original's WAV sounds and the device they play on; without one the launcher is silent.
    sounds: HashMap<String, Arc<[u8]>>,
    audio: Option<rodio::MixerDeviceSink>,
    /// The game's gold menu font for dialog titles, and the titles drawn with it.
    title_font: Option<Font>,
    titles: HashMap<&'static str, TextureHandle>,
    dialog: Dialog,
    /// The button under the mouse or chosen with the arrow keys.
    focus: Option<usize>,
    rattle: usize,
    quit: bool,
    /// The running game; the launcher stays hidden until it ends.
    game_process: Option<Session>,
}

fn texture(context: &egui::Context, name: &str, image: &Image) -> TextureHandle {
    let pixels = egui::ColorImage::from_rgba_unmultiplied(
        [image.width as usize, image.height as usize],
        &image.rgba,
    );
    context.load_texture(name, pixels, TextureOptions::NEAREST)
}

/// Where the game writes its logs (`MAIKO_LOG_DIR` overrides it for the game too).
fn log_folder() -> Option<PathBuf> {
    std::env::var_os("MAIKO_LOG_DIR")
        .map(PathBuf::from)
        .map_or_else(settings::log_directory, Ok)
        .ok()
}

impl App {
    fn new(program: PathBuf) -> Self {
        let game = locate::find(
            locate::preference_file().as_deref(),
            std::env::var_os(locate::ENV_VAR).map(PathBuf::from),
            &program,
            &locate::Machine::current(),
        );
        let mut app = Self {
            program,
            game: None,
            settings: Settings::load(),
            art: None,
            textures: None,
            sounds: HashMap::new(),
            audio: rodio::DeviceSinkBuilder::open_default_sink()
                .map(|mut stream| {
                    stream.log_on_drop(false);
                    stream
                })
                .ok(),
            title_font: None,
            titles: HashMap::new(),
            dialog: Dialog::None,
            // The original dialog opens with Play Redguard focused, so Enter starts the game.
            focus: Some(0),
            rattle: 0,
            quit: false,
            game_process: None,
        };
        match game {
            Some(game) => app.use_game(game),
            None => {
                app.dialog = Dialog::ChooseGame {
                    typed: String::new(),
                    error: None,
                }
            }
        }
        app
    }

    fn use_game(&mut self, game: PathBuf) {
        self.art = Artwork::load(&game);
        self.title_font = Font::load(&game, "FONTSEL.FNT");
        self.titles.clear();
        self.textures = None;
        self.sounds.clear();
        if let Some(art) = &self.art {
            for (name, wave) in &art.sounds {
                self.sounds.insert(name.clone(), Arc::from(wave.as_slice()));
            }
        }
        self.game = Some(game);
    }

    /// Accept a chosen folder (or one inside or around the game) and remember it.
    fn choose(&mut self, picked: &Path) -> Result<(), String> {
        let game = locate::resolve(picked).ok_or_else(|| {
            "The Redguard files (RGFX.EXE, FXART and MAPS) are not in or around that folder."
                .to_owned()
        })?;
        // A remembered folder only saves asking next time; failing to store it is not an error.
        let _ = locate::remember(&game);
        self.use_game(game);
        Ok(())
    }

    fn play_sound(&self, name: &str) {
        if let (Some(wave), Some(audio)) = (self.sounds.get(name), &self.audio)
            && let Ok(sound) = rodio::Decoder::new(std::io::Cursor::new(wave.clone()))
        {
            audio.mixer().add(sound);
        }
    }

    fn set_focus(&mut self, focus: Option<usize>) {
        if focus.is_some() && focus != self.focus {
            // The original rattles the sword in turn as the focus moves.
            self.rattle = self.rattle % 3 + 1;
            self.play_sound(&format!("RATTLE{}", self.rattle));
        }
        self.focus = focus;
    }

    fn move_focus(&mut self, step: isize) {
        let visible: Vec<usize> = (0..ACTIONS.len()).filter(|&i| shown(ACTIONS[i])).collect();
        let at = self
            .focus
            .and_then(|focus| visible.iter().position(|&i| i == focus))
            .unwrap_or(if step > 0 { visible.len() - 1 } else { 0 });
        let next = (at as isize + step).rem_euclid(visible.len() as isize) as usize;
        self.set_focus(Some(visible[next]));
    }

    fn activate(&mut self, action: Action) {
        match action {
            Action::Play => self.play(),
            Action::Options => self.dialog = Dialog::Options(self.settings.clone()),
            Action::Support => self.dialog = Dialog::Support,
            Action::Website => {
                let _ = open::that_detached(BETHESDA);
            }
            Action::Uninstall => {}
            Action::Quit => self.quit = true,
        }
    }

    fn play(&mut self) {
        if let Some(message) = crate::package::missing_game(&self.program) {
            self.dialog = Dialog::BuildRequired(message);
            return;
        }
        let Some(game) = self.game.clone() else {
            return;
        };
        self.play_sound("SCRAPE2");

        match Session::launch(&self.program, &game, &self.settings) {
            Ok(session) => self.game_process = Some(session),
            Err(message) => self.dialog = Dialog::Error(message),
        }
    }
    fn watch_game(&mut self) {
        let Some(session) = self.game_process.as_mut() else {
            return;
        };
        match session.poll() {
            Ok(None) => return,
            Ok(Some(End::Quit)) => self.quit = true,
            Ok(Some(End::Failed(exit))) => {
                self.dialog = Dialog::Report(true, self.report(Some(&exit)))
            }
            Err(message) => self.dialog = Dialog::Error(message),
        }
        self.game_process = None;
    }
    fn report(&self, exit: Option<&report::Exit>) -> Result<PathBuf, String> {
        let sources = report::Sources {
            logs: log_folder(),
            game: self.game.as_deref(),
            // The game keeps its INI files and saves in its own folder.
            user: self.game.clone(),
            settings: &self.settings,
        };
        report::create(&self.program, &sources, exit).map_err(|error| error.to_string())
    }

    fn ui(&mut self, root: &mut egui::Ui) {
        let context = &root.ctx().clone();
        if self.textures.is_none()
            && let Some(art) = &self.art
        {
            self.textures = Some(Textures {
                background: texture(context, "background", &art.background),
                buttons: art
                    .buttons
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        [
                            texture(context, &format!("b{i}u"), &b.up),
                            texture(context, &format!("b{i}f"), &b.focus),
                            texture(context, &format!("b{i}d"), &b.down),
                        ]
                    })
                    .collect(),
            });
        }
        let modal = self.dialog != Dialog::None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(root, |ui| {
                let mut clicked = None;
                let mut hovered = None;
                // The original's 640x480 screen, centred; the rest of the window stays black.
                let full = Rect::from_center_size(ui.max_rect().center(), Vec2::new(WIDTH as f32, HEIGHT as f32));
                ui.painter().rect_filled(full, 0.0, Color32::from_rgb(40, 28, 18));
                if let Some(textures) = &self.textures {
                    ui.painter().image(
                        textures.background.id(),
                        full,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    for (i, states) in textures.buttons.iter().enumerate() {
                        if !shown(ACTIONS[i]) {
                            continue;
                        }
                        let (x, y) = BUTTON_POSITIONS[i];
                        let size = states[0].resolution_vec2();
                        let rect = Rect::from_min_size(full.min + Vec2::new(x as f32, y as f32), size);
                        let response = ui.interact(rect, ui.scope_id().with(i), if modal { Sense::hover() } else { Sense::click() });
                        if !modal && response.hovered() {
                            hovered = Some(i);
                        }
                        if response.clicked() {
                            clicked = Some(i);
                        }
                        let state = if !modal && response.is_pointer_button_down_on() {
                            2
                        } else if !modal && self.focus == Some(i) {
                            1
                        } else {
                            0
                        };
                        ui.painter().image(
                            states[state].id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                } else if self.game.is_some() {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(full), |ui| {
                    ui.add_space(120.0);
                    ui.vertical_centered(|ui| {
                        ui.heading(egui::RichText::new("Redguard").size(40.0).color(Color32::from_rgb(200, 40, 30)));
                        ui.label("REDGUARD.EXE was not found in your game folder, so the original launcher artwork is not shown.");
                        ui.add_space(20.0);
                        for (i, action) in ACTIONS.iter().enumerate() {
                            if !shown(*action) || *action == Action::Website {
                                continue;
                            }
                            let button = ui.add_enabled(!modal, egui::Button::new(LABELS[i]).min_size(Vec2::new(220.0, 30.0)));
                            if button.hovered() {
                                hovered = Some(i);
                            }
                            if button.clicked() {
                                clicked = Some(i);
                            }
                        }
                    });
                    });
                }
                // Maiko's own mark in the corner the original art leaves to the map.
                let text = format!("Maiko {} · github.com/michidk/maiko", env!("CARGO_PKG_VERSION"));
                let galley = ui.painter().layout_no_wrap(text, egui::FontId::proportional(12.0), PARCHMENT);
                let rect = Rect::from_min_size(full.min + Vec2::new(10.0, HEIGHT as f32 - 28.0), galley.size() + Vec2::new(14.0, 8.0));
                let link = ui.interact(rect, ui.scope_id().with("project"), if modal { Sense::hover() } else { Sense::click() });
                let hover = !modal && link.hovered();
                ui.painter().rect(rect, 4.0, Color32::from_black_alpha(if hover { 200 } else { 150 }), egui::Stroke::new(1.0, if hover { GOLD } else { GOLD_DIM }), egui::StrokeKind::Inside);
                ui.painter().galley(rect.min + Vec2::new(7.0, 4.0), galley, PARCHMENT);
                if hover {
                    context.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if link.clicked() {
                    let _ = open::that_detached(PROJECT);
                }
                if modal {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, Color32::from_black_alpha(150));
                }
                if hovered.is_some() {
                    self.set_focus(hovered);
                }
                if let Some(i) = clicked {
                    self.activate(ACTIONS[i]);
                }
            });
        self.dialogs(context);
    }

    fn dialogs(&mut self, context: &egui::Context) {
        let name = match self.dialog {
            Dialog::None => return,
            Dialog::ChooseGame { .. } => "Find Redguard",
            Dialog::Options(_) => "Game Options",
            Dialog::Support => "Technical Support",
            Dialog::Report(true, _) => "Redguard stopped",
            Dialog::Report(false, _) => "Report saved",
            Dialog::BuildRequired(_) => "Build your package",
            Dialog::Error(_) => "Something went wrong",
        };
        if let Some(font) = &self.title_font
            && !self.titles.contains_key(name)
        {
            self.titles
                .insert(name, texture(context, name, &font.render(name)));
        }
        let title = Title {
            text: name,
            texture: self.titles.get(name).cloned(),
        };
        let outcome = match &mut self.dialog {
            Dialog::None => Outcome::default(),
            Dialog::ChooseGame { typed, error } => {
                choose_game_dialog(context, &title, typed, error)
            }
            Dialog::Options(draft) => {
                let outcome = options_dialog(context, &title, draft, self.game.as_deref());
                if outcome.save {
                    self.settings = draft.clone();
                    let _ = self.settings.save();
                }
                outcome
            }
            Dialog::Support => support_dialog(context, &title),
            Dialog::Report(crashed, result) => report_dialog(context, &title, *crashed, result),
            Dialog::BuildRequired(text) => build_required_dialog(context, &title, text),
            Dialog::Error(text) => error_dialog(context, &title, text),
        };
        self.quit |= outcome.quit;
        let mut close = outcome.close || outcome.save;
        if let Some(folder) = outcome.choose {
            match self.choose(&folder) {
                Ok(()) => {
                    if matches!(self.dialog, Dialog::ChooseGame { .. }) {
                        close = true;
                    }
                }
                Err(message) => match &mut self.dialog {
                    Dialog::ChooseGame { error, .. } => *error = Some(message),
                    _ => self.dialog = Dialog::Error(message),
                },
            }
        }
        if close {
            self.dialog = Dialog::None;
        }
        if outcome.report {
            self.dialog = Dialog::Report(false, self.report(None));
        }
    }

    /// Keyboard use as in the original dialog: arrows or Tab move between the buttons, Enter
    /// presses the focused one, Escape cancels.
    fn key(&mut self, key: egui::Key, shift: bool) {
        use egui::Key;
        if self.dialog != Dialog::None {
            if key == Key::Escape && !matches!(self.dialog, Dialog::ChooseGame { .. }) {
                self.dialog = Dialog::None;
            }
            return;
        }
        match key {
            Key::ArrowDown | Key::ArrowRight => self.move_focus(1),
            Key::ArrowUp | Key::ArrowLeft => self.move_focus(-1),
            Key::Tab => self.move_focus(if shift { -1 } else { 1 }),
            Key::Enter | Key::Space => {
                if let Some(focus) = self.focus {
                    self.activate(ACTIONS[focus]);
                }
            }
            Key::Escape => self.quit = true,
            _ => {}
        }
    }
}

/// A modal error box with the system's own dialog.
fn show_error(text: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Maiko")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// The launcher's entry point; the packaged executables call it from a small C `main` (see
/// `cargo xtask link-inputs`) and `cargo run` from `main.rs`.
#[unsafe(no_mangle)]
pub extern "C" fn maiko_launcher_main() -> std::ffi::c_int {
    match shell::run() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Maiko launcher: {error}");
            show_error(&format!("The launcher could not start: {error}"));
            1
        }
    }
}
