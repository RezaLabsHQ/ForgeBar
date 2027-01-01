//! Shared drawing helpers.

use crate::items::Icon;
use crate::theme::{self, Palette};
use crate::zones::{Goal, Place};
use eframe::egui::{self, text::LayoutJob, Align2, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::sync::Arc;

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// The medium weight, for titles only.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn galley(ui: &Ui, text: &str, f: FontId, color: Color32, max_w: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), f, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(1.0));
    ui.fonts(|fonts| fonts.layout_job(job))
}

pub fn wrapped(ui: &Ui, text: &str, f: FontId, color: Color32, max_w: f32, max_rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_string(), f, color, max_w.max(1.0));
    job.wrap.max_rows = max_rows;
    job.wrap.overflow_character = Some('…');
    ui.fonts(|fonts| fonts.layout_job(job))
}

/// Text starting at `left_center`, cut with "…" at `max_w`. Returns its width.
pub fn text_left(ui: &Ui, painter: &Painter, left_center: Pos2, text: &str, size: f32, color: Color32, max_w: f32) -> f32 {
    if text.is_empty() || max_w <= 4.0 {
        return 0.0;
    }
    let g = galley(ui, text, font(size), color, max_w);
    let w = g.size().x;
    let pos = Pos2::new(left_center.x, left_center.y - g.size().y / 2.0);
    painter.galley(pos, g, color);
    w
}

/// Text ending at `right_center`. Returns its width.
pub fn text_right(ui: &Ui, painter: &Painter, right_center: Pos2, text: &str, size: f32, color: Color32, max_w: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let g = galley(ui, text, font(size), color, max_w);
    let w = g.size().x;
    let pos = Pos2::new(right_center.x - w, right_center.y - g.size().y / 2.0);
    painter.galley(pos, g, color);
    w
}

pub fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    galley(ui, text, font(size), Color32::WHITE, 10_000.0).size().x
}

/// A small key cap ("Ctrl", "K", "↵") ending at `right_center`. Returns its width.
/// `hot` fills it with the accent: that key runs the main action.
pub fn keycap(ui: &Ui, painter: &Painter, right_center: Pos2, label: &str, pal: &Palette, hot: bool) -> f32 {
    let vector = label == "↵";
    let w = keycap_width(ui, label);
    let rect = Rect::from_center_size(Pos2::new(right_center.x - w / 2.0, right_center.y), Vec2::new(w, 20.0));
    let (fill, ink) = if hot { (pal.accent, pal.on(pal.accent)) } else { (pal.fg_a(0.1), pal.text2()) };
    painter.rect_filled(rect, 5.0, fill);
    if vector {
        enter_symbol(painter, rect.center(), 10.0, ink);
    } else {
        painter.text(rect.center(), Align2::CENTER_CENTER, label, font(theme::FONT_SM), ink);
    }
    w
}

fn keycap_width(ui: &Ui, label: &str) -> f32 {
    let text = if label == "↵" { 10.0 } else { text_width(ui, label, theme::FONT_SM) };
    (text + 10.0).max(20.0)
}

/// The Return key symbol (↵) drawn with lines, so it shows whatever fonts are installed.
pub fn enter_symbol(painter: &Painter, c: Pos2, size: f32, color: Color32) {
    let s = size / 2.0;
    let stroke = Stroke::new(1.4_f32, color);
    let top = Pos2::new(c.x + s * 0.8, c.y - s * 0.8);
    let corner = Pos2::new(c.x + s * 0.8, c.y + s * 0.3);
    let tip = Pos2::new(c.x - s * 0.8, c.y + s * 0.3);
    painter.line_segment([top, corner], stroke);
    painter.line_segment([corner, tip], stroke);
    painter.line_segment([tip, Pos2::new(tip.x + s * 0.5, tip.y - s * 0.5)], stroke);
    painter.line_segment([tip, Pos2::new(tip.x + s * 0.5, tip.y + s * 0.5)], stroke);
}

/// A horizontal arrow (← when `left`, otherwise →) drawn with lines.
pub fn arrow(painter: &Painter, c: Pos2, size: f32, color: Color32, left: bool) {
    let s = size / 2.0;
    let d = if left { -1.0 } else { 1.0 };
    let stroke = Stroke::new(1.6_f32, color);
    let tip = Pos2::new(c.x + d * s, c.y);
    painter.line_segment([Pos2::new(c.x - d * s, c.y), tip], stroke);
    painter.line_segment([tip, Pos2::new(tip.x - d * s * 0.6, c.y - s * 0.6)], stroke);
    painter.line_segment([tip, Pos2::new(tip.x - d * s * 0.6, c.y + s * 0.6)], stroke);
}

/// Several key caps, right-aligned. Returns total width.
pub fn keycaps(ui: &Ui, painter: &Painter, right_center: Pos2, labels: &[String], pal: &Palette, hot: bool) -> f32 {
    let mut x = right_center.x;
    for (i, l) in labels.iter().rev().enumerate() {
        if i > 0 {
            x -= 4.0;
        }
        x -= keycap(ui, painter, Pos2::new(x, right_center.y), l, pal, hot && i == 0);
    }
    right_center.x - x
}

/// How wide `keycaps` will be.
pub fn keycaps_width(ui: &Ui, labels: &[String]) -> f32 {
    labels.iter().map(|l| keycap_width(ui, l)).sum::<f32>() + 4.0 * labels.len().saturating_sub(1) as f32
}

fn named_color(pal: &Palette, name: &str) -> Color32 {
    match name {
        "orange" => pal.orange,
        "yellow" => pal.yellow,
        "blue" => pal.blue,
        "purple" => pal.purple,
        "red" => pal.red,
        "magenta" => pal.magenta,
        "green" => pal.green,
        _ => pal.text2(),
    }
}

/// A line icon on a quiet tile, so commands line up with full-size app icons.
pub fn tile(painter: &Painter, rect: Rect, name: &str, color: &str, pal: &Palette) {
    let ink = if pal.colored_icons { named_color(pal, color) } else { pal.text2() };
    let fill = if pal.colored_icons { ink.gamma_multiply(0.16) } else { pal.fg_a(0.07) };
    painter.rect_filled(rect, rect.width() * 0.25, fill);
    crate::icons::paint(painter, rect.center(), (rect.width() * 0.7).round(), name, ink);
}

/// A small screen with a place marked on it.
fn place_icon(painter: &Painter, rect: Rect, id: &str, pal: &Palette) {
    let Some(place) = Place::find(id) else { return };
    let Some(part) = place.part(false) else {
        let name = match place.goal {
            Goal::NextScreen => "monitor",
            Goal::Back => "rotate-cw",
            _ => "crosshair",
        };
        return tile(painter, rect, name, "blue", pal);
    };
    let ink = if pal.colored_icons { pal.blue } else { pal.text2() };
    painter.rect_filled(rect, rect.width() * 0.25, if pal.colored_icons { ink.gamma_multiply(0.16) } else { pal.fg_a(0.07) });
    let screen = Rect::from_center_size(rect.center(), (rect.size() * Vec2::new(0.68, 0.52)).round());
    painter.rect_stroke(screen, 2.0, Stroke::new(1.0_f32, ink.gamma_multiply(0.7)), StrokeKind::Outside);
    painter.rect_filled(crate::zones::frame(part, screen, 0.0), 1.0, ink);
}

/// Draw an emoji to fit `size`. Joined ones, such as a family, show their parts side by side.
pub fn emoji(painter: &Painter, center: Pos2, size: f32, symbol: &str, color: Color32) {
    let shown = visible_emoji(symbol);
    let fit = [1.0, 0.7, 0.5, 0.4][shown.chars().count().clamp(1, 4) - 1];
    painter.text(center, Align2::CENTER_CENTER, shown, FontId::new(size * fit, FontFamily::Name("emoji".into())), color);
}

/// Whether the fonts have this emoji. The newest ones can be missing.
pub fn can_draw_emoji(ctx: &egui::Context, symbol: &str) -> bool {
    let font = FontId::new(30.0, FontFamily::Name("emoji".into()));
    ctx.fonts(|f| f.has_glyphs(&font, &visible_emoji(symbol)))
}

/// Without the invisible characters that only join or style emoji.
fn visible_emoji(symbol: &str) -> String {
    symbol.chars().filter(|c| !matches!(c, '\u{fe0f}' | '\u{200d}' | '\u{20e3}' | '\u{e0020}'..='\u{e007f}')).collect()
}

/// Draw an item icon; app icons load from disk (svg/png) and fall back to their letter.
pub fn icon(ui: &Ui, painter: &Painter, rect: Rect, icon: &Icon, pal: &Palette, finder: &mut crate::apps::IconFinder) {
    match icon {
        Icon::Tile(name, color) => tile(painter, rect, name, color, pal),
        Icon::Emoji(e) => {
            emoji(painter, rect.center(), rect.height() * 0.85, e, pal.text());
        }
        Icon::Place(id) => place_icon(painter, rect, id, pal),
        Icon::Folder => tile(painter, rect, "folder", "blue", pal),
        Icon::Document => tile(painter, rect, "file", "gray", pal),
        Icon::File(name) => {
            if let Some(id) = finder.texture(ui.ctx(), name) {
                painter.image(id, rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            } else {
                // "org.gnome.Files" shows F, "Notepad" shows N.
                let last = if name.contains(' ') { name.as_str() } else { name.rsplit(['.', '/']).next().unwrap_or(name) };
                let letter: String = last.chars().take(1).flat_map(char::to_uppercase).collect();
                painter.rect_filled(rect, rect.width() * 0.25, pal.fg_a(0.07));
                painter.text(rect.center(), Align2::CENTER_CENTER, letter, medium(rect.height() * 0.6), pal.text2());
            }
        }
    }
}

pub fn hline(painter: &Painter, left: f32, right: f32, y: f32, color: Color32) {
    painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], Stroke::new(1.0_f32, color));
}

/// IBM Plex ships inside the app. System fonts only fill in symbols Plex does not have,
/// except on macOS, where the system's own font comes first.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let bundled: [(&str, &'static [u8], FontFamily); 3] = [
        ("plex", include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"), FontFamily::Proportional),
        ("plex-mono", include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"), FontFamily::Monospace),
        ("plex-medium", include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf"), FontFamily::Name("medium".into())),
    ];
    // Symbol fonts (arrows, ticks, technical signs) on Fedora, Debian/Ubuntu, Arch, Windows and macOS.
    let fallbacks = [
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/google-noto-vf/NotoSansSymbols[wght].ttf",
        "/usr/share/fonts/google-noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/google-noto-sans-symbols-2-fonts/NotoSansSymbols2-Regular.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
    ];
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.insert(FontFamily::Name("medium".into()), defaults);
    for (key, bytes, family) in bundled {
        fonts.font_data.insert(key.into(), Arc::new(egui::FontData::from_static(bytes)));
        fonts.families.entry(family).or_default().insert(0, key.into());
    }
    #[cfg(target_os = "macos")]
    for (key, file, families) in [
        ("sf", "SFNS.ttf", &[FontFamily::Proportional, FontFamily::Name("medium".into())][..]),
        ("sf-mono", "SFNSMono.ttf", &[FontFamily::Monospace][..]),
    ] {
        let Ok(bytes) = std::fs::read(std::path::Path::new("/System/Library/Fonts").join(file)) else { continue };
        fonts.font_data.insert(key.into(), Arc::new(egui::FontData::from_owned(bytes)));
        for family in families {
            fonts.families.entry(family.clone()).or_default().insert(0, key.into());
        }
    }
    for (i, path) in fallbacks.iter().enumerate() {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let key = format!("symbols{i}");
        fonts.font_data.insert(key.clone(), Arc::new(egui::FontData::from_owned(bytes)));
        if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
            // After the built-in emoji fonts so emoji keep their glyphs.
            f.push(key);
        }
    }
    // Every emoji, for the emoji view; elsewhere only where nothing else has the character.
    fonts.font_data.insert("noto-emoji".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/NotoEmoji-Regular.ttf"))));
    fonts.families.entry(FontFamily::Proportional).or_default().push("noto-emoji".into());
    let mut emoji = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    emoji.insert(0, "noto-emoji".into());
    fonts.families.insert(FontFamily::Name("emoji".into()), emoji);
    ctx.set_fonts(fonts);
}

pub fn setup_style(ctx: &egui::Context, pal: &Palette) {
    #[cfg(target_os = "macos")]
    crate::platform::follow_theme(pal.dark);
    // egui keeps a style per theme and follows the system's; stay on the one set up here.
    ctx.set_theme(if pal.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.set_visuals(if pal.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
    let accent = pal.accent;
    let hairline = Stroke::new(1.0_f32, pal.separator());
    ctx.style_mut(|s| {
        let v = &mut s.visuals;
        v.selection.bg_fill = accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0_f32, pal.text());
        v.text_cursor.stroke = Stroke::new(2.0_f32, accent);
        v.extreme_bg_color = pal.fg_a(0.06);
        v.panel_fill = pal.window;
        v.window_fill = pal.panel();
        v.window_stroke = hairline;
        v.window_corner_radius = 12.into();
        v.menu_corner_radius = 10.into();
        v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(50) };
        v.slider_trailing_fill = true;
        v.widgets.noninteractive.fg_stroke.color = pal.text();
        v.widgets.noninteractive.bg_stroke = hairline;
        for (w, strength) in [(&mut v.widgets.inactive, 0.08), (&mut v.widgets.hovered, 0.13), (&mut v.widgets.active, 0.18), (&mut v.widgets.open, 0.13)] {
            w.bg_fill = pal.fg_a(strength);
            w.weak_bg_fill = pal.fg_a(strength);
            w.fg_stroke.color = pal.text();
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = 8.into();
            w.expansion = 0.0;
        }
        // The ring around the field or button the keyboard is on.
        v.widgets.hovered.bg_stroke = hairline;
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent);
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.scroll = egui::style::ScrollStyle { bar_width: 6.0, floating_allocated_width: 0.0, ..egui::style::ScrollStyle::floating() };
        s.text_styles.insert(egui::TextStyle::Body, font(theme::FONT_MD));
        s.text_styles.insert(egui::TextStyle::Button, font(theme::FONT_MD));
        s.text_styles.insert(egui::TextStyle::Small, font(theme::FONT_SM));
        s.text_styles.insert(egui::TextStyle::Heading, medium(theme::FONT_XL));
        s.text_styles.insert(egui::TextStyle::Monospace, mono(theme::FONT_MD));
    });
}

pub const FIELD_MARGIN: egui::Margin = egui::Margin::symmetric(10, 6);

/// A one-line text field with the app's padding.
pub fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(FIELD_MARGIN)
}

/// A switch. Returns true when it was flipped.
pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str, pal: &Palette) -> bool {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(36.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, name));
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let p = ui.painter();
    p.rect_filled(rect, 10.0, if *on { pal.accent } else { pal.fg_a(if resp.hovered() { 0.24 } else { 0.18 }) });
    let knob = Pos2::new(egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t), rect.center().y);
    // Mac switches have a white knob, whatever the theme.
    let ink = if cfg!(target_os = "macos") { Color32::WHITE } else { if *on { pal.on(pal.accent) } else { pal.fg } };
    p.circle_filled(knob, 7.0, ink);
    focus_ring(ui, &resp, rect, 10.0, pal);
    resp.changed()
}

/// A row of choices where one is always picked. Returns true when the pick changed.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], pal: &Palette) -> bool {
    let widths: Vec<f32> = options.iter().map(|(_, l)| text_width(ui, l, theme::FONT_MD) + 24.0).collect();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(widths.iter().sum::<f32>() + 4.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, pal.fg_a(0.07));
    let mut x = rect.left() + 2.0;
    let mut changed = false;
    for (i, ((v, label), w)) in options.iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(w, 24.0));
        let resp = ui.interact(r, ui.id().with(("segment", label, i)), Sense::click());
        let on = *v == *value;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, ui.is_enabled(), on, *label));
        if on {
            ui.painter().rect_filled(r, 6.0, pal.fg_a(0.14));
        }
        let color = if on || resp.hovered() { pal.text() } else { pal.text2() };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, font(theme::FONT_MD), color);
        focus_ring(ui, &resp, r, 6.0, pal);
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
        x += w;
    }
    changed
}

pub fn focus_ring(ui: &Ui, resp: &egui::Response, rect: Rect, radius: f32, pal: &Palette) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), radius + 2.0, Stroke::new(1.5_f32, pal.accent), egui::StrokeKind::Outside);
    }
}

fn local(time: i64) -> Option<jiff::ZonedDateTime> {
    Some(jiff::Timestamp::from_second(time).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

/// The day as people say it: "Today", "Yesterday", "Monday", then the month.
pub fn day_name(time: i64) -> String {
    let Some(then) = local(time) else { return "Earlier".into() };
    let days = then.date().until(jiff::ZonedDateTime::now().date()).map_or(i32::MAX, |span| span.get_days());
    match days {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => then.strftime("%A").to_string(),
        _ => then.strftime("%B %Y").to_string(),
    }
}

/// "today at 14:05", or the date.
pub fn moment(time: i64) -> String {
    let Some(then) = local(time) else { return "long ago".into() };
    let clock = then.strftime("%H:%M");
    match day_name(time).as_str() {
        day @ ("Today" | "Yesterday") => format!("{} at {clock}", day.to_lowercase()),
        _ => format!("on {} at {clock}", then.strftime("%-d %b %Y")),
    }
}

/// Checks only: once the window has settled, save what it shows to `path` and close it.
pub fn save_picture(ctx: &egui::Context, path: &std::path::Path, frame: u32, asked: &mut bool) {
    ctx.request_repaint();
    if frame >= 120 && !*asked {
        *asked = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }
    let shot = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
    if let Some(shot) = &shot {
        let [w, h] = shot.size.map(|v| v as u32);
        let bytes = shot.pixels.iter().flat_map(|c| c.to_array()).collect();
        let saved = image::RgbaImage::from_raw(w, h, bytes).map(|picture| picture.save(path));
        if !matches!(saved, Some(Ok(()))) {
            eprintln!("could not save {}", path.display());
        }
    }
    if shot.is_some() || frame > 600 {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Window options shared by the launcher and the settings window. `in_dock` is for macOS.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub fn native_options(viewport: egui::ViewportBuilder, in_dock: bool) -> eframe::NativeOptions {
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    {
        // A launcher stays out of the Dock. Settings are in it while open, so they can be found again.
        options.event_loop_builder = Some(Box::new(move |builder| {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            builder.with_activation_policy(if in_dock { ActivationPolicy::Regular } else { ActivationPolicy::Accessory });
        }));
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_dark_get_the_same_sizes() {
        for theme in [crate::settings::ThemeChoice::Light, crate::settings::ThemeChoice::Dark] {
            let ctx = egui::Context::default();
            setup_fonts(&ctx);
            setup_style(&ctx, &Palette::for_settings(&crate::settings::Settings { theme, ..Default::default() }, false));
            // Whatever theme the system reports afterwards.
            for system in [egui::Theme::Light, egui::Theme::Dark] {
                let _ = ctx.run(egui::RawInput { system_theme: Some(system), ..Default::default() }, |_| {});
                assert_eq!(ctx.style().text_styles[&egui::TextStyle::Body], font(theme::FONT_MD));
            }
        }
    }

    #[test]
    fn times_read_like_people_say_them() {
        let now = crate::store::now_i64();
        assert_eq!(day_name(now), "Today");
        assert!(moment(now).starts_with("today at "));
        assert_eq!(day_name(1_700_000_000), "November 2023");
        assert!(moment(1_700_000_000).contains("Nov 2023 at "));
        assert_eq!((day_name(i64::MAX).as_str(), moment(i64::MAX).as_str()), ("Earlier", "long ago"));
    }

    #[test]
    fn only_the_newest_emoji_are_missing() {
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let missing: Vec<String> = crate::emoji::all().into_iter().filter(|e| !can_draw_emoji(&ctx, e.symbol)).map(|e| e.name.to_string()).collect();
        assert!(missing.len() <= 8, "{} without a glyph: {missing:?}", missing.len());
    }
}
