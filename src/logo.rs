//! The ForgeBar logo (RezaLabsHQ): an F made from a command bar. The ember is the cursor.
//! The drawings are assets/logo/*.svg. After changing them, refresh the icon files with
//! `cargo test -- --ignored write_icon_files`.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Vec2};

const FULL: &str = include_str!("../assets/logo/forgebar.svg");
/// The same mark, larger in its tile, so it still reads at the size of a tray icon.
const SMALL: &str = include_str!("../assets/logo/forgebar-small.svg");
/// One colour, for the macOS menu bar.
#[cfg(target_os = "macos")]
const MENU: &str = include_str!("../assets/logo/forgebar-menu.svg");

fn render(svg: &str, size: u32) -> Option<egui::ColorImage> {
    egui_extras::image::load_svg_bytes_with_size(svg.as_bytes(), Some(egui::load::SizeHint::Size(size, size))).ok()
}

fn drawing(size: u32) -> &'static str {
    if size <= 48 {
        SMALL
    } else {
        FULL
    }
}

fn rounded_rect_points(rect: Rect, r: f32, steps: usize) -> Vec<Pos2> {
    let mut pts = Vec::new();
    let corners = [
        (rect.right() - r, rect.top() + r, -90.0f32),
        (rect.right() - r, rect.bottom() - r, 0.0),
        (rect.left() + r, rect.bottom() - r, 90.0),
        (rect.left() + r, rect.top() + r, 180.0),
    ];
    for (cx, cy, start) in corners {
        for i in 0..=steps {
            let a = (start + 90.0 * i as f32 / steps as f32).to_radians();
            pts.push(Pos2::new(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

/// Fill a rounded rectangle with a colour that depends on the place (0..1, 0..1).
pub fn paint_gradient(painter: &egui::Painter, rect: Rect, radius: f32, color_at: impl Fn(f32, f32) -> Color32) {
    let color = |p: Pos2| color_at((p.x - rect.left()) / rect.width(), (p.y - rect.top()) / rect.height());
    let pts = rounded_rect_points(rect, radius, 6);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), color(rect.center()));
    for p in &pts {
        mesh.colored_vertex(*p, color(*p));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
}

/// Draw the logo tile into `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect) {
    let ctx = painter.ctx();
    let px = (rect.width() * ctx.pixels_per_point()).round().max(1.0) as u32;
    let id = egui::Id::new(("forgebar-logo", px));
    let texture = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)).or_else(|| {
        let t = ctx.load_texture(format!("logo:{px}"), render(drawing(px), px)?, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        Some(t)
    });
    if let Some(t) = texture {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(t.id(), Rect::from_center_size(rect.center(), Vec2::splat(rect.width())), uv, Color32::WHITE);
    }
}

fn pixels(svg: &str, size: u32) -> Vec<u8> {
    match render(svg, size) {
        Some(img) => img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect(),
        None => vec![0; (size * size * 4) as usize],
    }
}

pub fn icon_data(size: u32) -> egui::IconData {
    egui::IconData { rgba: pixels(drawing(size), size), width: size, height: size }
}

#[cfg(target_os = "macos")]
pub fn menu_bar_icon(size: u32) -> egui::IconData {
    egui::IconData { rgba: pixels(MENU, size), width: size, height: size }
}

#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub fn save_png(path: &std::path::Path, size: u32) -> Result<(), String> {
    let img = image::RgbaImage::from_raw(size, size, pixels(drawing(size), size)).ok_or("bad logo buffer")?;
    img.save(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(svg: &str, size: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(size, size, pixels(svg, size)).unwrap().write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// The Windows icon container: a list of sizes, then the PNG files.
    fn ico() -> Vec<u8> {
        let files: Vec<(u32, Vec<u8>)> = [16, 20, 24, 32, 40, 48, 64, 128, 256].map(|s| (s, png(drawing(s), s))).into();
        let mut out = vec![0, 0, 1, 0, files.len() as u8, 0];
        let mut at = 6 + 16 * files.len() as u32;
        for (size, data) in &files {
            let side = (size % 256) as u8;
            out.extend([side, side, 0, 0, 1, 0, 32, 0]);
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(at.to_le_bytes());
            at += data.len() as u32;
        }
        files.into_iter().for_each(|(_, data)| out.extend(data));
        out
    }

    /// The macOS icon container. Mac icons keep an empty margin around the tile.
    fn icns() -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, size) in [("icp4", 16), ("icp5", 32), ("ic11", 32), ("ic12", 64), ("ic07", 128), ("ic13", 256), ("ic08", 256), ("ic14", 512), ("ic09", 512), ("ic10", 1024)] {
            let data = png(&drawing(size).replace("viewBox=\"0 0 1024 1024\"", "viewBox=\"-124 -124 1272 1272\""), size);
            body.extend(kind.as_bytes());
            body.extend((data.len() as u32 + 8).to_be_bytes());
            body.extend(data);
        }
        let mut out = b"icns".to_vec();
        out.extend((body.len() as u32 + 8).to_be_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn draws_at_every_size_with_clear_corners() {
        for size in [16, 20, 48, 64, 256] {
            let px = pixels(drawing(size), size);
            let alpha = |x: u32, y: u32| px[((y * size + x) * 4 + 3) as usize];
            assert_eq!((alpha(0, 0), alpha(size / 2, size / 2)), (0, 255), "{size}");
        }
    }

    #[test]
    #[ignore = "writes assets/logo"]
    fn write_icon_files() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/logo");
        std::fs::write(dir.join("forgebar.ico"), ico()).unwrap();
        std::fs::write(dir.join("forgebar.icns"), icns()).unwrap();
        std::fs::write(dir.join("forgebar.png"), png(FULL, 256)).unwrap();
    }
}
