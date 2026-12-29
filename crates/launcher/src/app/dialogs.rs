use super::{ISSUES, PROJECT, log_folder, theme::*, widgets::*};
use crate::{picker, settings::Settings};
use std::path::{Path, PathBuf};
/// What a dialog asked for this frame.
#[derive(Default)]
pub(super) struct Outcome {
    pub(super) close: bool,
    pub(super) save: bool,
    pub(super) quit: bool,
    pub(super) report: bool,
    pub(super) choose: Option<PathBuf>,
}

pub(super) fn choose_game_dialog(
    context: &egui::Context,
    title: &Title,
    typed: &mut String,
    error: &Option<String>,
) -> Outcome {
    let mut outcome = Outcome::default();
    dialog(context, title, |ui| {
        ui.label("Maiko could not find your Redguard installation. Choose the folder that contains RGFX.EXE, or the GOG folder around it.");
        ui.add_space(12.0);
        if primary(ui, "Browse…").clicked()
            && let Some(folder) = picker::choose_folder()
        {
            outcome.choose = Some(folder);
        }
        ui.add_space(12.0);
        ui.label(muted("Or enter its path:"));
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(typed)
                    .hint_text("/path/to/Redguard")
                    .desired_width(ui.available_width() - 70.0),
            );
            let entered =
                field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if (secondary(ui, "Use").clicked() || entered) && !typed.trim().is_empty() {
                outcome.choose = Some(PathBuf::from(typed.trim()));
            }
        });
        if let Some(error) = error {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(error.as_str()).color(ERROR));
        }
        footer(ui, |ui| {
            if secondary(ui, "Quit").clicked() {
                outcome.quit = true;
            }
        });
    });
    outcome
}

pub(super) fn options_dialog(
    context: &egui::Context,
    title: &Title,
    draft: &mut Settings,
    game: Option<&Path>,
) -> Outcome {
    let mut outcome = Outcome::default();
    dialog(context, title, |ui| {
        let footer_height = 30.0 + 12.0 + ui.spacing().item_spacing.y;
        egui::ScrollArea::vertical()
            .max_height((ui.available_height() - footer_height).max(0.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                section(ui, "Display");
                row(
                    ui,
                    "Fullscreen",
                    "Borderless, at your desktop's resolution",
                    |ui| {
                        toggle(ui, &mut draft.fullscreen);
                    },
                );
                row(ui, "Window size", "Used when not in fullscreen", |ui| {
                    ui.add_enabled_ui(!draft.fullscreen, |ui| {
                        choice(ui, "window size", &mut draft.window_size, &WINDOW_SIZES)
                    });
                });
                row(
                    ui,
                    "Textures",
                    "Original is the game's own soft, filtered look",
                    |ui| {
                        choice(
                            ui,
                            "texture filter",
                            &mut draft.texture_filter,
                            &TEXTURE_FILTERS,
                        );
                    },
                );
                row(
                    ui,
                    "Renderer",
                    "Try another if the game shows nothing or runs badly",
                    |ui| {
                        choice(ui, "renderer", &mut draft.renderer, RENDERERS);
                    },
                );
                if cfg!(windows) {
                    row(
                        ui,
                        "Console window",
                        "Shows the game's log while it runs",
                        |ui| {
                            toggle(ui, &mut draft.console);
                        },
                    );
                }
                section(ui, "Movies");
                row(
                    ui,
                    "Skip the intro",
                    "New Game goes straight to the ship",
                    |ui| {
                        toggle(ui, &mut draft.skip_intro);
                    },
                );
                row(
                    ui,
                    "Skip the outro",
                    "Quit closes the book without its animation",
                    |ui| {
                        toggle(ui, &mut draft.skip_outro);
                    },
                );
                section(ui, "Game files");
                let game = game.map_or("Not chosen".into(), |game| game.display().to_string());
                row(ui, "Redguard folder", &game, |ui| {
                    if secondary(ui, "Change…").clicked()
                        && let Some(folder) = picker::choose_folder()
                    {
                        outcome.choose = Some(folder);
                    }
                });
                let music = draft
                    .cd_image
                    .as_deref()
                    .map_or("From the game folder's disc image".into(), |image| {
                        image.display().to_string()
                    });
                row(ui, "CD music", &music, |ui| {
                    if draft.cd_image.is_some() && secondary(ui, "Reset").clicked() {
                        draft.cd_image = None;
                    }
                    if secondary(ui, "Choose…").clicked()
                        && let Some(folder) = picker::choose_folder()
                    {
                        draft.cd_image = Some(folder);
                    }
                });
                ui.add_space(6.0);
                ui.label(muted(
                    "Subtitles, sound and controls are in the game's own Options menu.",
                ));
            });
        footer(ui, |ui| {
            if primary(ui, "Save").clicked() {
                outcome.save = true;
            }
            if secondary(ui, "Cancel").clicked() {
                outcome.close = true;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if ui.link("Restore defaults").clicked() {
                    *draft = Settings::default();
                }
            });
        });
    });
    outcome
}

pub(super) fn support_dialog(context: &egui::Context, title: &Title) -> Outcome {
    let mut outcome = Outcome::default();
    let logs = log_folder();
    dialog(context, title, |ui| {
        ui.label("Every start of the game writes a log. If something goes wrong, create a report and attach it to an issue. When the game crashes, the launcher creates one by itself.");
        if let Some(logs) = &logs {
            ui.add_space(8.0);
            path(ui, &logs.display().to_string());
        }
        footer(ui, |ui| {
            if secondary(ui, "Close").clicked() {
                outcome.close = true;
            }
            if secondary(ui, "Maiko on GitHub").clicked() {
                let _ = open::that_detached(PROJECT);
            }
            if primary(ui, "Create report").clicked() {
                outcome.report = true;
            }
            if let Some(logs) = &logs
                && ui
                    .add_enabled_ui(logs.is_dir(), |ui| secondary(ui, "Open log folder"))
                    .inner
                    .clicked()
            {
                let _ = open::that_detached(logs);
            }
        });
    });
    outcome
}

pub(super) fn report_dialog(
    context: &egui::Context,
    title: &Title,
    crashed: bool,
    result: &Result<PathBuf, String>,
) -> Outcome {
    let mut outcome = Outcome::default();
    dialog(context, title, |ui| {
        if crashed {
            ui.label("Redguard stopped unexpectedly. Maiko saved a report with the game's log, its last screenshot, your system details, your settings and newest save (no game files).");
        } else {
            ui.label("Maiko saved a report with the newest log and screenshot, your system details, your settings and newest save (no game files).");
        }
        ui.add_space(8.0);
        match result {
            Ok(path) => {
                self::path(ui, &path.display().to_string());
                ui.add_space(6.0);
                ui.label(muted(
                    "Attach it to an issue so the problem can be looked into.",
                ));
            }
            Err(error) => {
                ui.label(
                    egui::RichText::new(format!("The report could not be written: {error}"))
                        .color(ERROR),
                );
            }
        }
        footer(ui, |ui| {
            if secondary(ui, "Close").clicked() {
                outcome.close = true;
            }
            if primary(ui, "Report an issue").clicked() {
                let _ = open::that_detached(ISSUES);
            }
            if let Ok(path) = result
                && let Some(folder) = path.parent()
                && secondary(ui, "Show report").clicked()
            {
                let _ = open::that_detached(folder);
            }
        });
    });
    outcome
}

pub(super) fn build_required_dialog(context: &egui::Context, title: &Title, text: &str) -> Outcome {
    let mut outcome = Outcome::default();
    dialog(context, title, |ui| {
        egui::ScrollArea::vertical()
            .max_height((context.content_rect().height() - 180.0).max(64.0))
            .show(ui, |ui| {
                ui.label(text);
            });
        footer(ui, |ui| {
            if secondary(ui, "Close").clicked() {
                outcome.close = true;
            }
            if primary(ui, "Open Maiko website").clicked() {
                let _ = open::that_detached(crate::package::BUILDER);
            }
        });
    });
    outcome
}

pub(super) fn error_dialog(context: &egui::Context, title: &Title, text: &str) -> Outcome {
    let mut outcome = Outcome::default();
    dialog(context, title, |ui| {
        ui.label(text);
        footer(ui, |ui| {
            if primary(ui, "OK").clicked() {
                outcome.close = true;
            }
        });
    });
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_guidance_keeps_the_website_button_visible_with_long_paths() {
        let context = egui::Context::default();
        super::super::theme::theme(&context);
        let title = Title {
            text: "Build your package",
            texture: None,
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0));
        let root = tempfile::tempdir().unwrap();
        let message = crate::package::missing_game(root.path()).unwrap()
            + &"/a/very/long/package/path".repeat(100);
        for _ in 0..3 {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |_| {
                    build_required_dialog(&context, &title, &message);
                },
            );
            output.textures_delta.clear();
            if context.cumulative_frame_nr() < 3 {
                continue;
            }
            let rect = context
                .memory(|memory| memory.area_rect(egui::Id::unique(Some(title.text))))
                .expect("build guidance dialog");
            assert!(screen.contains_rect(rect));
            for label in ["Close", "Open Maiko website"] {
                let (clip, bounds) = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                            Some((shape.clip_rect, text.visual_bounding_rect()))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing footer label: {label}"));
                assert!(
                    screen.contains_rect(bounds),
                    "{label} is outside the window"
                );
                assert!(clip.contains_rect(bounds), "{label} is clipped");
            }
        }
    }

    #[test]
    fn options_fit_the_original_launcher_with_a_visible_footer() {
        let context = egui::Context::default();
        super::super::theme::theme(&context);
        let title = Title {
            text: "Game Options",
            texture: None,
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0));
        let mut settings = Settings {
            cd_image: Some(PathBuf::from("/a/very/long/disc/image/path/".repeat(10))),
            ..Settings::default()
        };
        let game = PathBuf::from("/a/very/long/Redguard/installation/path/".repeat(10));
        for _ in 0..3 {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |_| {
                    options_dialog(&context, &title, &mut settings, Some(&game));
                },
            );
            output.textures_delta.clear();
            if context.cumulative_frame_nr() < 3 {
                continue;
            }
            let rect = context
                .memory(|memory| memory.area_rect(egui::Id::unique(Some(title.text))))
                .expect("options dialog");
            assert!(
                screen.contains_rect(rect),
                "options extend outside {screen:?}: {rect:?}"
            );
            for label in ["Save", "Cancel", "Restore defaults"] {
                let shape = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                            Some((shape.clip_rect, text.visual_bounding_rect()))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing footer label: {label}"));
                assert!(
                    screen.contains_rect(shape.1),
                    "{label} is outside the window"
                );
                assert!(shape.0.contains_rect(shape.1), "{label} is clipped");
            }
        }
    }
}
