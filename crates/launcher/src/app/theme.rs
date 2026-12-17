use egui::{Color32, Vec2};
// The dialogs' palette, taken from the launcher art: dark leather, gold trim, parchment text.
pub(super) const INK: Color32 = Color32::from_rgb(26, 18, 12);
pub(super) const LEATHER: Color32 = Color32::from_rgb(56, 40, 26);
pub(super) const GOLD: Color32 = Color32::from_rgb(207, 168, 96);
pub(super) const GOLD_DIM: Color32 = Color32::from_rgb(122, 96, 56);
pub(super) const PARCHMENT: Color32 = Color32::from_rgb(238, 224, 192);
pub(super) const MUTED: Color32 = Color32::from_rgb(170, 150, 118);
pub(super) const RED: Color32 = Color32::from_rgb(148, 30, 20);
pub(super) const ERROR: Color32 = Color32::from_rgb(232, 112, 92);
pub(super) fn theme(context: &egui::Context) {
    let mut style = (*context.global_style()).clone();
    use egui::{FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(22.0)),
        (TextStyle::Body, FontId::proportional(14.5)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();
    style.spacing.button_padding = Vec2::new(12.0, 5.0);
    style.spacing.item_spacing = Vec2::new(8.0, 4.0);
    let visuals = &mut style.visuals;
    *visuals = egui::Visuals::dark();
    visuals.weak_text_color = Some(MUTED);
    visuals.window_fill = INK;
    visuals.panel_fill = INK;
    visuals.extreme_bg_color = Color32::from_rgb(14, 10, 6);
    visuals.hyperlink_color = GOLD;
    visuals.selection.bg_fill = RED;
    visuals.selection.stroke = egui::Stroke::new(1.0, GOLD);
    visuals.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(160),
    };
    let widgets = &mut visuals.widgets;
    for (widget, fill, stroke) in [
        (&mut widgets.inactive, LEATHER, GOLD_DIM),
        (&mut widgets.hovered, Color32::from_rgb(78, 56, 36), GOLD),
        (&mut widgets.active, Color32::from_rgb(98, 70, 44), GOLD),
        (&mut widgets.open, Color32::from_rgb(78, 56, 36), GOLD),
    ] {
        widget.weak_bg_fill = fill;
        widget.bg_fill = fill;
        widget.bg_stroke = egui::Stroke::new(1.0, stroke);
        widget.fg_stroke = egui::Stroke::new(1.0, PARCHMENT);
        widget.corner_radius = egui::CornerRadius::same(4);
    }
    // Labels take their colour from the non-interactive widget style.
    widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, PARCHMENT);
    context.set_global_style(style);
}
