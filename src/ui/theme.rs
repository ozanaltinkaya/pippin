//! The look of pippin's own windows (the Hosts window): a palette for light
//! and dark, the Inter typeface, and a few widgets egui doesn't style the
//! way we want (buttons, switches, segmented controls, settings cards).

use std::sync::Arc;

use egui::{
    Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout, Margin, Painter,
    Pos2, Rect, Response, Sense, Shadow, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

const INTER: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

/// Height of buttons, fields and segmented controls.
pub const CONTROL_HEIGHT: f32 = 32.0;
const RADIUS: u8 = 8;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    /// Main content background.
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub input: Color32,
    /// Hovered rows and buttons.
    pub hover: Color32,
    /// The selected sidebar row.
    pub selected: Color32,
    pub success: Color32,
    pub danger: Color32,
    /// A switch that is off.
    pub toggle_off: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(0x16, 0x17, 0x1c),
            sidebar: Color32::from_rgb(0x1d, 0x1e, 0x25),
            card: Color32::from_rgb(0x22, 0x24, 0x2c),
            border: Color32::from_rgb(0x30, 0x33, 0x3e),
            text: Color32::from_rgb(0xec, 0xed, 0xf3),
            weak: Color32::from_rgb(0x95, 0x98, 0xaa),
            accent: Color32::from_rgb(0x5b, 0x6c, 0xff),
            accent_hover: Color32::from_rgb(0x70, 0x7f, 0xff),
            input: Color32::from_rgb(0x19, 0x1a, 0x20),
            hover: Color32::from_rgb(0x2a, 0x2c, 0x36),
            selected: Color32::from_rgb(0x2c, 0x30, 0x52),
            success: Color32::from_rgb(0x34, 0xc7, 0x59),
            danger: Color32::from_rgb(0xff, 0x6b, 0x61),
            toggle_off: Color32::from_rgb(0x3a, 0x3d, 0x4a),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(0xf6, 0xf7, 0xf9),
            sidebar: Color32::from_rgb(0xec, 0xee, 0xf2),
            card: Color32::WHITE,
            border: Color32::from_rgb(0xdd, 0xe0, 0xe7),
            text: Color32::from_rgb(0x1b, 0x1c, 0x22),
            weak: Color32::from_rgb(0x6a, 0x6e, 0x7c),
            accent: Color32::from_rgb(0x48, 0x58, 0xf0),
            accent_hover: Color32::from_rgb(0x3a, 0x49, 0xdc),
            input: Color32::WHITE,
            hover: Color32::from_rgb(0xe2, 0xe5, 0xec),
            selected: Color32::from_rgb(0xdc, 0xe1, 0xff),
            success: Color32::from_rgb(0x22, 0xa8, 0x48),
            danger: Color32::from_rgb(0xe0, 0x3b, 0x30),
            toggle_off: Color32::from_rgb(0xcf, 0xd2, 0xda),
        }
    }
}

/// The font family for headings and labels that need weight.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, semibold())
}

/// Installs the fonts and styles `ctx` with `palette`.
pub fn apply(ctx: &egui::Context, palette: &Palette) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(INTER)));
    fonts.font_data.insert("inter-semibold".into(), Arc::new(FontData::from_static(INTER_SEMIBOLD)));
    let fallbacks = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    let mut bold = vec!["inter-semibold".to_owned()];
    bold.extend(fallbacks);
    fonts.families.insert(semibold(), bold);
    ctx.set_fonts(fonts);

    ctx.set_theme(if palette.dark { egui::Theme::Dark } else { egui::Theme::Light });
    let palette = *palette;
    ctx.all_styles_mut(move |style| {
        style.text_styles = [
            (TextStyle::Small, font(12.0)),
            (TextStyle::Body, font(14.0)),
            (TextStyle::Button, font(14.0)),
            (TextStyle::Heading, font_semibold(22.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = vec2(8.0, 8.0);
        s.button_padding = vec2(14.0, 6.0);
        s.interact_size.y = CONTROL_HEIGHT;
        s.text_edit_width = 280.0;
        s.scroll.floating = true;
        s.scroll.bar_width = 6.0;
        style.interaction.tooltip_delay = 0.4;

        let v = &mut style.visuals;
        *v = if palette.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = Some(palette.text);
        v.weak_text_color = Some(palette.weak);
        v.panel_fill = palette.bg;
        v.window_fill = palette.card;
        v.window_stroke = Stroke::new(1.0, palette.border);
        v.window_corner_radius = CornerRadius::same(14);
        v.window_shadow = Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(90) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(60) };
        v.menu_corner_radius = CornerRadius::same(RADIUS);
        v.extreme_bg_color = palette.input;
        v.text_edit_bg_color = Some(palette.input);
        v.faint_bg_color = palette.card;
        v.hyperlink_color = palette.accent;
        v.error_fg_color = palette.danger;
        v.selection.bg_fill = palette.accent.gamma_multiply(if palette.dark { 0.45 } else { 0.3 });
        v.selection.stroke = Stroke::new(1.5, palette.accent);
        v.text_cursor.stroke = Stroke::new(2.0, palette.accent);
        let radius = CornerRadius::same(RADIUS);
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, palette.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, palette.text);
        w.noninteractive.corner_radius = radius;
        for (state, fill, stroke) in [
            (&mut w.inactive, palette.card, palette.border),
            (&mut w.hovered, palette.hover, palette.weak.gamma_multiply(0.6)),
            (&mut w.active, palette.hover, palette.accent),
            (&mut w.open, palette.hover, palette.border),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.fg_stroke = Stroke::new(1.0, palette.text);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
    });
}

/// Mixes `a` toward `b` by `t`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Danger,
}

/// Small line icons, drawn rather than taken from a font.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Plus,
    Minus,
    Play,
    Stop,
    Eye,
    EyeOff,
}

pub fn paint_icon(p: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let h = size / 2.0;
    let stroke = Stroke::new(1.7, color);
    match icon {
        Icon::Plus => {
            p.line_segment([center - vec2(h, 0.0), center + vec2(h, 0.0)], stroke);
            p.line_segment([center - vec2(0.0, h), center + vec2(0.0, h)], stroke);
        }
        Icon::Minus => {
            p.line_segment([center - vec2(h, 0.0), center + vec2(h, 0.0)], stroke);
        }
        Icon::Play => {
            let pts = vec![center + vec2(-h * 0.7, -h), center + vec2(h, 0.0), center + vec2(-h * 0.7, h)];
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(center, Vec2::splat(size * 0.8)), 2.0, color);
        }
        Icon::Eye | Icon::EyeOff => {
            // An almond outline with a pupil.
            let pts: Vec<Pos2> = (0..=32)
                .map(|i| {
                    let a = i as f32 / 32.0 * std::f32::consts::TAU;
                    center + vec2(a.cos() * h * 1.1, a.sin() * h * 0.62 * a.sin().abs().sqrt())
                })
                .collect();
            p.add(egui::Shape::closed_line(pts, Stroke::new(1.5, color)));
            p.circle_filled(center, h * 0.34, color);
            if icon == Icon::EyeOff {
                p.line_segment([center + vec2(-h, -h), center + vec2(h, h)], Stroke::new(1.6, color));
            }
        }
    }
}

/// A button in our style. Disabled buttons are drawn faded and ignore clicks.
pub fn button(ui: &mut Ui, pal: &Palette, kind: Kind, icon: Option<Icon>, text: &str, enabled: bool) -> Response {
    let font = font_semibold(13.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let width = galley.size().x + icon_w + 30.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), sense);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, stroke, fg) = match kind {
        Kind::Primary => {
            let fill = if pressed {
                mix(pal.accent, Color32::BLACK, 0.12)
            } else if hovered {
                pal.accent_hover
            } else {
                pal.accent
            };
            (fill, Stroke::NONE, Color32::WHITE)
        }
        Kind::Secondary => {
            let fill = if hovered || pressed { pal.hover } else { pal.card };
            (fill, Stroke::new(1.0, pal.border), pal.text)
        }
        Kind::Danger => {
            let fill = if hovered || pressed { pal.danger.gamma_multiply(0.14) } else { pal.card };
            (fill, Stroke::new(1.0, pal.danger.gamma_multiply(0.55)), pal.danger)
        }
    };
    let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let p = ui.painter();
    if kind == Kind::Primary && enabled {
        // A faint drop shadow lifts the main action.
        p.rect_filled(rect.translate(vec2(0.0, 1.0)), RADIUS, Color32::from_black_alpha(40));
    }
    p.rect(rect, RADIUS, fade(fill), Stroke::new(stroke.width, fade(stroke.color)), StrokeKind::Inside);
    let content_w = galley.size().x + icon_w;
    let mut x = rect.center().x - content_w / 2.0;
    if let Some(icon) = icon {
        paint_icon(p, icon, pos2(x + 6.0, rect.center().y), 10.0, fade(fg));
        x += icon_w;
    }
    p.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fade(fg));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A square, borderless icon button, e.g. the sidebar's + and −.
pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, size: f32, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let p = ui.painter();
    if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
        p.rect_filled(rect, 6.0, pal.hover);
    }
    let color = if enabled { pal.text } else { pal.weak.gamma_multiply(0.5) };
    paint_icon(p, icon, rect.center(), size * 0.42, color);
    response
}

/// An on/off switch. Returns a response that is `changed()` when flipped.
pub fn toggle(ui: &mut Ui, pal: &Palette, on: &mut bool) -> Response {
    let size = vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *on, ""));
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let p = ui.painter();
    let mut track = mix(pal.toggle_off, pal.accent, t);
    if response.hovered() {
        track = mix(track, if pal.dark { Color32::WHITE } else { Color32::BLACK }, 0.06);
    }
    let r = size.y / 2.0;
    p.rect_filled(rect, r, track);
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    let knob = pos2(x, rect.center().y);
    p.circle_filled(knob + vec2(0.0, 1.0), r - 2.5, Color32::from_black_alpha(45));
    p.circle_filled(knob, r - 3.0, Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row of mutually exclusive options. Returns true when the choice changed.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, pal: &Palette, value: &mut T, options: &[(T, &str)]) -> bool {
    let font = font(13.0);
    let bold = font_semibold(13.0);
    let seg_w = options
        .iter()
        .map(|(_, label)| ui.painter().layout_no_wrap((*label).to_owned(), bold.clone(), pal.text).size().x + 28.0)
        .fold(0.0, f32::max);
    let size = vec2(seg_w * options.len() as f32 + 4.0, CONTROL_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let track = if pal.dark { pal.input } else { pal.sidebar };
    ui.painter().rect(rect, RADIUS, track, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    let mut changed = false;
    for (i, (option, label)) in options.iter().enumerate() {
        let seg = Rect::from_min_size(rect.min + vec2(2.0 + seg_w * i as f32, 2.0), vec2(seg_w, size.y - 4.0));
        let response = ui.interact(seg, ui.id().with(("segment", i)), Sense::click());
        let selected = *value == *option;
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
        let p = ui.painter();
        if selected {
            let fill = if pal.dark { pal.hover } else { Color32::WHITE };
            p.rect_filled(seg.translate(vec2(0.0, 1.0)), RADIUS - 2, Color32::from_black_alpha(30));
            p.rect_filled(seg, RADIUS - 2, fill);
        } else if response.hovered() {
            p.rect_filled(seg, RADIUS - 2, pal.hover.gamma_multiply(0.6));
        }
        let (f, c) = if selected { (bold.clone(), pal.text) } else { (font.clone(), pal.weak) };
        p.text(seg.center(), egui::Align2::CENTER_CENTER, *label, f, c);
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    changed
}

/// A small caps-style section title above a card.
pub fn section_title(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text.to_uppercase()).font(font_semibold(11.0)).color(pal.weak).extra_letter_spacing(0.6));
    ui.add_space(2.0);
}

/// A rounded card holding settings rows.
pub fn card<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(pal.card)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(16, 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner
}

/// One row of a card: a label (and optional caption) on the left, the
/// control on the right, both centered vertically. Rows after the first get
/// a divider above.
pub fn row(ui: &mut Ui, pal: &Palette, first: bool, label: &str, caption: Option<&str>, control: impl FnOnce(&mut Ui)) {
    let height = if caption.is_some() { 60.0 } else { 52.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    if !first {
        p.hline(rect.x_range(), rect.top(), Stroke::new(1.0, pal.border));
    }
    let wrap = |text: &str, font: FontId, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() * 0.48);
        p.layout_job(job)
    };
    let label = wrap(label, font(14.0), pal.text);
    let caption = caption.map(|c| wrap(c, font(12.0), pal.weak));
    let total = label.size().y + caption.as_ref().map_or(0.0, |c| c.size().y + 2.0);
    let mut y = rect.center().y - total / 2.0;
    let label_h = label.size().y;
    p.galley(pos2(rect.left(), y), label, pal.text);
    if let Some(c) = caption {
        y += label_h + 2.0;
        p.galley(pos2(rect.left(), y), c, pal.weak);
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        control(ui);
    });
}

/// Avatar colors, picked per host so each keeps its color.
const AVATARS: [(Color32, Color32); 6] = [
    (Color32::from_rgb(0x6f, 0x8c, 0xff), Color32::from_rgb(0x45, 0x32, 0xd6)),
    (Color32::from_rgb(0x4f, 0xd1, 0xc5), Color32::from_rgb(0x1f, 0x8a, 0xa8)),
    (Color32::from_rgb(0xff, 0x9a, 0x62), Color32::from_rgb(0xe0, 0x4e, 0x5e)),
    (Color32::from_rgb(0xb3, 0x8b, 0xff), Color32::from_rgb(0x7b, 0x3f, 0xd6)),
    (Color32::from_rgb(0x8b, 0xe0, 0x6a), Color32::from_rgb(0x2f, 0x9e, 0x5a)),
    (Color32::from_rgb(0xff, 0xc8, 0x57), Color32::from_rgb(0xe5, 0x8a, 0x1f)),
];

fn seed(key: &str) -> usize {
    key.bytes().fold(5381usize, |h, b| h.wrapping_mul(33) ^ b as usize)
}

/// A rounded square with the host's initial over a diagonal gradient, and a
/// green dot while connected.
pub fn avatar(p: &Painter, pal: &Palette, rect: Rect, key: &str, name: &str, connected: bool, ring: Color32) {
    let (top, bottom) = AVATARS[seed(key) % AVATARS.len()];
    let radius = rect.width() * 0.28;
    gradient_rect(p, rect, radius, top, bottom);
    let initial: String = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
    p.text(rect.center(), egui::Align2::CENTER_CENTER, initial, font_semibold(rect.height() * 0.44), Color32::WHITE);
    if connected {
        let r = (rect.width() * 0.16).max(4.5);
        let c = rect.right_bottom() - vec2(r * 0.55, r * 0.55);
        p.circle_filled(c, r + 2.0, ring);
        p.circle_filled(c, r, pal.success);
    }
}

/// A rounded rectangle filled with a top-left to bottom-right gradient.
fn gradient_rect(p: &Painter, rect: Rect, radius: f32, from: Color32, to: Color32) {
    // Fill the rounded outline as a fan, coloring each vertex by its
    // position along the diagonal.
    let mut points = Vec::with_capacity(28);
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (rect.right_bottom() - vec2(r, r), 0.0),
        (rect.left_bottom() + vec2(r, -r), 0.25),
        (rect.left_top() + vec2(r, r), 0.5),
        (rect.right_top() + vec2(-r, r), 0.75),
    ];
    for (c, start) in corners {
        for i in 0..=6 {
            let a = (start + 0.25 * i as f32 / 6.0) * std::f32::consts::TAU;
            points.push(c + r * vec2(a.cos(), a.sin()));
        }
    }
    let diag = (rect.max - rect.min).length_sq().max(1.0);
    let mut mesh = egui::Mesh::default();
    let center = rect.center();
    let color_at = |q: Pos2| mix(from, to, ((q - rect.min).dot(rect.max - rect.min) / diag).clamp(0.0, 1.0));
    mesh.colored_vertex(center, color_at(center));
    for q in &points {
        mesh.colored_vertex(*q, color_at(*q));
    }
    let n = points.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(mesh);
}

/// A colored dot followed by a short status text.
pub fn status(ui: &mut Ui, color: Color32, text: &str, text_color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, color);
        ui.label(egui::RichText::new(text).font(font(13.0)).color(text_color));
    });
}
