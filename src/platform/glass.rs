//! Real blur behind the window, asked from the system's own compositor:
//! KWin on Linux, vibrancy on macOS, acrylic on Windows. Where the system has no
//! blur (GNOME, for example) `active` is false and the window is drawn nearly solid,
//! so text stays readable.

use eframe::CreationContext;

pub struct Glass {
    pub active: bool,
    #[cfg(not(any(windows, target_os = "macos")))]
    x11: Option<X11Blur>,
}

#[cfg(any(windows, target_os = "macos"))]
impl Glass {
    pub fn new(cc: &CreationContext<'_>, wanted: bool, dark: bool, radius: Option<f32>) -> Glass {
        #[cfg(target_os = "macos")]
        let active = {
            let _ = dark;
            // The launcher floats, so it has round corners; the settings window is a normal one.
            let material = if radius.is_some() { NSVisualEffectMaterial::HudWindow } else { NSVisualEffectMaterial::Sidebar };
            use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial, NSVisualEffectState};
            wanted
                && apply_vibrancy(cc, material, Some(NSVisualEffectState::Active), radius.map(f64::from)).is_ok()
                && super::put_blur_behind()
        };
        #[cfg(windows)]
        let active = {
            let _ = radius;
            let tint = if dark { (22, 22, 24, 90) } else { (246, 246, 245, 90) };
            wanted && window_vibrancy::apply_acrylic(cc, Some(tint)).is_ok()
        };
        Glass { active }
    }

    /// The system keeps the blur in step with the window by itself.
    pub fn resize(&mut self, _w: u32, _h: u32, _radius: u32) {}
}

#[cfg(not(any(windows, target_os = "macos")))]
struct X11Blur {
    conn: x11rb::rust_connection::RustConnection,
    window: u32,
    atom: u32,
    last: Option<(u32, u32, u32)>,
}

#[cfg(not(any(windows, target_os = "macos")))]
impl Glass {
    pub fn new(cc: &CreationContext<'_>, wanted: bool, _dark: bool, _radius: Option<f32>) -> Glass {
        let x11 = if wanted { X11Blur::connect(cc) } else { None };
        Glass { active: x11.is_some(), x11 }
    }

    /// Blur exactly the rounded shape of the window (sizes in physical pixels).
    pub fn resize(&mut self, w: u32, h: u32, radius: u32) {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{AtomEnum, PropMode};
        use x11rb::wrapper::ConnectionExt;
        let Some(x) = &mut self.x11 else { return };
        if x.last == Some((w, h, radius)) {
            return;
        }
        x.last = Some((w, h, radius));
        let region = rounded_region(w, h, radius);
        let _ = x.conn.change_property32(PropMode::REPLACE, x.window, x.atom, AtomEnum::CARDINAL, &region);
        let _ = x.conn.flush();
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
impl X11Blur {
    fn connect(cc: &CreationContext<'_>) -> Option<X11Blur> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
        let window = match cc.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok()?,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return None,
        };
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = conn.intern_atom(false, b"_KDE_NET_WM_BLUR_BEHIND_REGION").ok()?.reply().ok()?.atom;
        // The compositor puts this property on the root window when it can blur.
        let announced = conn.get_property(false, root, atom, AtomEnum::ANY, 0, 0).ok()?.reply().ok()?;
        if announced.type_ == x11rb::NONE {
            return None;
        }
        Some(X11Blur { conn, window, atom, last: None })
    }
}

/// x, y, width, height rectangles covering a rounded rectangle.
#[cfg(not(any(windows, target_os = "macos")))]
fn rounded_region(w: u32, h: u32, radius: u32) -> Vec<u32> {
    let r = radius.min(w / 2).min(h / 2);
    let mut out = vec![0, r, w, h - 2 * r];
    for y in 0..r {
        let dy = r as f32 - (y as f32 + 0.5);
        let inset = (r as f32 - ((r * r) as f32 - dy * dy).max(0.0).sqrt()).ceil() as u32;
        out.extend([inset, y, w - 2 * inset, 1]);
        out.extend([inset, h - 1 - y, w - 2 * inset, 1]);
    }
    out
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use super::rounded_region;

    #[test]
    fn region_stays_inside_the_window() {
        for (w, h, r) in [(720, 480, 20), (720, 60, 200), (3, 3, 9), (10, 10, 0)] {
            for q in rounded_region(w, h, r).chunks(4) {
                assert!(q[0] + q[2] <= w && q[1] + q[3] <= h, "{q:?} in {w}x{h} r{r}");
            }
        }
    }
}
