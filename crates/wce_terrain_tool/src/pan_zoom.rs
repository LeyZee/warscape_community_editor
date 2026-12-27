//! A map seen from above in a panel: the wheel zooms around the cursor, the middle button pans.

use wce_editor::gui::{self, Vec2, v2};

/// How much closer than the whole map the wheel goes.
const MAX_ZOOM: f64 = 256.0;

/// The view's state, kept between frames.
#[derive(Default)]
pub struct PanZoom {
    /// The map point at the middle (none: the whole map).
    centre: Option<[f64; 2]>,

    /// 1: the map fits.
    zoom: f64,
    pan_from: Option<Vec2>,
    wheel_owned: bool,
}

/// The view of one frame: where the map's points are on the screen.
#[derive(Clone, Copy)]
pub struct MapOnScreen {
    mid: Vec2,
    centre: [f64; 2],

    /// Pixels a map unit.
    pub scale: f64,
}

impl MapOnScreen {
    pub fn screen(&self, x: f64, y: f64) -> Vec2 {
        v2(self.mid.x + ((x - self.centre[0]) * self.scale) as f32, self.mid.y + ((y - self.centre[1]) * self.scale) as f32)
    }

    pub fn map(&self, p: Vec2) -> [f64; 2] {
        [self.centre[0] + f64::from(p.x - self.mid.x) / self.scale, self.centre[1] + f64::from(p.y - self.mid.y) / self.scale]
    }
}

impl PanZoom {
    /// The whole map again.
    pub fn fit(&mut self) {
        (self.centre, self.zoom) = (None, 1.0);
    }

    /// A map point at the middle, `zoom` times closer than the whole map.
    pub fn look(&mut self, centre: [f64; 2], zoom: f64) {
        (self.centre, self.zoom) = (Some(centre), zoom.clamp(1.0, MAX_ZOOM));
    }

    /// This frame's view of a map `size` large in the rectangle `lo` to `hi`, after the wheel and the middle button on its item.
    pub fn follow(&mut self, lo: Vec2, hi: Vec2, size: [f64; 2], hovered: bool, active: bool) -> MapOnScreen {
        self.zoom = self.zoom.max(1.0);
        let fit = (f64::from(hi.x - lo.x) / size[0]).min(f64::from(hi.y - lo.y) / size[1]);
        let mut at = MapOnScreen {
            mid: v2((lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5),
            centre: self.centre.unwrap_or([size[0] * 0.5, size[1] * 0.5]),
            scale: fit * self.zoom,
        };
        let mouse = gui::mouse_pos();
        let wheel = if hovered { f64::from(gui::io().MouseWheel) } else { 0.0 };
        if wheel != 0.0 {
            let under = at.map(mouse);
            self.zoom = (self.zoom * 1.25f64.powf(wheel)).clamp(1.0, MAX_ZOOM);
            at.scale = fit * self.zoom;
            let moved = at.map(mouse);
            at.centre = [at.centre[0] + under[0] - moved[0], at.centre[1] + under[1] - moved[1]];
            self.centre = Some(at.centre);
        }

        if active && gui::is_mouse_down(2) {
            if let Some(from) = self.pan_from {
                at.centre[0] -= f64::from(mouse.x - from.x) / at.scale;
                at.centre[1] -= f64::from(mouse.y - from.y) / at.scale;
                self.centre = Some(at.centre);
            }

            self.pan_from = Some(mouse);
        } else {
            self.pan_from = None;
        }

        at
    }

    /// The wheel over the map is the zoom's; given back when the cursor leaves it. After the panel's window ends.
    pub fn own_wheel(&mut self, hovered: bool) {
        if hovered {
            gui::own_mouse_wheel(Some(gui::get_id("terrain map wheel")));
            self.wheel_owned = true;
        } else if self.wheel_owned {
            gui::own_mouse_wheel(None);
            self.wheel_owned = false;
        }
    }
}
