//! A campaign map of Warhammer III as the game's packs hold it, read to be seen from above: there is no kit form of these maps, and the
//! editor does not write them.
//!
//! - `terrain/campaigns/<map>/full_height_map.dds`: the ground's heights in map units (BC6H, rows from the south, the sea at 0);
//! - `terrain/campaigns/<map>/global_props.bin`: the placed models, as thousands of small BMD files one after the other, some a region. The
//!   high mountains are among them, on a ground that alone is low hills: [`Relief::raise`] puts a model's top on the ground;
//! - `campaign_maps/<map>/<campaign>_lookup.tga`: the regions, a colour each, and `<campaign>_lookup_minimap.tga`: the same with a pixel a
//!   column of hexes, so the map's size;
//! - `campaign_maps/<map>/map_data.esf`: the regions' keys, each at a point of its own.

use std::collections::HashMap;

use rayon::prelude::*;
use rpfm_lib::files::bmd::Bmd;
use rpfm_lib::files::esf::{ESF, NodeType, RecordNode};
use rpfm_lib::files::rigidmodel::RigidModel;
use rpfm_lib::files::rigidmodel::vertices::VertexFormat;
use rpfm_lib::files::{Decodeable, Encodeable};
use wce_formats::bc6h::Bc6hDds;
use wce_formats::image_containers::TgaFile;

use crate::attila::cities::{as_record, child, str_of};

/// How large a hex is in the terrain: a column's width, and a hex's height (map units).
pub const HEX: [f32; 2] = [0.666_325, 0.769_406];

/// How far apart the height map's samples are: 8 a hex both ways, and 4 more rows for the columns half a hex further. Measured on a map
/// of known objects: with these, half of 5,400 objects are within 0.04 of the ground.
const SAMPLE: [f32; 2] = [HEX[0] / 8.0, HEX[1] / 8.0];

/// Where the campaign maps' files are, and the one each has.
pub const MAPS: [&str; 2] = ["terrain/campaigns/", "/full_height_map.dds"];

/// The names of the campaign maps, from the paths of their height maps ([`MAPS`]). A map's folder can have the ones of its `pieces`, parts of
/// it that an event of the campaign changes: they are not maps.
pub fn maps(paths: &[String]) -> Vec<String> {
    let name = |p: &String| p.strip_prefix(MAPS[0])?.strip_suffix(MAPS[1]).filter(|n| !n.contains('/')).map(str::to_owned);
    let mut out: Vec<String> = paths.iter().filter_map(name).collect();
    out.sort();
    out
}

/// The ground from above: a grid of heights (map units), rows from the north.
#[derive(Clone, Debug, PartialEq)]
pub struct Relief {
    pub w: u32,
    pub h: u32,

    /// The map's size in map units: x east, z north from the south-west corner.
    pub size: [f32; 2],
    pub heights: Vec<f32>,

    /// Where a river's surface was put on the ground.
    pub river: Vec<bool>,
}

/// A placed model.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    /// Its model (an index in [`Props::models`]).
    pub model: u32,

    /// The rows are the model's axes, then its position (map units, x east, y up, z north).
    pub transform: [[f32; 3]; 4],

    /// It lies on the ground like a sheet ("height patch", the mountains): each of its points is that much above the ground under it, not
    /// above the sea.
    pub on_ground: bool,

    /// The kinds of campaign it is in, a bit each: those its file is placed for.
    pub kinds: u64,
}

/// The placed models of a map, without its decals (they lie on the ground and have no height).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    /// The files that are not read, each its name and why: a mod's of another version, say.
    pub unread: Vec<String>,

    /// How many prefabs of the packs the files place besides: their own models are not among these.
    pub prefabs: usize,
    pub models: Vec<String>,
    pub props: Vec<Prop>,
}

impl Props {
    /// For each model, whether its facets are seen from above, so that it is read in detail: the mountains, which lie on the ground, are
    /// far larger than the others.
    pub fn detailed(&self) -> Vec<bool> {
        let mut out = vec![false; self.models.len()];
        self.props.iter().filter(|p| p.on_ground).for_each(|p| out[p.model as usize] = true);
        out
    }
}

/// A model's triangles, for its top.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub points: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,

    /// The surface of a river.
    pub river: bool,
}

impl Shape {
    /// The lowest and highest of its points, without those that are not numbers.
    fn bounds(&self) -> [[f32; 3]; 2] {
        let points = self.points.iter().filter(|p| p.iter().all(|v| v.is_finite()));
        points.fold([[f32::MAX; 3], [f32::MIN; 3]], |[lo, hi], p| {
            [std::array::from_fn(|c| lo[c].min(p[c])), std::array::from_fn(|c| hi[c].max(p[c]))]
        })
    }
}

/// A model and where it is.
#[derive(Clone, Copy, Debug)]
pub struct Placed<'a> {
    pub shape: &'a Shape,

    /// [`Prop::transform`].
    pub transform: &'a [[f32; 3]; 4],

    /// [`Prop::on_ground`].
    pub on_ground: bool,
}

impl Relief {
    /// The heights of `full_height_map.dds`, `side` samples at most a side (each the highest of those it stands for, so a ridge stays one).
    ///
    /// # Errors
    ///
    /// Not a BC6H DDS file, or cut short.
    pub fn read(dds: &[u8], side: u32) -> Result<Self, String> {
        let file = Bc6hDds::parse(dds)?;
        let k = file.width.max(file.height).div_ceil(side.max(1)).max(1);
        let (w, h) = (file.width.div_ceil(k), file.height.div_ceil(k));
        let size = [(w * k) as f32 * SAMPLE[0], (h * k) as f32 * SAMPLE[1]];
        let full = file.red();
        let (fw, k) = (file.width as usize, k as usize);
        let mut heights = vec![f32::MIN; w as usize * h as usize];
        // The file's first row is the south's.
        heights.par_chunks_mut(w as usize).rev().zip(full.par_chunks(fw * k)).for_each(|(row, rows)| {
            for (i, v) in rows.iter().enumerate() {
                let at = &mut row[i % fw / k];
                *at = at.max(*v);
            }
        });
        let river = vec![false; heights.len()];
        Ok(Self { w, h, size, heights, river })
    }

    /// Puts under the sea (at most at 0) what `tile_mask.dds` has as sea. The height map alone does not tell it: the ground hidden under the
    /// open sea can be higher than 0.
    ///
    /// # Errors
    ///
    /// Not a DDS file of a byte a pixel, or cut short.
    pub fn flood(&mut self, tile_mask: &[u8]) -> Result<(), String> {
        const SEA: u8 = 32;
        let (columns, rows, mask) = bytes_dds(tile_mask)?;
        let ([sx, sz], w, h) = (self.scale(), self.w as usize, self.h as usize);
        // Two pixels a hex both ways, rows from the south.
        let pixel = |i: usize, scale: f32, hex: f32, n: usize| (((i as f32 + 0.5) / scale / hex * 2.0) as usize).min(n - 1);
        self.heights.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let from = pixel(h - 1 - y, sz, HEX[1], rows) * columns;
            for (x, v) in row.iter_mut().enumerate() {
                if mask[from + pixel(x, sx, HEX[0], columns)] == SEA {
                    *v = v.min(0.0);
                }
            }
        });
        Ok(())
    }

    /// The samples a map unit takes, in x and z.
    fn scale(&self) -> [f32; 2] {
        [self.w as f32 / self.size[0], self.h as f32 / self.size[1]]
    }

    /// The height between the samples around a point (in samples), the edge's outside the map.
    fn between(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x.clamp(0.0, self.w as f32 - 1.0), y.clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w as usize - 1), (y0 + 1).min(self.h as usize - 1));
        let (u, v) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| self.heights[y * self.w as usize + x];
        (at(x0, y0) * (1.0 - u) + at(x1, y0) * u) * (1.0 - v) + (at(x0, y1) * (1.0 - u) + at(x1, y1) * u) * v
    }

    /// Puts the tops of placed models on the ground: where one of their triangles covers a sample and is higher, the sample is raised to it.
    /// The models that lie on the ground lie on what it was before.
    pub fn raise(&mut self, placed: &[Placed]) {
        /// The rows a thread takes at once.
        const ROWS: usize = 64;
        let ([sx, sz], depth, width) = (self.scale(), self.size[1], self.w as usize);
        let sample = |p: &[f32; 3], m: &[[f32; 3]; 4]| {
            let at = |c: usize| p[0] * m[0][c] + p[1] * m[1][c] + p[2] * m[2][c] + m[3][c];
            [at(0) * sx - 0.5, at(1), (depth - at(2)) * sz - 0.5]
        };

        // The rows each one covers: those of its box's corners.
        let rows: Vec<[f32; 2]> = placed
            .par_iter()
            .map(|p| {
                let [lo, hi] = p.shape.bounds();
                let corner = |i: usize| std::array::from_fn(|c| if i >> c & 1 == 0 { lo[c] } else { hi[c] });
                let z = (0..8).map(|i| sample(&corner(i), p.transform)[2]);
                z.fold([f32::MAX, f32::MIN], |s, z| [s[0].min(z), s[1].max(z)])
            })
            .collect();
        let ground = placed.iter().any(|p| p.on_ground).then(|| self.clone());
        let bands = self.heights.par_chunks_mut(width * ROWS).zip(self.river.par_chunks_mut(width * ROWS));
        bands.enumerate().for_each(|(i, (heights, river))| {
            let first = i * ROWS;
            let end = first + heights.len() / width;
            let mut points = vec![];
            for (Placed { shape, transform, on_ground }, _) in
                placed.iter().zip(&rows).filter(|(_, z)| z[1] >= first as f32 && z[0] < end as f32)
            {
                points.clear();
                points.extend(shape.points.iter().map(|p| sample(p, transform)));
                if let Some(ground) = ground.as_ref().filter(|_| *on_ground) {
                    points.iter_mut().for_each(|p| p[1] += ground.between(p[0], p[2]));
                }

                raise_rows(heights, river, width, [first, end], &points, shape);
            }
        });
    }

    /// The relief as a picture (RGBA, rows from the north): the sea blue by depth, the rivers too, the land from green through brown and
    /// grey to white by height, shaded by its slope with the light from the north-west.
    pub fn picture(&self) -> Vec<u8> {
        /// The heights (map units) the colours are at.
        const STOPS: [(f32, [f32; 3]); 5] = [
            (0.0, [104.0, 130.0, 80.0]),
            (2.0, [146.0, 144.0, 98.0]),
            (6.0, [140.0, 122.0, 98.0]),
            (14.0, [138.0, 134.0, 130.0]),
            (26.0, [244.0, 244.0, 246.0]),
        ];
        let (w, h) = (self.w as usize, self.h as usize);
        let [sx, sz] = self.scale();
        let at = |x: usize, y: usize| self.heights[y.min(h - 1) * w + x.min(w - 1)];
        let mut out = vec![0u8; w * h * 4];
        out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let v = at(x, y);
                let c = if v <= 0.0 || self.river[y * w + x] {
                    let t = (-v / 4.0).clamp(0.0, 1.0);
                    [70.0 - 36.0 * t, 118.0 - 52.0 * t, 160.0 - 52.0 * t]
                } else {
                    let i = STOPS.iter().rposition(|s| v >= s.0).unwrap_or(0).min(STOPS.len() - 2);
                    let t = ((v - STOPS[i].0) / (STOPS[i + 1].0 - STOPS[i].0)).clamp(0.0, 1.0);
                    let dx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * sx * 0.5;
                    let dz = (at(x, y + 1) - at(x, y.saturating_sub(1))) * sz * 0.5;
                    // The normal (-dx, 1, -dz) on a light from the north-west, 45 degrees up.
                    let light = (dx * 0.5 + 0.707 + dz * 0.5) / (dx * dx + dz * dz + 1.0).sqrt();
                    let shade = 0.25 + 1.06 * light.max(0.0);
                    std::array::from_fn(|k| (STOPS[i].1[k] * (1.0 - t) + STOPS[i + 1].1[k] * t) * shade)
                };
                *px = [c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, 255];
            }
        });
        out
    }
}

/// The columns, the rows and the pixels of a DDS file of a byte a pixel, not compressed.
fn bytes_dds(file: &[u8]) -> Result<(usize, usize, &[u8]), String> {
    let u = |at: usize| file.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    // DDPF_FOURCC says a compressed one; then the bits a pixel.
    if file.get(..4) != Some(b"DDS ") || u(80) & 4 != 0 || u(88) != 8 {
        return Err("not a DDS file of a byte a pixel".to_owned());
    }

    let (w, h) = (u(16) as usize, u(12) as usize);
    let pixels = w.checked_mul(h).filter(|&n| n > 0).and_then(|n| file.get(128..)?.get(..n));
    Ok((w, h, pixels.ok_or_else(|| format!("{w} x {h} pixels, empty or cut short"))?))
}

/// [`Relief::raise`] for the rows from `first` to `end`, by a model's points in samples.
fn raise_rows(heights: &mut [f32], river: &mut [bool], width: usize, [first, end]: [usize; 2], points: &[[f32; 3]], shape: &Shape) {
    let at = |i: u32| points.get(i as usize).copied().filter(|p| p.iter().all(|v| v.is_finite()));
    for t in &shape.triangles {
        let (Some(a), Some(b), Some(c)) = (at(t[0]), at(t[1]), at(t[2])) else { continue };
        let area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
        let span = |i: usize, from: usize, to: usize| {
            let (lo, hi) = (a[i].min(b[i]).min(c[i]), a[i].max(b[i]).max(c[i]));
            (lo.ceil().max(from as f32), hi.floor().min(to as f32 - 1.0))
        };
        let ((x0, x1), (y0, y1)) = (span(0, 0, width), span(2, first, end));
        if area == 0.0 || x1 < x0 || y1 < y0 {
            continue;
        }

        for y in y0 as usize..=y1 as usize {
            for x in x0 as usize..=x1 as usize {
                let (px, py) = (x as f32, y as f32);
                let u = ((b[0] - px) * (c[2] - py) - (c[0] - px) * (b[2] - py)) / area;
                let v = ((c[0] - px) * (a[2] - py) - (a[0] - px) * (c[2] - py)) / area;
                let t = 1.0 - u - v;
                if u >= 0.0 && v >= 0.0 && t >= 0.0 {
                    let (i, top) = ((y - first) * width + x, u * a[1] + v * b[1] + t * c[1]);
                    if top > heights[i] {
                        (heights[i], river[i]) = (top, shape.river);
                    }
                }
            }
        }
    }
}

/// A file of `global_props.bin`: its name, and its bytes.
type Part<'a> = (std::borrow::Cow<'a, str>, &'a [u8]);

/// A file of `global_props.bin` read: its name, itself, and what it places (the prefabs' names, and the kinds of campaign they are for).
type File = (String, Bmd, Vec<(String, u64)>);

/// The files of `global_props.bin`: a count, then each one's name (ended by a zero) and its start from the end of this list, then the
/// files.
fn parts(bytes: &[u8]) -> Result<Vec<Part<'_>>, String> {
    let mut starts = vec![];
    let (count, mut rest) = bytes.split_first_chunk::<4>().ok_or("cut short")?;
    for _ in 0..u32::from_le_bytes(*count) {
        let end = rest.iter().position(|&b| b == 0).ok_or("cut short")?;
        let (start, after) = rest[end + 1..].split_first_chunk::<4>().ok_or("cut short")?;
        starts.push((String::from_utf8_lossy(&rest[..end]), u32::from_le_bytes(*start) as usize));
        rest = after;
    }

    let ends: Vec<usize> = starts.iter().skip(1).map(|s| s.1).chain([rest.len()]).collect();
    let part = |((name, start), end)| Ok((name, rest.get(start..end).ok_or("cut short")?));
    starts.into_iter().zip(ends).map(part).collect()
}

fn decode((name, bytes): &Part) -> Result<Bmd, String> {
    Bmd::decode(&mut std::io::Cursor::new(bytes), &None).map_err(|e| format!("{name}: {e}"))
}

/// The bit of [`Prop::kinds`] every campaign has.
pub const USUAL: u64 = 1;

/// A mask of kinds of campaign: none set is all of them.
fn kinds(mask: u64) -> u64 {
    if mask == 0 { u64::MAX } else { mask }
}

/// The placed models of `global_props.bin`, without those of the files rpfm_lib does not read ([`Props::unread`]).
///
/// # Errors
///
/// Cut short.
pub fn props(bytes: &[u8]) -> Result<Props, String> {
    let files: Vec<Result<File, String>> = parts(bytes)?
        .par_iter()
        .map(|p| {
            let bmd = decode(p)?;
            let list = bmd.prop_list();
            if list.props().iter().any(|prop| *prop.key_index() as usize >= list.keys().len()) {
                return Err(format!("{}: a model that is not in its list", p.0));
            }

            let placed = bmd.prefab_instance_list().prefab_instances();
            let placed = placed.iter().map(|i| (i.key().to_lowercase(), *i.campaign_type_mask())).collect();
            Ok((p.0.to_lowercase(), bmd, placed))
        })
        .collect();

    // The files place each other, each for some kinds of campaign.
    let mut placed_for: HashMap<&str, u64> = files.iter().flatten().map(|f: &File| (f.0.as_str(), 0)).collect();
    let mut prefabs = 0;
    for (key, mask) in files.iter().flatten().flat_map(|f| &f.2) {
        match placed_for.get_mut(key.as_str()) {
            Some(all) => *all |= kinds(*mask),
            None => prefabs += 1,
        }
    }
    let mut out = Props { prefabs, ..Default::default() };
    let mut index = HashMap::new();
    for file in &files {
        let (name, bmd, _) = match file {
            Ok(f) => f,
            Err(e) => {
                out.unread.push(e.clone());
                continue;
            }
        };
        let (list, placed_for) = (bmd.prop_list(), kinds(placed_for[name.as_str()]));
        for p in list.props().iter().filter(|p| !*p.decal()) {
            let key = &list.keys()[*p.key_index() as usize];
            let model = *index.entry(key).or_insert_with(|| {
                out.models.push(key.clone());
                out.models.len() as u32 - 1
            });
            let mut t = p.transform().clone();
            let transform = [
                [*t.m00_mut(), *t.m01_mut(), *t.m02_mut()],
                [*t.m10_mut(), *t.m11_mut(), *t.m12_mut()],
                [*t.m20_mut(), *t.m21_mut(), *t.m22_mut()],
                [*t.m30_mut(), *t.m31_mut(), *t.m32_mut()],
            ];
            out.props.push(Prop { model, transform, on_ground: *p.apply_height_patch(), kinds: placed_for });
        }
    }

    Ok(out)
}

/// `global_props.bin` with each of its files read and written again: the same bytes, or something in them is not understood.
///
/// # Errors
///
/// Cut short, or a file of a version rpfm_lib does not read.
pub fn rewritten(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let parts = parts(bytes)?;
    let write = |p: &Part| {
        let mut out = vec![];
        decode(p)?.encode(&mut out, &None).map_err(|e| format!("{}: {e}", p.0))?;
        Ok(out)
    };
    let files = parts.par_iter().map(write).collect::<Result<Vec<Vec<u8>>, String>>()?;
    let mut out = (parts.len() as u32).to_le_bytes().to_vec();
    let mut start = 0u32;
    for ((name, _), file) in parts.iter().zip(&files) {
        out.extend([name.as_bytes(), &[0], &start.to_le_bytes()].concat());
        start += file.len() as u32;
    }

    out.extend(files.concat());
    Ok(out)
}

/// The rigid model a `.wsmodel` file (an XML: a geometry and its materials) dresses.
pub fn geometry(wsmodel: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(wsmodel);
    let (_, after) = text.split_once("<geometry>")?;
    Some(after.split_once("</geometry>")?.0.trim().to_owned())
}

/// A model's triangles (`rigid_model_v2`): of its lowest level of detail that has any, enough for a top seen from above, or of its highest
/// when it is `detailed`.
///
/// # Errors
///
/// Not a rigid model rpfm_lib reads.
pub fn shape(bytes: &[u8], detailed: bool) -> Result<Shape, String> {
    Ok(triangles(&wce_formats::rigid_model::decode(bytes)?, detailed))
}

/// [`shape`] of a model already read.
fn triangles(model: &RigidModel, detailed: bool) -> Shape {
    let mut out = Shape::default();
    let (n, lods) = (model.lods().len(), model.lods());
    for lod in (0..n).map(|i| &lods[if detailed { i } else { n - 1 - i }]) {
        // A block that is not drawn has triangles and no vertices.
        for block in lod.mesh_blocks().iter().filter(|b| !b.mesh().vertices().is_empty()) {
            out.river |= *block.material().vertex_format() == VertexFormat::River;
            let first = out.points.len() as u32;
            let (mesh, pivot) = (block.mesh(), block.material().v_pivot());
            // The vertices are stored around the block's pivot: a mountain's, half its height up.
            out.points.extend(mesh.vertices().iter().map(|v| {
                let p = v.position();
                [p.x + pivot.x, p.y + pivot.y, p.z + pivot.z]
            }));
            out.triangles.extend(mesh.indices().as_chunks::<3>().0.iter().map(|t| t.map(|i| first + u32::from(i))));
        }

        if !out.triangles.is_empty() {
            break;
        }

        out = Shape::default();
    }

    out
}

/// A placed model's triangles ([`shape`]), from its file or the one its `.wsmodel` names, by `read` (the bytes of a file of the packs).
///
/// # Errors
///
/// A file that is not read, or not a rigid model.
pub fn placed_shape(read: impl Fn(&str) -> Result<Vec<u8>, String>, model: &str, detailed: bool) -> Result<Shape, String> {
    let mut bytes = read(model)?;
    if model.ends_with(".wsmodel") {
        bytes = read(&geometry(&bytes).ok_or("no geometry")?)?;
    }

    shape(&bytes, detailed)
}

/// A map's ground, and the same with the placed models on it.
pub struct Ground {
    pub relief: Relief,
    pub raised: Relief,

    /// What could not be read of the placed models, for the user.
    pub notes: Vec<String>,
}

impl Ground {
    /// Reads a map by `read` (the bytes of a file of the packs), at most `side` samples wide. Without its placed models when they are
    /// not read: the notes say so.
    ///
    /// # Errors
    ///
    /// No height map, or not one [`Relief::read`] reads.
    pub fn read(read: impl Fn(&str) -> Result<Vec<u8>, String> + Sync, map: &str, side: u32) -> Result<Self, String> {
        let mut relief = Relief::read(&read(&format!("terrain/campaigns/{map}/full_height_map.dds"))?, side)?;
        let mut notes = vec![];
        if let Err(e) = read(&format!("terrain/campaigns/{map}/tile_mask.dds")).and_then(|b| relief.flood(&b)) {
            notes.push(format!("The sea is only shown where the ground is under it (tile_mask.dds: {e})."));
        }

        let mut raised = relief.clone();
        match read(&format!("terrain/campaigns/{map}/global_props.bin")).and_then(|b| props(&b)) {
            Err(e) => notes.push(format!("Without the placed models (global_props.bin: {e}).")),
            Ok(placed) => {
                if let Some(first) = placed.unread.first() {
                    notes.push(format!("Not shown: the models of {} files of global_props.bin (the first: {first}).", placed.unread.len()));
                }

                if placed.prefabs > 0 {
                    notes.push(format!("Not shown: {} prefabs.", placed.prefabs));
                }

                let models = placed.models.par_iter().zip(placed.detailed());
                let shapes: Vec<Option<Shape>> = models.map(|(m, d)| placed_shape(&read, m, d).ok()).collect();
                if let Some(first) = shapes.iter().position(Option::is_none) {
                    let unread = shapes.iter().filter(|s| s.is_none()).count();
                    let missing = placed.props.iter().filter(|p| shapes[p.model as usize].is_none()).count();
                    notes.push(format!(
                        "Not shown: {missing} of the {} placed models: {unread} model files could not be read (the first: {}).",
                        placed.props.len(),
                        placed.models[first]
                    ));
                }

                let usual = placed.props.iter().filter(|p| p.kinds & USUAL != 0);
                let on_map = usual.filter_map(|Prop { model, transform, on_ground, .. }| {
                    Some(Placed { shape: shapes[*model as usize].as_ref()?, transform, on_ground: *on_ground })
                });
                raised.raise(&on_map.collect::<Vec<_>>());
            }
        }

        Ok(Self { relief, raised, notes })
    }
}

/// The regions of a campaign, rows from the north.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regions {
    pub w: u32,
    pub h: u32,

    /// Each pixel's region (an index in `colours`).
    pub cells: Vec<u16>,
    pub colours: Vec<[u8; 3]>,
}

impl Regions {
    /// What the regions cover (map units) of a map of this size, and its columns of hexes. A column is 1, 2 or 4 pixels wide; a
    /// pixel is square or has the proportions of a hex, whichever comes nearest to the map's height. The height map can be a few columns
    /// wider than the regions.
    pub fn covers(&self, size: [f32; 2]) -> ([f64; 2], u32) {
        let size = size.map(f64::from);
        let hex = HEX.map(f64::from);
        let pixels = (f64::from(self.w) / (size[0] / hex[0])).round().max(1.0);
        let columns = (f64::from(self.w) / pixels).round();
        let [square, hexes] = hex.map(|side| f64::from(self.h) * side / pixels);
        let height = if (square - size[1]).abs() <= (hexes - size[1]).abs() { square } else { hexes };
        ([columns * hex[0], height], columns as u32)
    }

    /// The pixel at a point (map units from the north-west corner) when they cover `size`; the nearest one past the edge.
    pub fn pixel(&self, size: [f64; 2], p: [f64; 2]) -> usize {
        let at = |k: usize, n: u32| ((p[k] / size[k] * f64::from(n)).max(0.0) as usize).min(n as usize - 1);
        at(1, self.h) * self.w as usize + at(0, self.w)
    }
}

/// The regions of a `<campaign>_lookup.tga`: a colour map of them, then 16 bits a pixel.
///
/// # Errors
///
/// Another kind of picture, or cut short.
pub fn regions(tga: &[u8]) -> Result<Regions, String> {
    let file = TgaFile::parse(tga).map_err(|e| e.0)?;
    let (w, h, head) = (usize::from(file.width()), usize::from(file.height()), &file.header);
    let count = usize::from(u16::from_le_bytes([head[5], head[6]]));
    if (head[1], head[2], file.bits_per_pixel()) != (1, 1, 16) || !matches!(head[7], 24 | 32) || w == 0 || h == 0 {
        return Err(format!("a TGA of type {}, {} bits a pixel, not one of regions", head[2], file.bits_per_pixel()));
    }

    // Blue first; the fourth byte of a colour is not one.
    let step = usize::from(head[7] / 8);
    let map = file.rest.get(usize::from(head[0])..).ok_or("cut short")?;
    let (map, pixels) = map.split_at_checked(count * step).ok_or("cut short")?;
    let pixels = pixels.get(..w * h * 2).ok_or("cut short")?;
    let colours: Vec<[u8; 3]> = map.chunks_exact(step).map(|c| [c[2], c[1], c[0]]).collect();
    let cell = |b: &[u8]| Some(u16::from_le_bytes([b[0], b[1]])).filter(|&c| usize::from(c) < count);
    let mut cells = Vec::with_capacity(w * h);
    for y in 0..h {
        // Rows from the north, though the descriptor says from the south.
        for px in pixels[y * w * 2..][..w * 2].chunks_exact(2) {
            cells.push(cell(px).ok_or("a region that is not in the colour map")?);
        }
    }

    Ok(Regions { w: w as u32, h: h as u32, cells, colours })
}

/// The regions of `map_data.esf`: each one's key and a point in it (map units).
///
/// # Errors
///
/// Not an ESF rpfm_lib reads.
pub fn region_keys(map_data: &[u8]) -> Result<Vec<(String, [f32; 2])>, String> {
    let file = ESF::decode(&mut std::io::Cursor::new(map_data), &None).map_err(|e| e.to_string())?;
    let theatres = as_record(file.root_node()).and_then(|r| child(r, "THEATRES_AND_REGIONS_FOR_UI"));
    let theatres = theatres.ok_or("no THEATRES_AND_REGIONS_FOR_UI")?.children().iter().flatten().filter_map(as_record);
    let rows = theatres.filter_map(|t| child(t, "REGION_KEYS")).flat_map(RecordNode::children);
    Ok(rows
        .filter_map(|row| match &row[..] {
            [key, NodeType::Coord2d(at)] => Some((str_of(key)?.to_owned(), [*at.x(), *at.y()])),
            _ => None,
        })
        .collect())
}

/// The hex of the game's grid (column, row) nearest to a point, on a map this wide (map units) of this many columns: the first column's
/// hexes are on the west edge, the last one's on the east edge, and those of every odd column half a hex further north.
pub fn hex_at(at: [f64; 2], width: f64, columns: u32) -> [u32; 2] {
    let step = width / f64::from(columns.saturating_sub(1).max(1));
    let column = (at[0] / step).round().max(0.0) as u32;
    let row = at[1] / (step * 2.0 / 3f64.sqrt()) - f64::from(column % 2) * 0.5;
    [column, row.round().max(0.0) as u32]
}

#[cfg(test)]
mod tests {
    use rpfm_lib::files::rigidmodel::vertices::Vertex;
    use rpfm_lib::files::rigidmodel::{Lod, MeshBlock};

    use super::*;

    /// A model at its own height.
    fn on<'a>(shape: &'a Shape, transform: &'a [[f32; 3]; 4]) -> Placed<'a> {
        Placed { shape, transform, on_ground: false }
    }

    #[test]
    fn a_mountain_lies_on_the_ground() {
        // The ground rises by 1 a sample to the east; two flat sheets 0.5 high over all of it, the second lies on the first ground too.
        let heights = (0..64).map(|i| (i % 8) as f32).collect();
        let mut r = Relief { w: 8, h: 8, size: [8.0, 8.0], heights, river: vec![false; 64] };
        let points = (0..81).map(|i| [(i % 9) as f32, 0.5, (i / 9) as f32]).collect();
        let cells = (0..64).map(|i| i / 8 * 9 + i % 8);
        let shape = Shape { points, triangles: cells.flat_map(|i| [[i, i + 1, i + 10], [i, i + 10, i + 9]]).collect(), river: false };
        let at = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]];
        let sheet = Placed { on_ground: true, ..on(&shape, &at) };
        let before = r.clone();
        r.raise(&[on(&shape, &at)]);
        assert_eq!(
            r.heights.iter().zip(&before.heights).filter(|(a, b)| a > b).count(),
            8,
            "from the sea, only what is under 0.5 is raised"
        );
        r = before.clone();
        r.raise(&[sheet, sheet]);
        for (i, (a, b)) in r.heights.iter().zip(&before.heights).enumerate().filter(|(i, _)| (1..7).contains(&(i % 8))) {
            assert!((a - b - 0.5).abs() < 0.01, "sample {i}: {a} on {b}");
        }
    }

    #[test]
    fn a_model_raises_the_ground_it_covers() {
        let mut r = Relief { w: 8, h: 8, size: [8.0, 8.0], heights: vec![1.0; 64], river: vec![false; 64] };
        // A square 2 wide, flat at 3, its corner at x 1, z 5 (from the south): rows 1 and 2 from the north.
        let shape = Shape {
            points: vec![[0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]],
            triangles: vec![[0, 1, 2], [0, 2, 3], [0, 1, 99]],
            river: false,
        };
        let at = [[2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 2.0], [1.0, 0.0, 5.0]];
        r.raise(&[on(&shape, &at)]);
        let raised: Vec<(usize, usize)> = (0..64).filter(|&i| r.heights[i] == 3.0).map(|i| (i % 8, i / 8)).collect();
        assert_eq!(raised, [(1, 1), (2, 1), (1, 2), (2, 2)]);
        assert_eq!(r.heights.iter().filter(|&&v| v == 1.0).count(), 60);

        // Under the ground, off the map, or not a number: nothing.
        let before = r.clone();
        for moved in [[1.0, -4.0, 5.0], [100.0, 0.0, 5.0], [f32::NAN, 0.0, 5.0]] {
            r.raise(&[on(&shape, &[at[0], at[1], at[2], moved])]);
        }

        assert_eq!(r, before);

        // A river lower than what is there stays under it, and is seen where it is higher.
        let river = Shape { river: true, ..shape };
        r.raise(&[on(&river, &[at[0], [0.0, 2.0, 0.0], at[2], at[3]])]);
        assert_eq!(r, before);
        r.raise(&[on(&river, &[at[0], [0.0, 2.0, 0.0], at[2], [5.0, 0.0, 5.0]])]);
        assert_eq!(r.river.iter().filter(|&&b| b).count(), 4);
        assert_eq!(r.picture().len(), 8 * 8 * 4);
    }

    #[test]
    fn a_model_over_the_rows_of_several_threads_is_whole() {
        // A slope 300 rows long, 2 to 302 high.
        let mut r = Relief { w: 4, h: 400, size: [4.0, 400.0], heights: vec![0.0; 1600], river: vec![false; 1600] };
        let shape = Shape {
            points: vec![[0.0, 2.0, 0.0], [4.0, 2.0, 0.0], [4.0, 302.0, 300.0], [0.0, 302.0, 300.0]],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            river: false,
        };
        let at = |z: f32| [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, z]];
        r.raise(&[on(&shape, &at(50.0)), on(&shape, &at(-1000.0))]);
        for (row, heights) in r.heights.as_chunks::<4>().0.iter().enumerate() {
            // The middle of the row, from the south edge of the slope.
            let z = 349.5 - row as f32;
            let height = if (0.0..=300.0).contains(&z) { z + 2.0 } else { 0.0 };
            assert!(heights.iter().all(|h| (h - height).abs() < 0.01), "row {row}: {heights:?}");
        }
    }

    /// `tile_mask.dds` of these pixels, rows from the south.
    fn tile_mask(w: u32, h: u32, pixels: &[u8]) -> Vec<u8> {
        let mut out = vec![0; 128];
        out[..4].copy_from_slice(b"DDS ");
        for (at, v) in [(12, h), (16, w), (80, 0x2_0000), (88, 8)] {
            out[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }

        out.extend(pixels);
        out
    }

    #[test]
    fn the_sea_is_where_the_tile_mask_says() {
        // Two hexes by one, 8 samples a hex; the south-west hex's northern half and all of the east one are sea.
        let size = [HEX[0] * 2.0, HEX[1]];
        let mut r = Relief { w: 16, h: 8, size, heights: vec![1.0; 128], river: vec![false; 128] };
        (r.heights[8], r.heights[0]) = (-2.0, -3.0);
        let file = tile_mask(4, 2, &[16, 0, 32, 32, 32, 32, 32, 32]);
        let mut flooded = r.clone();
        flooded.flood(&file).unwrap();
        assert_eq!(flooded.heights[8], -2.0, "what is under the sea already stays");
        assert_eq!(flooded.heights[0], -3.0);
        let land: Vec<usize> = (0..128).filter(|&i| flooded.heights[i] > 0.0).collect();
        assert_eq!(land, (0..32).map(|i| (4 + i / 8) * 16 + i % 8).collect::<Vec<_>>());

        // The relief is left as it is by what is not a mask.
        let mut compressed = file.clone();
        compressed[80] = 4;
        for bad in [&file[..file.len() - 1], &file[..100], &tile_mask(0, 9, &[]), &tile_mask(u32::MAX, u32::MAX, &[]), &compressed] {
            let mut same = r.clone();
            assert!(same.flood(bad).is_err());
            assert_eq!(same, r);
        }
    }

    /// A TGA of regions: two colours, rows from the north.
    fn tga(w: u16, h: u16, pixels: &[u16]) -> Vec<u8> {
        let mut out = vec![0, 1, 1, 0, 0, 2, 0, 32, 0, 0, 0, 0];
        out.extend([w.to_le_bytes(), h.to_le_bytes()].concat());
        out.extend([16, 0]);
        out.extend([[3, 2, 1, 255], [30, 20, 10, 255]].concat());
        out.extend(pixels.iter().flat_map(|p| p.to_le_bytes()));
        out
    }

    #[test]
    fn regions_are_the_colours_from_the_north() {
        let file = tga(3, 2, &[0, 0, 1, 1, 1, 1]);
        let r = regions(&file).unwrap();
        assert_eq!((r.w, r.h, &r.colours[..]), (3, 2, &[[1, 2, 3], [10, 20, 30]][..]));
        assert_eq!(r.cells, [0, 0, 1, 1, 1, 1]);

        // The south-east pixel, and the nearest one of a point off the map.
        assert_eq!(r.pixel([6.0, 4.0], [5.9, 3.9]), 5);
        assert_eq!(r.pixel([6.0, 4.0], [-1.0, 9.0]), 3);

        assert!(regions(&file[..file.len() - 1]).is_err());
        assert!(regions(&file[..20]).is_err());
        assert!(regions(&tga(3, 2, &[0, 0, 1, 1, 1, 2])).is_err());
        let mut true_colour = file;
        true_colour[2] = 2;
        assert!(regions(&true_colour).is_err());
        assert!(regions(b"PNG").is_err());
    }

    #[test]
    fn the_regions_cover_the_map() {
        // The sizes of the game's own maps and of one built with its tools: the regions, the height map (samples), the columns.
        let maps = [
            ([2216, 1668], [8864, 5780], 1108, "square"),
            ([2880, 1941], [11520, 7764], 1440, "hexes"),
            ([1600, 1201], [6400, 4804], 800, "hexes"),
            ([952, 960], [1920, 1668], 238, "square"),
        ];
        for ([w, h], samples, columns, name) in maps {
            let r = Regions { w, h, cells: vec![], colours: vec![] };
            let size = [samples[0] as f32 * SAMPLE[0], samples[1] as f32 * SAMPLE[1]];
            let (covered, n) = r.covers(size);
            assert_eq!(n, columns, "{name} {w} x {h}");
            assert!((covered[0] - f64::from(columns) * f64::from(HEX[0])).abs() < 1e-6);
            assert!((covered[1] - f64::from(size[1])).abs() < f64::from(HEX[1]), "{covered:?} on {size:?}");
        }
    }

    #[test]
    fn a_point_is_in_the_nearest_hex() {
        // Settlements of a map 238 columns wide, whose hexes are known.
        for (at, hex) in [([92.340_645, 139.849_76], [138, 181]), ([114.422_104, 55.244_522], [171, 71]), ([49.516, 98.126_63], [74, 127])]
        {
            assert_eq!(hex_at(at, 158.585, 238), hex);
        }

        assert_eq!(hex_at([-1.0, -1.0], 158.585, 238), [0, 0]);
    }

    /// `global_props.bin` of these files.
    fn container(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = (files.len() as u32).to_le_bytes().to_vec();
        let mut start = 0u32;
        for (name, bytes) in files {
            out.extend([name.as_bytes(), &[0], &start.to_le_bytes()].concat());
            start += bytes.len() as u32;
        }

        out.extend(files.iter().flat_map(|f| f.1.clone()));
        out
    }

    /// A BMD of version 27 with these props (model, x, a decal), its other lists empty. A "hill" lies on the ground.
    fn bmd(props: &[(&str, f32, bool)]) -> Vec<u8> {
        // Every other list: its version (none for a few of them), then a count of 0. The playable area is a rectangle and flags.
        const BEFORE: &str = "0100000000000100000000000b00000000000000000000000000000000000100000000000100000000000100000000000000\
                              0000000000000100000000000000000000000000";
        const AFTER: &str = "0100000000000100010000000000010000000000010000000000010000000000010000000000010000000000010000000000\
                             010000000000030000008042000080420000f0440000f0440001000101010101000000000001000000000001000000000001\
                             0000000000010000000000010000000000010000000000070000000000010000000000010000000000010000000000000000\
                             00";
        let bytes = |hex: &str| -> Vec<u8> {
            let digits: Vec<u8> = hex.chars().filter_map(|c| c.to_digit(16)).map(|d| d as u8).collect();
            digits.chunks_exact(2).map(|d| d[0] << 4 | d[1]).collect()
        };
        let text = |s: &str| [&(s.len() as u16).to_le_bytes(), s.as_bytes()].concat();
        let mut out = [&b"FASTBIN0\x1b\0"[..], &bytes(BEFORE), &2u16.to_le_bytes(), &(props.len() as u32).to_le_bytes()].concat();
        out.extend(props.iter().flat_map(|p| text(p.0)));
        out.extend((props.len() as u32).to_le_bytes());
        for (i, (model, x, decal)) in props.iter().enumerate() {
            let transform = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, *x, 0.0, 0.0f32];
            out.extend([&30u16.to_le_bytes()[..], &(i as u32).to_le_bytes()].concat());
            out.extend(transform.iter().flat_map(|v| v.to_le_bytes()));
            out.push(u8::from(*decal));
            out.extend(bytes("00000000000000 0000000000000000 00 0400 0000010101010000 00000000"));
            out.extend(text("BHM_CLASSIC"));
            out.extend([0; 11]);
            out.push(u8::from(*model == "hill"));
            out.extend([0; 23]);
        }

        out.extend(bytes(AFTER));
        out
    }

    #[test]
    fn the_placed_models_of_every_file_are_read() {
        let files =
            [("a.bin", bmd(&[("rock", 1.0, false), ("road", 2.0, true)])), ("b.bin", bmd(&[("hill", 3.0, false), ("rock", 4.0, false)]))];
        let file = container(&files);
        let read = props(&file).unwrap();
        assert_eq!(read.models, ["rock", "hill"]);
        let placed: Vec<(u32, f32)> = read.props.iter().map(|p| (p.model, p.transform[3][0])).collect();
        assert_eq!(placed, [(0, 1.0), (1, 3.0), (0, 4.0)]);
        assert_eq!(read.props.iter().map(|p| p.on_ground).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(read.detailed(), [false, true]);

        assert_eq!(rewritten(&file).unwrap(), file);
        assert_eq!(props(&container(&[])).unwrap(), Props::default());
        for cut in [2, 8, 20] {
            assert!(props(&file[..cut]).is_err(), "{cut}");
        }

        // A file that is not read leaves the others.
        assert!(rewritten(&file[..file.len() - 1]).is_err());
        let read = props(&file[..file.len() - 1]).unwrap();
        assert_eq!((read.models, read.unread.len()), (vec!["rock".to_owned()], 1));
        assert!(read.unread[0].starts_with("b.bin: "), "{}", read.unread[0]);
    }

    #[test]
    fn a_file_placed_for_some_campaigns_says_which() {
        // The first file places the others, each for its kinds of campaign, and a prefab of the packs.
        let mut root = Bmd::decode(&mut std::io::Cursor::new(bmd(&[])), &None).unwrap();
        root.prefab_instance_list_mut().set_serialise_version(1);
        for (key, mask) in [("usual.bin", 1), ("Other.bin", 0b100), ("all.bin", 0), ("prefabs/tent.bmd", 1)] {
            let list = root.prefab_instance_list_mut().prefab_instances_mut();
            list.push(Default::default());
            let i = list.last_mut().unwrap();
            i.set_serialise_version(9).set_key(key.to_owned()).set_campaign_type_mask(mask).set_height_mode("BHM_CLASSIC".to_owned());
        }

        let mut bytes = vec![];
        root.encode(&mut bytes, &None).unwrap();
        let rock = |x| bmd(&[("rock", x, false)]);
        let files =
            [("root.bin", bytes), ("usual.bin", rock(1.0)), ("other.bin", rock(2.0)), ("all.bin", rock(3.0)), ("alone.bin", rock(4.0))];
        let read = props(&container(&files)).unwrap();
        assert_eq!(read.unread, [""; 0]);
        assert_eq!(read.prefabs, 1);
        assert_eq!(read.props.iter().map(|p| p.kinds).collect::<Vec<_>>(), [1, 0b100, u64::MAX, u64::MAX]);
    }

    #[test]
    fn a_models_vertices_are_around_its_blocks_pivot() {
        let block = |y: f32, vertices: &[[f32; 3]]| {
            let mut block = MeshBlock::default();
            block.material_mut().set_v_pivot([1.0, y, 2.0].into());
            block.mesh_mut().set_indices(if vertices.is_empty() { vec![] } else { vec![0, 1, 2] });
            let vertex = |p: &[f32; 3]| {
                let mut v = Vertex::default();
                v.set_position([p[0], p[1], p[2], 1.0].into());
                v
            };
            block.mesh_mut().set_vertices(vertices.iter().map(vertex).collect());
            block
        };
        let lod = |blocks: Vec<MeshBlock>| {
            let mut lod = Lod::default();
            lod.set_mesh_blocks(blocks);
            lod
        };
        let points = [[-1.0, -5.0, 0.0], [1.0, -5.0, 0.0], [0.0, 5.0, 0.0]];
        let mut model = RigidModel::default();
        // The last level of detail has nothing to draw: the one before is read.
        model.set_lods(vec![lod(vec![]), lod(vec![block(5.0, &points), block(6.0, &points)]), lod(vec![block(0.0, &[])])]);
        let shape = triangles(&model, false);
        assert_eq!(shape.points[..3], [[0.0, 0.0, 2.0], [2.0, 0.0, 2.0], [1.0, 10.0, 2.0]]);
        assert_eq!((shape.bounds()[1][1], shape.triangles), (11.0, vec![[0, 1, 2], [3, 4, 5]]));

        // The first one that has something, for a mountain.
        let detailed = lod(vec![block(9.0, &points)]);
        model.set_lods([vec![lod(vec![]), detailed], model.lods()[1..].to_vec()].concat());
        assert_eq!(triangles(&model, true).bounds()[1][1], 14.0);
        assert_eq!(triangles(&model, false).bounds()[1][1], 11.0);
    }

    #[test]
    fn the_pieces_of_a_map_are_not_maps() {
        let paths = ["b_map/full_height_map.dds", "b_map/pieces/event_1/full_height_map.dds", "a_map/full_height_map.dds"];
        assert_eq!(maps(&paths.map(|p| format!("terrain/campaigns/{p}"))), ["a_map", "b_map"]);
    }

    #[test]
    fn a_dressed_model_names_its_geometry() {
        let file = b"<model version=\"1\">\r\n  <geometry>a/b.rigid_model_v2</geometry>\r\n</model>";
        assert_eq!(geometry(file).as_deref(), Some("a/b.rigid_model_v2"));
        assert_eq!(geometry(b"<model/>"), None);
    }
}
