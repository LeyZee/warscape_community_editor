//! A campaign map of a game the editor does not draw yet (Warhammer III), seen from above: its relief with the mountains
//! that are placed models, and its regions. Read only, from the mounted packs, on a worker.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use rayon::prelude::*;
use wce_editor::editor::Editor;
use wce_editor::gui::{self, col32, v2};
use wce_editor_core::command_registry::{CommandRegistry, CommandResult};
use wce_terrain_io::warhammer3::{self, Ground, Regions, Relief};
use wce_vfs::files::Files;

use crate::pan_zoom::PanZoom;

/// The widest side of the pictures (texels).
const SIDE: u32 = 4096;

/// The window the map is in: beside the Viewport, which draws nothing of such a game.
pub const WINDOW: &str = "Campaign map";

/// The key of the picture in `Editor::images`.
const PICTURE: &str = "terrain/overview";

/// A map read.
struct Map {
    name: String,
    relief: Relief,

    /// The relief with the placed models on it.
    raised: Relief,
    regions: Option<Regions>,

    /// What the regions cover, from the south-west corner (map units): the relief goes a little further north.
    grid: [f64; 2],

    /// The columns of hexes.
    columns: u32,

    /// A label for each region.
    labels: Vec<Label>,

    /// What could not be read, said above the map.
    notes: Vec<String>,
}

/// A region's name (or its key, or its colour), the middle of its pixels and how wide it is (map units, from the grid's north-west corner):
/// 0 when no pixel has its colour.
struct Label {
    name: String,
    middle: [f64; 2],
    width: f64,
}

/// Each colour's region name: the game's text for the key `map_data.esf` has at a point of that colour, or the key.
fn region_names(files: &dyn Files, map: &str, r: &Regions, grid: [f64; 2]) -> Result<HashMap<u16, String>, String> {
    let keys = warhammer3::region_keys(&files.read(&format!("campaign_maps/{map}/map_data.esf"))?)?;
    let texts = wce_vfs::db::loc_texts(files, &[ONSCREEN]).remove(ONSCREEN).unwrap_or_default();
    let name = |key: String| texts.get(&key).filter(|t| !t.is_empty()).cloned().unwrap_or(key);
    let cell = |at: [f32; 2]| r.cells[r.pixel(grid, [f64::from(at[0]), grid[1] - f64::from(at[1])])];
    Ok(keys.into_iter().map(|(key, at)| (cell(at), name(key))).collect())
}

/// The prefix of the regions' names in the game's texts.
const ONSCREEN: &str = "regions_onscreen_";

/// A label for each region.
fn labels(r: &Regions, grid: [f64; 2], names: &HashMap<u16, String>) -> Vec<Label> {
    // The sums of x and y, the count, the least and the largest x.
    let mut sums = vec![(0u64, 0u64, 0u64, u32::MAX, 0u32); r.colours.len()];
    for (y, row) in r.cells.chunks_exact(r.w as usize).enumerate() {
        for (x, &c) in row.iter().enumerate() {
            let s = &mut sums[usize::from(c)];
            *s = (s.0 + x as u64, s.1 + y as u64, s.2 + 1, s.3.min(x as u32), s.4.max(x as u32));
        }
    }

    let share = |sum: u64, n: u64, size: u32| (sum as f64 / n.max(1) as f64 + 0.5) / f64::from(size);
    sums.iter()
        .zip(&r.colours)
        .enumerate()
        .map(|(i, (s, c))| Label {
            name: names.get(&(i as u16)).cloned().unwrap_or_else(|| format!("{}, {}, {}", c[0], c[1], c[2])),
            middle: [share(s.0, s.2, r.w) * grid[0], share(s.1, s.2, r.h) * grid[1]],
            width: if s.2 == 0 { 0.0 } else { f64::from(s.4 - s.3 + 1) / f64::from(r.w) * grid[0] },
        })
        .collect()
}

/// A map being read, and the mounted packs it is read from.
struct Reading {
    name: String,
    mount: u64,
    rx: Receiver<Result<Map, String>>,
}

#[derive(Default)]
pub struct CampaignOverview {
    /// The mounted packs the list was made of, and the list.
    mount: Option<u64>,
    maps: Vec<String>,
    picked: i32,
    reading: Option<Reading>,
    shown: Option<Arc<Map>>,
    failed: Option<String>,
    models: bool,
    regions: bool,

    /// The picture is of another map or of other options than these.
    stale: bool,

    /// The picture being made, on a worker.
    drawing: Option<Receiver<Vec<u8>>>,
    pan_zoom: PanZoom,
}

/// The campaign maps with a height map in the packs.
fn maps(files: &dyn Files) -> Vec<String> {
    warhammer3::maps(&files.list(warhammer3::MAPS[0], warhammer3::MAPS[1]))
}

/// A map's regions: those of the campaign itself, the largest of its pictures (the others are of a part of the map, for a panel).
fn read_regions(files: &dyn Files, name: &str) -> Result<Regions, String> {
    const END: &str = "_lookup.tga";
    let mut largest: Option<Regions> = None;
    for path in files.list(&format!("campaign_maps/{name}/"), END) {
        let r = warhammer3::regions(&files.read(&path)?).map_err(|e| format!("{path}: {e}"))?;
        if largest.as_ref().is_none_or(|l| r.cells.len() > l.cells.len()) {
            largest = Some(r);
        }
    }

    largest.ok_or(format!("no *{END}"))
}

/// Reads a map's relief, its placed models and its regions. Without the last two, the relief alone, and why.
fn read(files: &dyn Files, name: &str) -> Result<Map, String> {
    let Ground { relief, raised, mut notes } = Ground::read(|p| files.read(p), name, SIDE)?;
    let (regions, grid, columns) = match read_regions(files, name) {
        Ok(r) => {
            let (grid, columns) = r.covers(relief.size);
            (Some(r), grid, columns)
        }
        Err(e) => {
            notes.push(format!("Without the regions ({e})."));
            (None, [0.0; 2], 0)
        }
    };
    let labels = regions.as_ref().map_or_else(Vec::new, |r| {
        let names = region_names(files, name, r, grid).unwrap_or_else(|e| {
            notes.push(format!("The regions are shown without their names (map_data.esf: {e})."));
            HashMap::new()
        });
        labels(r, grid, &names)
    });
    Ok(Map { name: name.to_owned(), relief, raised, regions, grid, columns, labels, notes })
}

impl Map {
    /// The picture for the options: the relief, the regions' colours over it and their borders.
    fn picture(&self, models: bool, regions: bool) -> Vec<u8> {
        let relief = if models { &self.raised } else { &self.relief };
        let mut px = relief.picture();
        if let Some(r) = self.regions.as_ref().filter(|_| regions) {
            let (w, h) = (relief.w as usize, relief.h as usize);
            let step = [f64::from(relief.size[0]) / w as f64, f64::from(relief.size[1]) / h as f64];
            let cell = |x: usize, y: usize| r.cells[self.cell(r, [(x as f64 + 0.5) * step[0], (y as f64 + 0.5) * step[1]])];
            px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
                for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let c = cell(x, y);
                    let border = (x + 1 < w && cell(x + 1, y) != c) || (y + 1 < h && cell(x, y + 1) != c);
                    let colour = r.colours[usize::from(c)];
                    for k in 0..3 {
                        p[k] = if border { 24 } else { ((u32::from(p[k]) * 3 + u32::from(colour[k])) / 4) as u8 };
                    }
                }
            });
        }

        px
    }
}

/// What a worker sent, once: `stopped` when it ended without sending anything.
fn received<T>(rx: &Receiver<T>, stopped: &str) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(v) => Some(Ok(v)),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(stopped.to_owned())),
    }
}

impl CampaignOverview {
    pub fn new() -> Self {
        Self { models: true, regions: true, ..Default::default() }
    }

    /// The maps of the mounted packs.
    fn refresh(&mut self, e: &Editor) {
        let Some(files) = e.files() else { return };
        if self.mount != Some(files.mount_id()) {
            self.mount = Some(files.mount_id());
            self.maps = maps(&*files);
            self.picked = self.picked.clamp(0, self.maps.len().saturating_sub(1) as i32);
        }
    }

    /// What was the old game's goes.
    pub fn clear(&mut self, e: &mut Editor) {
        e.images.forget(PICTURE);
        *self = Self::new();
    }

    /// Starts reading a map.
    ///
    /// # Errors
    ///
    /// No such map, or one is being read.
    pub fn open(&mut self, e: &Editor, name: &str) -> Result<(), String> {
        self.refresh(e);
        let files: Arc<dyn Files> = e.files().ok_or("the game packs are not mounted")?;
        if !self.maps.iter().any(|m| m == name) {
            return Err(format!("no campaign map '{name}': {}", self.maps.join(", ")));
        }

        if self.reading.is_some() {
            return Err("a map is being read".to_owned());
        }

        let (tx, rx) = std::sync::mpsc::channel();
        (self.reading, self.failed) = (Some(Reading { name: name.to_owned(), mount: files.mount_id(), rx }), None);
        let name = name.to_owned();
        std::thread::spawn(move || {
            let _ = tx.send(read(&*files, &name));
        });
        Ok(())
    }

    /// True while a map is being read or its picture made.
    pub fn busy(&self) -> bool {
        self.reading.is_some() || self.drawing.is_some() || self.stale
    }

    /// What the shown map holds, for scripts.
    pub fn summary(&self) -> Result<String, String> {
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }

        let m = self.shown.as_ref().ok_or("no map")?;
        let top = |r: &Relief| r.heights.iter().copied().fold(f32::MIN, f32::max);
        let regions = m.labels.iter().filter(|l| l.width > 0.0).count();
        Ok(format!(
            "{}: {} x {}, highest {:.1}, with the models {:.1}, {regions} regions{}",
            m.name,
            m.relief.w,
            m.relief.h,
            top(&m.relief),
            top(&m.raised),
            m.notes.iter().map(|n| format!("; {n}")).collect::<String>()
        ))
    }

    /// Takes the map a worker has read, then the picture another has made of it. Read again when the packs were mounted again meanwhile.
    pub fn update(&mut self, e: &mut Editor) {
        if let Some(r) = self.reading.as_ref().and_then(|r| received(&r.rx, "the map's read stopped"))
            && let Some(Reading { name, mount, .. }) = self.reading.take()
        {
            if e.files().is_some_and(|f| f.mount_id() != mount) {
                self.failed = self.open(e, &name).err();
            } else {
                match r.flatten() {
                    Ok(m) => {
                        if self.shown.as_ref().is_none_or(|old| old.name != m.name) {
                            e.images.forget(PICTURE);
                            self.pan_zoom.fit();
                        }

                        (self.shown, self.failed, self.stale) = (Some(Arc::new(m)), None, true);
                    }
                    Err(err) => self.failed = Some(err),
                }
            }
        }

        if let Some(r) = self.drawing.as_ref().and_then(|rx| received(rx, "the map's picture could not be made")) {
            self.drawing = None;
            match (r, &self.shown) {
                (Ok(px), Some(m)) if px.len() == m.relief.heights.len() * 4 => {
                    e.images.forget(PICTURE);
                    e.images.submit(PICTURE, m.relief.w, m.relief.h, px);
                }
                (Err(err), _) => self.failed = Some(err),
                _ => {}
            }
        } else if !self.busy() && self.failed.is_none() && !e.images.knows(PICTURE) {
            // The packs mounted again took the picture: the map may be another in them.
            if let Some(name) = self.shown.as_ref().map(|m| m.name.clone()) {
                self.failed = self.open(e, &name).err();
            }
        }

        if self.stale && self.drawing.is_none() {
            self.stale = false;
            if let Some(m) = self.shown.clone() {
                let (tx, rx) = std::sync::mpsc::channel();
                let (models, regions) = (self.models, self.regions);
                std::thread::spawn(move || {
                    let _ = tx.send(m.picture(models, regions));
                });
                self.drawing = Some(rx);
            }
        }
    }

    /// The options, as the panel's check boxes set them.
    pub fn show(&mut self, models: bool, regions: bool) {
        self.stale |= self.shown.is_some() && (models, regions) != (self.models, self.regions);
        (self.models, self.regions) = (models, regions);
    }

    /// Puts a point of the map (map units from its south-west corner) at the middle, `zoom` times closer than the whole map.
    ///
    /// # Errors
    ///
    /// No map is shown.
    pub fn look(&mut self, at: [f64; 2], zoom: f64) -> Result<(), String> {
        let m = self.shown.as_ref().ok_or("no map")?;
        self.pan_zoom.look([at[0], f64::from(m.relief.size[1]) - at[1]], zoom);
        Ok(())
    }

    /// The Terrain panel (the map list, what is shown) and the map's window.
    pub fn draw(&mut self, e: &mut Editor) {
        self.refresh(e);
        if gui::begin("Terrain", None, 0) {
            self.draw_controls(e);
        }

        gui::end();
        gui::set_next_window_size(v2(900.0, 600.0), gui::COND_FIRST_USE_EVER);
        if e.viewport.dock != 0 {
            gui::set_next_window_dock_id(e.viewport.dock, gui::COND_FIRST_USE_EVER);
        }

        let hovered = gui::begin(WINDOW, None, 0) && self.draw_map(e);
        gui::end();
        self.pan_zoom.own_wheel(hovered);
    }

    fn draw_controls(&mut self, e: &Editor) {
        let names: Vec<&str> = self.maps.iter().map(String::as_str).collect();
        gui::combo("map", &mut self.picked, &names);
        gui::begin_disabled(self.reading.is_some() || self.maps.is_empty());
        if gui::button("Open")
            && let Some(name) = self.maps.get(self.picked as usize).cloned()
            && let Err(err) = self.open(e, &name)
        {
            self.failed = Some(err);
        }

        gui::end_disabled();
        if self.reading.is_some() {
            gui::same_line();
            gui::text_disabled("reading the map...");
        }

        let (mut models, mut regions) = (self.models, self.regions);
        gui::checkbox("placed models (mountains)", &mut models);
        gui::checkbox("regions", &mut regions);
        self.show(models, regions);
        gui::push_text_wrap_pos(0.0);
        gui::text_disabled(&format!("Campaign maps of {} are shown from above, not edited yet.", e.game().display_name));
        if let Some(err) = &self.failed {
            gui::text_colored(wce_editor::theme::error(), err);
        }

        gui::pop_text_wrap_pos();
    }

    /// True when the cursor is over the map.
    fn draw_map(&mut self, e: &Editor) -> bool {
        let Some(m) = &self.shown else {
            gui::text_disabled("Open a map in the Terrain panel.");
            return false;
        };

        // What is missing is said where it is missing.
        gui::push_text_wrap_pos(0.0);
        for n in &m.notes {
            gui::text_colored(wce_editor::theme::warning(), n);
        }

        gui::pop_text_wrap_pos();
        let avail = gui::content_region_avail();
        let line = gui::text_line_height_with_spacing();
        if avail.x < 32.0 || avail.y < 32.0 + line {
            return false;
        }

        let lo = gui::cursor_screen_pos();
        let hi = v2(lo.x + avail.x, lo.y + avail.y - line);
        gui::invisible_button("##campaign map", v2(hi.x - lo.x, hi.y - lo.y), gui::BUTTON_LEFT | gui::BUTTON_MIDDLE);
        let (hovered, active) = (gui::is_item_hovered(), gui::is_item_active());
        let size = m.relief.size.map(f64::from);
        let at = self.pan_zoom.follow(lo, hi, size, hovered, active);
        let dl = gui::window_draw_list();
        dl.push_clip_rect(lo, hi);
        dl.rect_filled(lo, hi, col32(24, 25, 28, 255), 0.0);
        if let Some(img) = e.images.get(PICTURE) {
            dl.image(img.id, at.screen(0.0, 0.0), at.screen(size[0], size[1]), v2(0.0, 0.0), v2(1.0, 1.0), col32(255, 255, 255, 255));
        }

        if self.regions {
            // A name where its region is wide enough for it, and no other name is there.
            let north = size[1] - m.grid[1];
            let mut taken: Vec<[f32; 4]> = vec![];
            for l in m.labels.iter().filter(|l| l.width > 0.0) {
                let text = gui::calc_text_size(&l.name);
                let p = at.screen(l.middle[0], north + l.middle[1]);
                let p = v2((p.x - text.x * 0.5).round(), (p.y - text.y * 0.5).round());
                let free = taken.iter().all(|t| p.x > t[2] || p.x + text.x < t[0] || p.y > t[3] || p.y + text.y < t[1]);
                if free && l.width * at.scale > f64::from(text.x) {
                    taken.push([p.x - 4.0, p.y - 2.0, p.x + text.x + 4.0, p.y + text.y + 2.0]);
                    dl.text(v2(p.x + 1.0, p.y + 1.0), col32(0, 0, 0, 200), &l.name);
                    dl.text(p, col32(255, 255, 255, 255), &l.name);
                }
            }
        }

        dl.pop_clip_rect();
        let p = at.map(gui::mouse_pos());
        if hovered && p[0] >= 0.0 && p[1] >= 0.0 && p[0] < size[0] && p[1] < size[1] {
            gui::text_disabled(&m.at(p));
        } else {
            gui::text_disabled("wheel: zoom, middle button: pan");
        }

        hovered
    }
}

impl Map {
    /// The regions' pixel at a point of the map (map units from its north-west corner), the nearest one past their edge.
    fn cell(&self, r: &Regions, p: [f64; 2]) -> usize {
        let y = p[1] - (f64::from(self.relief.size[1]) - self.grid[1]);
        r.pixel(self.grid, [p[0], y])
    }

    /// What is at a point of the map (map units from its north-west corner).
    fn at(&self, p: [f64; 2]) -> String {
        let size = self.relief.size;
        let (w, h) = (self.relief.w, self.relief.h);
        let i = (p[1] / f64::from(size[1]) * f64::from(h)) as usize * w as usize + (p[0] / f64::from(size[0]) * f64::from(w)) as usize;
        let (ground, top) = (self.relief.heights[i], self.raised.heights[i]);
        let mut s = format!("ground {ground:.2}");
        if top > ground {
            s += &format!(", top {top:.2}");
        }

        if let Some(r) = &self.regions {
            let hex = warhammer3::hex_at([p[0], f64::from(size[1]) - p[1]], self.grid[0], self.columns);
            s = format!("hex {}, {}  {s}  region: {}", hex[0], hex[1], self.labels[usize::from(r.cells[self.cell(r, p)])].name);
        }

        s
    }
}

pub fn register(c: &mut CommandRegistry<Editor>) {
    c.add(
        "terrain_overview",
        "terrain_overview <map>",
        "the Terrain tool: read a campaign map of a game the editor does not draw; `terrain_overview_wait` for it",
        |e, a| {
            let Some(name) = a.first().cloned() else { return CommandResult::fail("usage: terrain_overview <map>") };
            crate::tool::with_terrain(e, |t, e| match t.overview.open(e, &name) {
                Ok(()) => CommandResult::success(""),
                Err(err) => CommandResult::fail(err),
            })
        },
    );

    c.add("terrain_overview_wait", "terrain_overview_wait", "waits for `terrain_overview`'s map and says what it holds", |e, _| {
        crate::tool::with_terrain(e, |t, e| {
            // Another tool may be the active one, which alone is updated.
            t.overview.update(e);
            if t.overview.busy() {
                return CommandResult { repeat: true, ..CommandResult::success("") };
            }

            t.overview.summary().map_or_else(CommandResult::fail, CommandResult::success)
        })
    });

    c.add(
        "terrain_overview_show",
        "terrain_overview_show <models 0|1> <regions 0|1>",
        "what the campaign map from above shows: the placed models, the regions",
        |e, a| {
            let [models, regions] = a else { return CommandResult::fail("usage: terrain_overview_show <models 0|1> <regions 0|1>") };
            let (models, regions) = (models == "1", regions == "1");
            crate::tool::with_terrain(e, |t, _| {
                t.overview.show(models, regions);
                CommandResult::success("")
            })
        },
    );

    c.add(
        "terrain_overview_look",
        "terrain_overview_look <x> <z> <zoom>",
        "the campaign map from above: a point (map units from the south-west corner) at the middle, closer than the whole map by <zoom>",
        |e, a| {
            let numbers: Vec<f64> = a.iter().filter_map(|v| v.parse().ok()).collect();
            let [x, z, zoom] = numbers[..] else { return CommandResult::fail("usage: terrain_overview_look <x> <z> <zoom>") };
            crate::tool::with_terrain(e, |t, _| {
                t.overview.look([x, z], zoom).map_or_else(CommandResult::fail, |()| CommandResult::success(""))
            })
        },
    );
}
