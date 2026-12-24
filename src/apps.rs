//! Installed applications and their icons. Finding and starting apps is platform
//! work (see `platform`); this module holds what every platform shares.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct App {
    pub id: String, // desktop file id, e.g. org.gnome.Nautilus.desktop
    pub name: String,
    pub generic_name: String,
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub exec: String,
    pub icon: String,
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub terminal: bool,
    pub keywords: Vec<String>,
    pub path: PathBuf,
}

pub fn load_apps() -> Vec<App> {
    let mut apps = crate::platform::load_apps();
    apps.sort_by_cached_key(|a| crate::search::name_order(&a.name));
    apps
}

pub fn launch(app: &App) -> Result<(), String> {
    crate::platform::launch(app)
}

// ---------- icons ----------

pub struct IconFinder {
    roots: Vec<PathBuf>,
    themes: Vec<String>,
    cache: HashMap<String, Option<String>>,
    textures: HashMap<String, Option<eframe::egui::TextureHandle>>,
}

/// The biggest PNG inside a macOS .icns file (every icon since macOS 10.7 has one).
fn largest_icns_png(data: &[u8]) -> Option<&[u8]> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if data.get(..4)? != b"icns" {
        return None;
    }
    let mut at = 8usize;
    let mut best: Option<&[u8]> = None;
    while let Some(head) = data.get(at..at.checked_add(8)?) {
        let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if len < 8 {
            break;
        }
        let end = at.checked_add(len)?;
        let Some(body) = data.get(at + 8..end) else { break };
        if body.starts_with(PNG) && best.map(|b| body.len() > b.len()).unwrap_or(true) {
            best = Some(body);
        }
        at = end;
    }
    best
}

/// Decode a png/svg/icns icon file into an egui image (svg rasterised at `px`).
fn decode_icon(path: &str, px: u32) -> Option<eframe::egui::ColorImage> {
    let bytes = std::fs::read(path).ok()?;
    let lower = path.to_lowercase();
    if lower.ends_with(".svg") {
        return egui_extras::image::load_svg_bytes_with_size(&bytes, Some(eframe::egui::load::SizeHint::Size(px, px))).ok();
    }
    let bytes = if lower.ends_with(".icns") { largest_icns_png(&bytes)?.to_vec() } else { bytes };
    let img = image::load_from_memory(&bytes).ok()?;
    let img = if img.width() > px * 2 { img.thumbnail(px * 2, px * 2) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(eframe::egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

impl IconFinder {
    pub fn new() -> IconFinder {
        let roots = crate::platform::icon_roots();
        let mut themes = Vec::new();
        if let Some(t) = crate::platform::icon_theme() {
            themes.push(t);
        }
        for t in ["hicolor", "Adwaita", "breeze", "Papirus"] {
            if !themes.iter().any(|x| x == t) {
                themes.push(t.to_string());
            }
        }
        IconFinder { roots, themes, cache: HashMap::new(), textures: HashMap::new() }
    }

    /// The icon as a ready texture, loaded once and kept for the window's life.
    pub fn texture(&mut self, ctx: &eframe::egui::Context, name: &str) -> Option<eframe::egui::TextureId> {
        if let Some(t) = self.textures.get(name) {
            return t.as_ref().map(|t| t.id());
        }
        let handle = self.find(name).and_then(|path| {
            let img = decode_icon(&path, 64);
            if img.is_none() && std::env::var_os("FORGEBAR_DEBUG").is_some() {
                eprintln!("icon {name}: could not decode {path}");
            }
            img.map(|img| ctx.load_texture(format!("icon:{name}"), img, eframe::egui::TextureOptions::LINEAR))
        });
        if handle.is_none() && std::env::var_os("FORGEBAR_DEBUG").is_some() {
            eprintln!("icon {name}: not found");
        }
        let id = handle.as_ref().map(|t| t.id());
        self.textures.insert(name.to_string(), handle);
        id
    }

    /// File path (png/svg) for an icon name, cached.
    pub fn find(&mut self, name: &str) -> Option<String> {
        if name.is_empty() {
            return None;
        }
        if let Some(v) = self.cache.get(name) {
            return v.clone();
        }
        let found = self.lookup(name);
        self.cache.insert(name.to_string(), found.clone());
        found
    }

    fn lookup(&self, name: &str) -> Option<String> {
        let p = Path::new(name);
        if p.is_absolute() {
            return if p.is_file() { Some(name.to_string()) } else { None };
        }
        // Some desktop files name the icon with its extension.
        let name = name.strip_suffix(".png").or_else(|| name.strip_suffix(".svg")).unwrap_or(name);
        let sizes = [
            "scalable", "256x256", "128x128", "96x96", "64x64", "72x72", "48x48", "512x512", "192x192", "36x36", "32x32", "24x24", "22x22", "16x16", "symbolic", "64", "48", "32", "22",
        ];
        for theme in &self.themes {
            for root in &self.roots {
                let base = root.join(theme);
                if !base.is_dir() {
                    continue;
                }
                for size in sizes {
                    for ctx in ["apps", "places", "devices", "mimetypes", "categories", "preferences"] {
                        for ext in ["svg", "png"] {
                            let c = base.join(size).join(ctx).join(format!("{name}.{ext}"));
                            if c.is_file() {
                                return Some(c.to_string_lossy().to_string());
                            }
                            let c2 = base.join(ctx).join(size).join(format!("{name}.{ext}"));
                            if c2.is_file() {
                                return Some(c2.to_string_lossy().to_string());
                            }
                        }
                    }
                }
            }
        }
        for ext in ["png", "svg"] {
            let c = PathBuf::from("/usr/share/pixmaps").join(format!("{name}.{ext}"));
            if c.is_file() {
                return Some(c.to_string_lossy().to_string());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::largest_icns_png;

    #[test]
    fn icns_picks_the_largest_png_and_survives_bad_data() {
        let png = |n: usize| [b"\x89PNG\r\n\x1a\n".to_vec(), vec![0; n]].concat();
        let mut f = b"icns\0\0\0\0".to_vec();
        for body in [png(4), png(40), vec![1, 2, 3]] {
            f.extend(b"ic07");
            f.extend((body.len() as u32 + 8).to_be_bytes());
            f.extend(body);
        }
        assert_eq!(largest_icns_png(&f).map(|b| b.len()), Some(48));
        assert!(largest_icns_png(b"nope").is_none());
        // A length that points past the end must not panic.
        assert!(largest_icns_png(b"icns\0\0\0\0ic07\xff\xff\xff\xffabc").is_none());
    }
}
