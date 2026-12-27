//! A campaign map's relief seen by a camera, on the CPU: which point of the ground each pixel sees, and which of them the sun reaches. The
//! light is not here: a picture is made again under another light without looking for the points again.

use rayon::prelude::*;

use crate::warhammer3::Relief;

/// The side of a tile of samples whose highest one is kept, to go over them at once.
const TILE: usize = 16;

/// A camera that looks at a point of the map (map units, x east and z north from the south-west corner; degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: [f32; 2],
    pub distance: f32,

    /// Where it looks: 0 north, 90 east.
    pub heading: f32,

    /// How far it looks down: 90 straight.
    pub pitch: f32,

    /// The vertical field of view.
    pub fov: f32,
}

/// What a pixel sees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// The point of the ground (map units, x east, y up, z north).
    pub at: [f32; 3],
    pub normal: [f32; 3],

    /// How far from the camera: infinite for the sky, whose `at` is the direction looked in.
    pub distance: f32,

    /// The sea or a river.
    pub water: bool,
}

/// The relief with what makes looking for its points quick.
pub struct ReliefView {
    relief: Relief,

    /// The highest sample of each tile and of the row and column after it, rows from the north.
    tiles: Vec<f32>,
    across: usize,
    top: f32,
}

fn add(p: [f32; 3], d: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| p[k] + d[k] * t)
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let len = v.iter().map(|c| c * c).sum::<f32>().sqrt().max(f32::MIN_POSITIVE);
    v.map(|c| c / len)
}

impl ReliefView {
    pub fn new(relief: Relief) -> Self {
        let (w, h) = (relief.w as usize, relief.h as usize);
        let (across, down) = (w.div_ceil(TILE), h.div_ceil(TILE));
        let highest = |i: usize| {
            let (x, y) = (i % across * TILE, i / across * TILE);
            let rows = y..(y + TILE + 1).min(h);
            rows.flat_map(|r| &relief.heights[r * w + x..r * w + (x + TILE + 1).min(w)]).fold(f32::MIN, |m, v| m.max(*v))
        };
        let tiles: Vec<f32> = (0..across * down).into_par_iter().map(highest).collect();
        let top = tiles.iter().fold(f32::MIN, |m, v| m.max(*v));
        Self { relief, tiles, across, top }
    }

    /// The map's size (map units).
    pub fn size(&self) -> [f32; 2] {
        self.relief.size
    }

    /// Where a point is among the samples: columns from the west, rows from the north.
    fn sample(&self, x: f32, z: f32) -> [f32; 2] {
        let r = &self.relief;
        [x / r.size[0] * r.w as f32 - 0.5, (r.size[1] - z) / r.size[1] * r.h as f32 - 0.5]
    }

    /// The surface at a point: the ground between the samples, or the sea over it.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let r = &self.relief;
        let [i, j] = self.sample(x, z);
        let (i, j) = (i.clamp(0.0, r.w as f32 - 1.0), j.clamp(0.0, r.h as f32 - 1.0));
        let (x0, y0) = (i as usize, j as usize);
        let (x1, y1) = ((x0 + 1).min(r.w as usize - 1), (y0 + 1).min(r.h as usize - 1));
        let (u, v) = (i - x0 as f32, j - y0 as f32);
        let at = |x: usize, y: usize| r.heights[y * r.w as usize + x];
        let north = at(x0, y0) * (1.0 - u) + at(x1, y0) * u;
        let south = at(x0, y1) * (1.0 - u) + at(x1, y1) * u;
        (north * (1.0 - v) + south * v).max(0.0)
    }

    /// How far along a ray the ground is met, from `start` to at most `end`.
    fn meet(&self, from: [f32; 3], d: [f32; 3], start: f32, end: f32) -> Option<f32> {
        let r = &self.relief;
        let step = r.size[0] / r.w as f32;
        let level = (d[0] * d[0] + d[2] * d[2]).sqrt().max(1e-4);
        let mut t = start;
        let mut above = t;
        while t < end {
            let p = add(from, d, t);
            if p[1] > self.top && d[1] >= 0.0 {
                return None;
            }

            let [i, j] = self.sample(p[0], p[2]);
            let inside = i >= -0.5 && j >= -0.5 && i < r.w as f32 - 0.5 && j < r.h as f32 - 0.5;
            if inside {
                // Over the whole tile, or by a sample.
                let (x, y) = (i.max(0.0) as usize / TILE, j.max(0.0) as usize / TILE);
                let highest = self.tiles[y * self.across + x].max(0.0);
                let out = |c: usize, tile: usize, scale: f32| {
                    let edge = if d[c] * scale > 0.0 { (tile + 1) * TILE } else { tile * TILE } as f32;
                    let at = if c == 0 { i } else { j };
                    if d[c].abs() < 1e-6 { f32::MAX } else { ((edge - at) / (d[c] * scale)).max(0.0) }
                };
                let (sx, sz) = (r.w as f32 / r.size[0], -(r.h as f32) / r.size[1]);
                let leave = out(0, x, sx).min(out(2, y, sz)) + step * 0.05;
                if p[1].min(p[1] + d[1] * leave) > highest {
                    above = t;
                    t += leave;
                    continue;
                }

                if p[1] <= self.height(p[0], p[2]) {
                    let (mut lo, mut hi) = (above, t);
                    for _ in 0..8 {
                        let mid = (lo + hi) * 0.5;
                        let q = add(from, d, mid);
                        if q[1] > self.height(q[0], q[2]) { lo = mid } else { hi = mid }
                    }

                    return Some(hi);
                }
            }

            above = t;
            t += step * 0.7 / level.max(0.3);
        }

        None
    }

    /// Where the camera is.
    pub fn eye(&self, c: &Camera) -> [f32; 3] {
        let (_, _, forward) = axes(c);
        let ground = [c.target[0], self.height(c.target[0], c.target[1]), c.target[1]];
        let mut eye = add(ground, forward, -c.distance);
        eye[1] = eye[1].max(self.height(eye[0], eye[2]) + 0.5);
        eye
    }

    /// What each pixel sees, rows from the top.
    pub fn shoot(&self, c: &Camera, w: u32, h: u32) -> Vec<Seen> {
        let (right, up, forward) = axes(c);
        let eye = self.eye(c);
        let tan = (c.fov.to_radians() * 0.5).tan();
        let far = self.size()[0].hypot(self.size()[1]) + c.distance;
        let mut out = vec![Seen { at: [0.0; 3], normal: [0.0, 1.0, 0.0], distance: f32::INFINITY, water: false }; (w * h) as usize];
        out.par_chunks_mut(w.max(1) as usize).enumerate().for_each(|(y, row)| {
            for (x, seen) in row.iter_mut().enumerate() {
                let sx = ((x as f32 + 0.5) / w as f32 * 2.0 - 1.0) * tan * w as f32 / h as f32;
                let sy = (1.0 - (y as f32 + 0.5) / h as f32 * 2.0) * tan;
                let d = unit(std::array::from_fn(|k| forward[k] + right[k] * sx + up[k] * sy));
                seen.at = d;

                // Straight to the height of the highest ground.
                let start = if d[1] < 0.0 { ((eye[1] - self.top) / -d[1]).max(0.0) } else { 0.0 };
                if let Some(t) = self.meet(eye, d, start, far) {
                    *seen = self.seen(add(eye, d, t), t, tan * 2.0 / h as f32);
                }
            }
        });
        out
    }

    /// The ground at a point met `t` away, a pixel being `pixel` wide a unit away.
    fn seen(&self, p: [f32; 3], t: f32, pixel: f32) -> Seen {
        let r = &self.relief;
        let [i, j] = self.sample(p[0], p[2]);
        let at = |v: f32, n: u32| (v.round().max(0.0) as usize).min(n as usize - 1);
        let river = r.river[at(j, r.h) * r.w as usize + at(i, r.w)];
        let y = self.height(p[0], p[2]);
        let step = (r.size[0] / r.w as f32).max(t * pixel);
        let slope = |x: f32, z: f32| (self.height(p[0] + x, p[2] + z) - self.height(p[0] - x, p[2] - z)) / (2.0 * step);
        let normal = if river || y <= 0.0 { [0.0, 1.0, 0.0] } else { unit([-slope(step, 0.0), 1.0, -slope(0.0, step)]) };
        Seen { at: [p[0], y, p[2]], normal, distance: t, water: river || y <= 0.0 }
    }

    /// For each pixel, 1 where the sun reaches it and 0 where the relief hides it. `sun`: the direction to it.
    pub fn sunlit(&self, seen: &[Seen], sun: [f32; 3]) -> Vec<f32> {
        let sun = unit(sun);
        let step = self.relief.size[0] / self.relief.w as f32;
        let far = if sun[1] > 0.01 { self.top / sun[1] } else { 0.0 };
        seen.par_iter()
            .map(|s| {
                if !s.distance.is_finite() || sun[1] <= 0.01 {
                    return 0.0;
                }

                // Off the surface by more than a sample, so that it does not hide itself.
                let from = add(s.at, s.normal, step * 1.5);
                if self.meet(from, sun, step, far).is_some() { 0.0 } else { 1.0 }
            })
            .collect()
    }
}

/// The camera's right, up and forward.
fn axes(c: &Camera) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let ((sh, ch), (sp, cp)) = (c.heading.to_radians().sin_cos(), c.pitch.to_radians().sin_cos());
    ([ch, 0.0, -sh], [sh * sp, cp, ch * sp], [sh * cp, -sp, ch * cp])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat ground at 1, 64 units a side, 8 samples a unit, with a wall 5 high from x 30 to 32.
    fn wall() -> ReliefView {
        let heights = (0..512 * 512).map(|i| if (240..256).contains(&(i % 512)) { 6.0 } else { 1.0 }).collect();
        ReliefView::new(Relief { w: 512, h: 512, size: [64.0, 64.0], heights, river: vec![false; 512 * 512] })
    }

    #[test]
    fn a_camera_sees_the_point_it_looks_at() {
        let view = wall();
        for (heading, pitch) in [(0.0, 60.0), (90.0, 80.0), (200.0, 45.0)] {
            let c = Camera { target: [45.0, 20.0], distance: 12.0, heading, pitch, fov: 40.0 };
            let seen = view.shoot(&c, 33, 33);
            let middle = seen[33 * 16 + 16];
            assert!((middle.at[0] - 45.0).abs() < 0.1 && (middle.at[2] - 20.0).abs() < 0.1, "{heading}: {:?}", middle.at);
            assert!((middle.distance - 12.0).abs() < 0.1, "{}", middle.distance);
            assert!(middle.normal[1] > 0.999);
        }
    }

    #[test]
    fn right_is_east_when_it_looks_north() {
        let seen = wall().shoot(&Camera { target: [50.0, 20.0], distance: 10.0, heading: 0.0, pitch: 70.0, fov: 40.0 }, 32, 32);
        assert!(seen[31].at[0] > seen[0].at[0] && seen[0].at[2] > seen[32 * 31].at[2]);
    }

    #[test]
    fn the_wall_hides_the_sun_as_far_as_it_should() {
        // The sun in the east, 45 degrees up: the shadow of a wall 5 higher is 5 long, to its west.
        let view = wall();
        let on = |x: f32| Seen { at: [x, 1.0, 20.0], normal: [0.0, 1.0, 0.0], distance: 1.0, water: false };
        assert_eq!(view.sunlit(&[on(24.0), on(26.5), on(29.0), on(40.0)], [1.0, 1.0, 0.0]), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(view.sunlit(&[on(40.0)], [0.0, -1.0, 0.0]), [0.0]);
    }

    #[test]
    fn past_the_map_is_the_sky() {
        let seen = wall().shoot(&Camera { target: [60.0, 60.0], distance: 5.0, heading: 0.0, pitch: 5.0, fov: 40.0 }, 16, 16);
        assert!(seen[0].distance.is_infinite() && seen[0].at[1] > 0.0);
    }
}
