//! Aspetto dell'app: fondo nero, pulsanti rettangolari con bordo bianco.

use eframe::egui::{
    Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Margin, Response, RichText, Shadow, Stroke, SystemTheme, TextStyle, Theme, Ui, ViewportCommand,
    vec2,
};
use std::{fs, path::PathBuf, sync::Arc};

pub const BACKGROUND: Color32 = Color32::from_gray(8);
pub const SURFACE: Color32 = Color32::from_gray(16);
pub const SURFACE_HOVER: Color32 = Color32::from_gray(26);
pub const LINE: Color32 = Color32::from_gray(44);
pub const LINE_HOVER: Color32 = Color32::from_gray(120);
pub const TEXT: Color32 = Color32::WHITE;
pub const TEXT_DIM: Color32 = Color32::from_gray(150);
pub const DANGER: Color32 = Color32::from_rgb(255, 92, 92);

pub fn apply(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    // Anche la barra del titolo, se Windows è impostato sul tema chiaro.
    ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
    install_fonts(ctx);

    ctx.all_styles_mut(|style| {
        let sizes = [
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::new(20.0, semibold())),
        ];
        style.text_styles.extend(sizes);
        style.spacing.item_spacing = vec2(10.0, 10.0);
        style.spacing.button_padding = vec2(14.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        // Il testo delle righe non deve rubare il clic alla riga.
        style.interaction.selectable_labels = false;

        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.extreme_bg_color = BACKGROUND;
        visuals.window_fill = SURFACE;
        visuals.window_stroke = Stroke::new(1.0, LINE_HOVER);
        visuals.window_corner_radius = CornerRadius::ZERO;
        visuals.menu_corner_radius = CornerRadius::ZERO;
        visuals.window_shadow = Shadow::NONE;
        visuals.popup_shadow = Shadow::NONE;
        visuals.weak_text_color = Some(TEXT_DIM);
        visuals.selection.bg_fill = Color32::from_gray(80);
        visuals.selection.stroke = Stroke::new(1.0, TEXT);

        // Bordo bianco a riposo, colori invertiti al passaggio del mouse.
        let widgets = &mut visuals.widgets;
        for (widget, fill, border, text) in [
            (&mut widgets.noninteractive, SURFACE, LINE, TEXT),
            (&mut widgets.inactive, Color32::TRANSPARENT, TEXT, TEXT),
            (&mut widgets.hovered, TEXT, TEXT, BACKGROUND),
            (
                &mut widgets.active,
                Color32::from_gray(200),
                TEXT,
                BACKGROUND,
            ),
            (&mut widgets.open, TEXT, TEXT, BACKGROUND),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
            widget.fg_stroke = Stroke::new(1.0, text);
            widget.corner_radius = CornerRadius::ZERO;
            widget.expansion = 0.0;
        }
    });
}

fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Usa Segoe UI se c'è, altrimenti il font incluso in egui.
fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let dir = std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("Fonts"));
    for (family, file) in [
        (FontFamily::Proportional, "segoeui.ttf"),
        (semibold(), "seguisb.ttf"),
    ] {
        let mut names = fallback.clone();
        if let Some(data) = dir.as_ref().and_then(|dir| fs::read(dir.join(file)).ok()) {
            let data = Arc::new(FontData::from_owned(data));
            fonts.font_data.insert(file.to_owned(), data);
            names.insert(0, file.to_owned());
        }
        fonts.families.insert(family, names);
    }
    ctx.set_fonts(fonts);
}

pub fn title(text: &str, size: f32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, semibold()))
        .color(TEXT)
}

pub fn card(border: Color32, fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .inner_margin(Margin::symmetric(16, 12))
}

/// Pulsante principale: pieno a riposo, solo bordo al passaggio del mouse.
pub fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        std::mem::swap(&mut widgets.inactive, &mut widgets.hovered);
        ui.add_enabled(enabled, Button::new(text))
    })
    .inner
}

pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.fg_stroke.color = DANGER;
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            widget.bg_stroke.color = DANGER;
        }
        widgets.hovered.weak_bg_fill = DANGER;
        widgets.active.weak_bg_fill = DANGER;
        ui.button(text)
    })
    .inner
}
