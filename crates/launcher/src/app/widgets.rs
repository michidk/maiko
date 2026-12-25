use super::theme::*;
use egui::{Align2, Color32, Pos2, Sense, TextureHandle, Vec2};
const DIALOG_WIDTH: f32 = 470.0;
pub(super) fn muted(text: &str) -> egui::RichText {
    egui::RichText::new(text).color(MUTED).size(12.5)
}

/// A dialog's title: drawn in the game's menu font when the installation has it.
pub(super) struct Title {
    pub(super) text: &'static str,
    pub(super) texture: Option<TextureHandle>,
}

/// A centred dialog with a gold title and rule; the main screen is dimmed behind it.
pub(super) fn dialog(context: &egui::Context, title: &Title, contents: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::window(&context.global_style())
        .fill(INK)
        .stroke(egui::Stroke::new(1.0, GOLD_DIM))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(20, 16));
    let max_height = context.content_rect().height() - 24.0;
    egui::Window::new(title.text)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .min_width(DIALOG_WIDTH)
        .max_width(DIALOG_WIDTH)
        .default_height(0.0)
        .max_height(max_height)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(frame)
        .show(context, |ui| {
            ui.set_max_height(max_height - frame.total_margin().sum().y);
            match &title.texture {
                Some(texture) => {
                    ui.add(egui::Image::new(texture).fit_to_original_size(1.0));
                }
                None => {
                    ui.label(egui::RichText::new(title.text).size(22.0).color(GOLD));
                }
            }
            ui.add_space(2.0);
            let line = ui.available_rect_before_wrap();
            ui.painter()
                .hline(line.x_range(), line.top(), egui::Stroke::new(1.0, GOLD_DIM));
            ui.add_space(8.0);
            contents(ui);
        });
}

pub(super) fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(title.to_uppercase())
            .size(11.5)
            .color(GOLD)
            .strong(),
    );
}

/// One setting: its name and a short explanation on the left, its control on the right.
pub(super) fn row(
    ui: &mut egui::Ui,
    title: &str,
    detail: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(33.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            control(ui);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(egui::RichText::new(title).color(PARCHMENT));
                ui.add(egui::Label::new(muted(detail)).truncate());
            });
        });
    });
}

/// The buttons along the bottom edge, from the right.
pub(super) fn footer(ui: &mut egui::Ui, buttons: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(12.0);
    ui.with_layout(
        egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
        buttons,
    );
}

pub(super) fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(PARCHMENT).strong())
            .fill(RED)
            .stroke(egui::Stroke::new(1.0, GOLD_DIM))
            .min_size(Vec2::new(96.0, 30.0)),
    )
}

pub(super) fn secondary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(text).min_size(Vec2::new(0.0, 30.0)))
}

pub(super) fn path(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(Color32::from_rgb(14, 10, 6))
        .corner_radius(4.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .monospace()
                        .size(12.0)
                        .color(MUTED),
                )
                .truncate(),
            );
        });
}

/// An on/off switch, drawn instead of a checkbox.
pub(super) fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let position = ui.ctx().animate_bool_responsive(response.id, *on);
    let radius = rect.height() / 2.0;
    let track = if *on { RED } else { LEATHER };
    let stroke = if response.hovered() { GOLD } else { GOLD_DIM };
    ui.painter().rect(
        rect,
        radius,
        track,
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), position);
    ui.painter().circle_filled(
        Pos2::new(x, rect.center().y),
        radius - 4.0,
        if *on { PARCHMENT } else { MUTED },
    );
    response
}

/// Window sizes in the game's 4:3, from the original 640x480 up.
pub(super) const WINDOW_SIZES: [(&str, &str); 6] = [
    ("", "Original (640 × 480)"),
    ("960x720", "960 × 720"),
    ("1280x960", "1280 × 960"),
    ("1600x1200", "1600 × 1200"),
    ("1920x1440", "1920 × 1440"),
    ("2560x1920", "2560 × 1920"),
];

pub(super) const TEXTURE_FILTERS: [(&str, &str); 3] = [
    ("", "Original"),
    ("smooth", "Always smooth"),
    ("sharp", "Sharp pixels"),
];

/// The graphics backends the renderer can use on this system; Automatic lets it pick.
pub(super) const RENDERERS: &[(&str, &str)] = if cfg!(windows) {
    &[
        ("", "Automatic"),
        ("dx12", "Direct3D 12"),
        ("vulkan", "Vulkan"),
        ("gl", "OpenGL"),
    ]
} else if cfg!(target_os = "macos") {
    &[("", "Automatic"), ("metal", "Metal")]
} else {
    &[("", "Automatic"), ("vulkan", "Vulkan"), ("gl", "OpenGL")]
};

/// A drop-down of `(setting value, label)` choices; an unknown stored value is shown as itself.
pub(super) fn choice(ui: &mut egui::Ui, id: &str, value: &mut String, choices: &[(&str, &str)]) {
    let current = choices
        .iter()
        .find(|(choice, _)| choice == value)
        .map_or_else(
            || value.replace('x', " × "),
            |(_, label)| (*label).to_owned(),
        );
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .width(170.0)
        .show_ui(ui, |ui| {
            for (choice, label) in choices {
                ui.selectable_value(value, (*choice).to_owned(), *label);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_footer_buttons_fit_inside_the_dialog() {
        let context = egui::Context::default();
        super::super::theme::theme(&context);
        let title = Title {
            text: "Technical Support",
            texture: None,
        };
        for _ in 0..3 {
            let mut buttons = Vec::new();
            let mut bounds = egui::Rect::NOTHING;
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        egui::vec2(640.0, 480.0),
                    )),
                    ..Default::default()
                },
                |_| {
                    dialog(&context, &title, |ui| {
                        bounds = ui.max_rect();
                        footer(ui, |ui| {
                            buttons.push(secondary(ui, "Close").rect);
                            buttons.push(secondary(ui, "Maiko on GitHub").rect);
                            buttons.push(primary(ui, "Create report").rect);
                            buttons.push(
                                ui.add_enabled_ui(false, |ui| secondary(ui, "Open log folder"))
                                    .inner
                                    .rect,
                            );
                        });
                    });
                },
            );
            output.textures_delta.clear();
            if context.cumulative_frame_nr() >= 3 {
                for button in buttons {
                    assert!(
                        button.left() >= bounds.left() && button.right() <= bounds.right(),
                        "support button {button:?} extends outside {bounds:?}"
                    );
                }
            }
        }
    }
}
