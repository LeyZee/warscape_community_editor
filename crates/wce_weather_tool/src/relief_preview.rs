//! The Light preview: a campaign map's relief under the open Warhammer III file (`relief_light`), as the renderer does not draw that game.
//! Made on a worker, on the CPU: the points the camera sees are kept while only the light changes.

use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use rayon::prelude::*;
use wce_editor::editor::Editor;
use wce_editor::gui::{self, col32, v2};
use wce_editor::theme;
use wce_terrain_io::relief_view::{Camera, ReliefView, Seen};
use wce_terrain_io::warhammer3::{self, Ground};

use crate::relief_light::ReliefLight;

/// The window: beside the Viewport, which draws nothing of such a game.
pub(crate) const WINDOW: &str = "Light preview";

/// The keys of the picture in `Editor::images`: the one shown stays until the next one, under the other key, is on the GPU.
const PICTURES: [&str; 2] = ["weather/relief preview 0", "weather/relief preview 1"];

/// The widest side of the ground's samples, and the largest picture (pixels).
const SIDE: u32 = 4096;
const LARGEST: [u32; 2] = [1600, 1000];

/// A map read, and what it lacks.
struct Place {
    name: String,
    view: Arc<ReliefView>,
    notes: Vec<String>,
}

/// What a picture is made of.
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    camera: Camera,
    size: [u32; 2],
    light: ReliefLight,
}

/// A picture made, with what the next one can keep of it.
struct Made {
    of: Wanted,
    seen: Arc<Vec<Seen>>,
    lit: Arc<Vec<f32>>,
    pixels: Vec<u8>,
    ms: u128,
}

#[derive(Default)]
pub(crate) struct ReliefPreview {
    /// The mounted packs the list was made of, and the list.
    mount: Option<u64>,
    maps: Vec<String>,
    picked: i32,
    reading: Option<Receiver<Result<Place, String>>>,
    place: Option<Place>,
    failed: Option<String>,
    camera: Option<Camera>,

    /// Where to look at the map being read from (none: [`first_view`]).
    next_camera: Option<Camera>,
    making: Option<Receiver<Made>>,
    made: Option<Made>,

    /// Which of [`PICTURES`] is shown.
    shown: usize,
    size: [u32; 2],
    drag_from: Option<gui::Vec2>,
    wheel_owned: bool,
}

/// The map whose name has the folder of a lighting (`weather/campaign/<folder>/...`), or the first.
fn map_for(maps: &[String], path: &str) -> usize {
    let folder = path.split('/').rev().nth(1).unwrap_or_default();
    maps.iter().position(|m| !folder.is_empty() && m.contains(folder)).unwrap_or(0)
}

/// The picture of `wanted`, with what `kept` has of the same view.
fn make(view: &ReliefView, wanted: Wanted, kept: Option<(Wanted, Arc<Vec<Seen>>, Arc<Vec<f32>>)>) -> Made {
    let start = Instant::now();
    let [w, h] = wanted.size;
    let kept = kept.filter(|(of, ..)| of.camera == wanted.camera && of.size == wanted.size);
    let same_sun = kept.as_ref().is_some_and(|(of, ..)| of.light.sun_direction == wanted.light.sun_direction);
    let (seen, lit) = match kept {
        Some((_, seen, lit)) => (seen, same_sun.then_some(lit)),
        None => (Arc::new(view.shoot(&wanted.camera, w, h)), None),
    };
    let lit = lit.unwrap_or_else(|| Arc::new(view.sunlit(&seen, wanted.light.sun_direction)));
    let mut pixels = vec![255u8; seen.len() * 4];
    pixels.par_chunks_mut(4).zip(seen.par_iter().zip(&*lit)).for_each(|(px, (s, l))| {
        px[..3].copy_from_slice(&wanted.light.pixel(s, *l));
    });
    Made { of: wanted, seen, lit, pixels, ms: start.elapsed().as_millis() }
}

impl ReliefPreview {
    /// The old game's map goes.
    pub(crate) fn clear(&mut self, e: &mut Editor) {
        PICTURES.iter().for_each(|p| e.images.forget(p));
        *self = Self::default();
    }

    /// Reads a map (none named: the one of the lighting at `path`).
    pub(crate) fn open(&mut self, e: &Editor, name: Option<&str>, path: &str) -> Result<(), String> {
        let files = e.files().ok_or("the game packs are not mounted")?;
        if self.mount != Some(files.mount_id()) {
            self.mount = Some(files.mount_id());
            self.maps = warhammer3::maps(&files.list(warhammer3::MAPS[0], warhammer3::MAPS[1]));
        }

        let index = match name {
            Some(n) => self.maps.iter().position(|m| m == n).ok_or(format!("no campaign map '{n}': {}", self.maps.join(", ")))?,
            None => map_for(&self.maps, path),
        };
        let name = self.maps.get(index).ok_or("no campaign map in the packs")?.clone();
        self.picked = index as i32;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let place = Ground::read(|p| files.read(p), &name, SIDE);
            let _ = tx.send(place.map(|g| Place { name, view: Arc::new(ReliefView::new(g.raised)), notes: g.notes }));
        });
        (self.reading, self.failed, self.next_camera) = (Some(rx), None, None);
        Ok(())
    }

    /// Looks at a point of a map, which is read first when it is not the one shown.
    pub(crate) fn look(&mut self, e: &Editor, name: &str, camera: Camera) -> Result<(), String> {
        if self.reading.is_none() && self.place.as_ref().is_some_and(|p| p.name == name) {
            self.camera = Some(camera);
            return Ok(());
        }

        self.open(e, Some(name), "")?;
        self.next_camera = Some(camera);
        Ok(())
    }

    /// True while a map is being read or the picture is not the one of the settings.
    pub(crate) fn busy(&self, light: Option<&ReliefLight>) -> bool {
        let current = |m: &Made| Some(m.of.camera) == self.camera && Some(&m.of.light) == light;
        self.reading.is_some()
            || self.making.is_some()
            || (self.place.is_some() && light.is_some() && !self.made.as_ref().is_some_and(current))
    }

    /// What is shown, for scripts.
    pub(crate) fn summary(&self) -> Result<String, String> {
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }

        let (place, made) = self.place.as_ref().zip(self.made.as_ref()).ok_or("no picture")?;
        let [w, h] = made.of.size;
        let notes: String = place.notes.iter().map(|n| format!(" {n}")).collect();
        Ok(format!("{}: {w} x {h} in {} ms, {:?}.{notes}", place.name, made.ms, made.of.camera))
    }

    /// Takes what the workers made, and has the next picture made when the view or the light is another. `light`: the open file's.
    pub(crate) fn update(&mut self, e: &mut Editor, light: Option<&ReliefLight>) {
        match self.reading.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(Ok(place))) => {
                let camera = self.next_camera.take().unwrap_or_else(|| first_view(&place.view));
                (self.reading, self.place, self.made) = (None, Some(place), None);
                self.camera = Some(camera);
            }
            Some(Ok(Err(err))) => (self.reading, self.failed) = (None, Some(err)),
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                (self.reading, self.failed) = (None, Some("the map's read stopped".to_owned()));
            }
            _ => {}
        }

        match self.making.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(mut made)) => {
                self.making = None;
                let [w, h] = made.of.size;
                let next = PICTURES[1 - self.shown];
                e.images.forget(next);
                e.images.submit(next, w, h, std::mem::take(&mut made.pixels));
                self.made = Some(made);
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                (self.making, self.failed) = (None, Some("the picture could not be made".to_owned()));
            }
            _ => {}
        }

        let (Some(place), Some(camera), Some(light)) = (&self.place, self.camera, light) else { return };
        if self.making.is_some() || self.failed.is_some() || self.size[0] == 0 || self.size[1] == 0 {
            return;
        }

        // Half as fine while the view is dragged.
        let size = if self.drag_from.is_some() { self.size.map(|n| n.div_ceil(2)) } else { self.size };
        let wanted = Wanted { camera, size, light: light.clone() };
        if self.made.as_ref().is_some_and(|m| m.of == wanted) && PICTURES.iter().any(|p| e.images.knows(p)) {
            return;
        }

        let kept = self.made.as_ref().map(|m| (m.of.clone(), m.seen.clone(), m.lit.clone()));
        let (view, (tx, rx)) = (place.view.clone(), std::sync::mpsc::channel());
        std::thread::spawn(move || {
            let _ = tx.send(make(&view, wanted, kept));
        });
        self.making = Some(rx);
    }

    /// The window. `path`: the open file's.
    pub(crate) fn draw(&mut self, e: &mut Editor, light: Option<&ReliefLight>, path: &str) {
        gui::set_next_window_size(v2(900.0, 600.0), gui::COND_FIRST_USE_EVER);
        if e.viewport.dock != 0 {
            gui::set_next_window_dock_id(e.viewport.dock, gui::COND_FIRST_USE_EVER);
        }

        let hovered =
            gui::begin(WINDOW, None, gui::WINDOW_NO_SCROLLBAR | gui::WINDOW_NO_SCROLL_WITH_MOUSE) && self.draw_inside(e, light, path);
        gui::end();
        if hovered {
            gui::own_mouse_wheel(Some(gui::get_id("light preview wheel")));
            self.wheel_owned = true;
        } else if self.wheel_owned {
            gui::own_mouse_wheel(None);
            self.wheel_owned = false;
        }
    }

    /// True when the cursor is over the picture.
    fn draw_inside(&mut self, e: &mut Editor, light: Option<&ReliefLight>, path: &str) -> bool {
        if light.is_none() {
            gui::text_disabled("Open an .environment or a .lighting file to see its light.");
            return false;
        }

        if self.place.is_none() && self.reading.is_none() && self.failed.is_none() {
            self.failed = self.open(e, None, path).err();
        }

        let names: Vec<&str> = self.maps.iter().map(String::as_str).collect();
        gui::set_next_item_width(260.0);
        gui::begin_disabled(self.reading.is_some());
        let picked = gui::combo("map", &mut self.picked, &names);
        gui::end_disabled();
        if picked && let Some(name) = self.maps.get(self.picked as usize).cloned() {
            self.failed = self.open(e, Some(&name), path).err();
        }

        gui::same_line();
        gui::text_disabled(if self.reading.is_some() { "reading the map..." } else { "right button: turn, middle: move, wheel: closer" });
        gui::push_text_wrap_pos(0.0);
        gui::text_colored(
            theme::warning(),
            "Approximate: the sun, its shadows, the ambient light, the fog and the exposure on the bare relief. Not shown: the ground's \
             textures, the plants, the sky, the clouds, the water's surface, the colour tables (lut_texture_file) and the glow.",
        );
        for n in self.place.iter().flat_map(|p| &p.notes) {
            gui::text_colored(theme::warning(), n);
        }

        if let Some(err) = &self.failed {
            gui::text_colored(theme::error(), err);
        }

        gui::pop_text_wrap_pos();
        let avail = gui::content_region_avail();
        if avail.x < 32.0 || avail.y < 32.0 {
            self.size = [0; 2];
            return false;
        }

        let shrink = (LARGEST[0] as f32 / avail.x).min(LARGEST[1] as f32 / avail.y).min(1.0);
        self.size = [avail.x, avail.y].map(|n| (n * shrink) as u32);
        let lo = gui::cursor_screen_pos();
        let hi = v2(lo.x + avail.x, lo.y + avail.y);
        gui::invisible_button("##light preview", avail, gui::BUTTON_LEFT | gui::BUTTON_MIDDLE | gui::BUTTON_RIGHT);
        let (hovered, active) = (gui::is_item_hovered(), gui::is_item_active());
        self.move_camera(avail.y, hovered, active);
        let dl = gui::window_draw_list();
        dl.rect_filled(lo, hi, col32(24, 25, 28, 255), 0.0);
        if e.images.get(PICTURES[1 - self.shown]).is_some() {
            e.images.forget(PICTURES[self.shown]);
            self.shown = 1 - self.shown;
        }

        if let Some(img) = e.images.get(PICTURES[self.shown]) {
            dl.image(img.id, lo, hi, v2(0.0, 0.0), v2(1.0, 1.0), col32(255, 255, 255, 255));
        }

        hovered
    }

    fn move_camera(&mut self, height: f32, hovered: bool, active: bool) {
        let (Some(c), Some(place)) = (&mut self.camera, &self.place) else { return };
        let wheel = if hovered { gui::io().MouseWheel } else { 0.0 };
        if wheel != 0.0 {
            c.distance = (c.distance * 0.85f32.powf(wheel)).clamp(3.0, 400.0);
        }

        let (turning, moving) = (gui::is_mouse_down(1), gui::is_mouse_down(2));
        if !active || !(turning || moving) {
            self.drag_from = None;
            return;
        }

        let mouse = gui::mouse_pos();
        if let Some(from) = self.drag_from {
            let (dx, dy) = (mouse.x - from.x, mouse.y - from.y);
            if turning {
                c.heading = (c.heading + dx * 0.3).rem_euclid(360.0);
                c.pitch = (c.pitch + dy * 0.3).clamp(5.0, 89.0);
            } else {
                // The point under the cursor follows it.
                let unit = c.distance * (c.fov.to_radians() * 0.5).tan() * 2.0 / height;
                let ((sin, cos), size) = (c.heading.to_radians().sin_cos(), place.view.size());
                let (right, up) = (-dx * unit, dy * unit / c.pitch.to_radians().sin().max(0.2));
                c.target[0] = (c.target[0] + right * cos + up * sin).clamp(0.0, size[0]);
                c.target[1] = (c.target[1] - right * sin + up * cos).clamp(0.0, size[1]);
            }
        }

        self.drag_from = Some(mouse);
    }
}

/// The campaign camera, on the highest place of the middle of the map.
fn first_view(view: &ReliefView) -> Camera {
    let [w, h] = view.size();
    let places = (0..64 * 64).map(|i| [w * (0.25 + (i % 64) as f32 / 128.0), h * (0.25 + (i / 64) as f32 / 128.0)]);
    let target = places.max_by(|a, b| view.height(a[0], a[1]).total_cmp(&view.height(b[0], b[1]))).unwrap_or([w * 0.5, h * 0.5]);
    Camera { target, distance: 40.0, heading: 0.0, pitch: 38.0, fov: 40.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lighting_has_the_map_of_its_folder() {
        let maps = ["wh3_main_chaos_map_1", "wh3_main_combi_map_1"].map(str::to_owned);
        assert_eq!(map_for(&maps, "weather/campaign/combi/bretonnia.environment"), 1);
        assert_eq!(map_for(&maps, "weather/campaign/chaos/chaos.environment"), 0);
        assert_eq!(map_for(&maps, "a.environment"), 0);
        assert_eq!(map_for(&[], ""), 0);
    }
}
