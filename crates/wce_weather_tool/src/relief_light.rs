//! What Warhammer III's lighting does to a relief, for the Light preview: the sun, the ambient light, the fog, the exposure and the
//! colour settings of an `<environment_file>`. A model of the game's, not its shaders: which numbers are guesses is said at each.

use wce_formats::xml_doc::XmlDoc;
use wce_foundation::math::Float3;
use wce_scene::environment::colour_to_linear;
use wce_terrain_io::relief_view::Seen;

/// The ambient light a unit of `sky_colour_scale` gives, against the sun's. A guess from one measure in the game: `ambient_fudge_factor`
/// 4 to 1 takes about 22 % of the picture's light.
const AMBIENT: f32 = 0.15;

/// The picture's brightness for a `target_exposure` of 1. A guess, set against one picture of the game.
const EXPOSURE: f32 = 1.0 / 30000.0;

/// The exposure taken for a file without one (`target_exposure` -1): what most of the campaign's files have.
const USUAL_EXPOSURE: f32 = 2.3;

/// Over what distance the height fog thickens (map units). A guess, set against the same picture.
const HEIGHT_FADE: f32 = 150.0;

/// What the ground reflects: grass where it is level, rock where it is steep (linear).
const GRASS: [f32; 3] = [0.17, 0.125, 0.02];
const ROCK: [f32; 3] = [0.17, 0.155, 0.14];

/// The settings the preview reads.
#[derive(Clone, Debug, PartialEq)]
pub struct ReliefLight {
    /// The direction to the sun.
    pub sun_direction: [f32; 3],
    sun: [f32; 3],
    ambient: [f32; 3],
    water: [f32; 3],
    fog: Option<Fog>,
    exposure: f32,

    /// The picture's gain, contrast and saturation, for each channel.
    brightness: [f32; 3],
    contrast: [f32; 3],
    saturation: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
struct Fog {
    colour: [f32; 3],
    density: f32,
    clear: f32,
    fade: f32,
    bottom: f32,
    top: f32,
    height_density: f32,
    height_clear: f32,
}

fn mul(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] * b[k])
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

impl ReliefLight {
    pub fn read(doc: &XmlDoc) -> Self {
        let number = |element: &str, name: &str, or: f32| {
            let text = doc.elements_named(element).first().and_then(|&e| doc.get(e, name));
            text.and_then(|t| t.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(or)
        };
        // Each component's `colour` is a child of its own: the one inside it.
        let colour = |element: &str, name: &str, or: [f32; 3]| {
            let parent = doc.elements_named(element).first().copied();
            let found = doc.elements_named(name).iter().copied().find(|&e| doc.elements()[e].parent == parent);
            let c = found.map_or(or, |e| {
                ["r", "g", "b"].map(|k| doc.get(e, k).and_then(|t| t.trim().parse().ok()).filter(|v: &f32| v.is_finite()).unwrap_or(0.0))
            });
            let c = colour_to_linear(Float3::new(c[0], c[1], c[2]));
            [c.x, c.y, c.z]
        };
        let (azimuth, elevation) = (
            number("lighting", "sun_direction_azimuth", 0.0).to_radians(),
            number("lighting", "sun_direction_elevation", 45.0).to_radians(),
        );
        let sky = colour("sunsky", "sky_colour", [0.5, 0.6, 0.75]);
        let scale = number("lighting", "sky_colour_scale", 1.0);
        let ambient = AMBIENT * scale * number("lighting", "ambient_scale", 1.0) * number("lighting", "ambient_fudge_factor", 1.0);
        let sun = number("lighting", "sun_colour_scale", 1.0);
        let on =
            |element: &str| doc.elements_named(element).first().and_then(|&e| doc.get(e, "enabled")).is_none_or(|t| t.trim() != "false");
        let fog_colour = colour("fog", "colour", [0.5; 3]);
        let target = number("tone_mapping", "target_exposure", -1.0);
        let rgb = |name: &str| ["r", "g", "b"].map(|c| number("post_processing", &format!("{name}_{c}"), 1.0));
        let overlay = colour("post_processing", "overlay", [1.0; 3]);
        let brightness = number("tone_mapping", "brightness", 1.0);
        Self {
            sun_direction: [elevation.cos() * azimuth.sin(), elevation.sin(), elevation.cos() * azimuth.cos()],
            sun: colour("lighting", "sun_colour", [1.0; 3]).map(|c| c * sun),
            ambient: sky.map(|c| c * ambient),
            water: colour("lighting", "deep_water_colour", [0.1, 0.17, 0.16]),
            fog: (on("fog") && !doc.elements_named("fog").is_empty()).then(|| Fog {
                // Halfway to the sky's colour, which the game's fog takes far away (`far_skybox_lerp`): a guess.
                colour: lerp(fog_colour, sky, number("fog", "far_skybox_lerp", 0.0) * 0.5).map(|c| c * scale * 0.9),
                density: number("fog", "density", 0.0),
                clear: number("fog", "clear_distance", 0.0),
                fade: number("fog", "clear_distance_fade_out", 60.0).max(1.0),
                bottom: number("fog", "height_bottom", 0.0),
                top: number("fog", "height_top", 0.0),
                height_density: number("fog", "height_density", 0.0),
                height_clear: number("fog", "height_fog_clear_distance", 0.0),
            }),
            exposure: EXPOSURE * if target < 0.0 { USUAL_EXPOSURE } else { target },
            brightness: mul(rgb("brightness"), overlay).map(|c| c * brightness),
            contrast: rgb("contrast"),
            saturation: rgb("saturation"),
        }
    }

    /// How much of the light from a point the fog replaces.
    fn fogged(fog: &Fog, height: f32, distance: f32) -> f32 {
        let thickness = ((fog.top - height) / (fog.top - fog.bottom).max(0.01)).clamp(0.0, 1.0);
        let far = fog.density * (distance - fog.clear).max(0.0) / fog.fade;
        let low = fog.height_density * thickness * (distance - fog.height_clear).max(0.0) / HEIGHT_FADE;
        1.0 - (-(far + low).powi(2)).exp()
    }

    /// A pixel's colour: what it sees, and whether the sun reaches it (`relief_view::ReliefView::sunlit`).
    pub fn pixel(&self, seen: &Seen, lit: f32) -> [u8; 3] {
        let light = if seen.distance.is_finite() {
            let steep = ((0.86 - seen.normal[1]) / 0.2).clamp(0.0, 1.0);
            let ground = if seen.water { self.water } else { lerp(GRASS, ROCK, steep) };
            let facing = seen.normal.iter().zip(&self.sun_direction).map(|(a, b)| a * b).sum::<f32>().max(0.0);
            let open = 0.5 + 0.5 * seen.normal[1];
            let light = mul(ground, std::array::from_fn(|k| self.sun[k] * facing * lit + self.ambient[k] * open));
            match &self.fog {
                Some(f) => lerp(light, f.colour, Self::fogged(f, seen.at[1], seen.distance)),
                None => light,
            }
        } else {
            // The sky's texture is not read: the fog's colour, or the ambient light's.
            self.fog.as_ref().map_or(self.ambient, |f| f.colour)
        };
        self.screen(light)
    }

    /// The light as the screen shows it: exposed, its brightest tones held back, then the colour settings.
    fn screen(&self, light: [f32; 3]) -> [u8; 3] {
        let c = light.map(|v| {
            let v = (v * self.exposure).max(0.0);
            (v / (1.0 + v)).powf(1.0 / 2.2)
        });
        let c: [f32; 3] = std::array::from_fn(|k| ((c[k] * self.brightness[k]) - 0.5) * self.contrast[k] + 0.5);
        let grey = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        std::array::from_fn(|k| ((grey + (c[k] - grey) * self.saturation[k]) * 255.0 + 0.5).clamp(0.0, 255.0) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<environment_file>
  <lighting sun_colour_scale="60000" sun_direction_azimuth="90" sun_direction_elevation="30" sky_colour_scale="60000" ambient_scale="1" ambient_fudge_factor="4">
    <sun_colour r="1" g="0.8" b="0.6"/><deep_water_colour r="0.1" g="0.2" b="0.2"/>
  </lighting>
  <sunsky><sky_colour r="0.5" g="0.6" b="0.75"/></sunsky>
  <fog enabled="true" density="1.3" clear_distance="55" clear_distance_fade_out="60" height_bottom="1" height_top="4.5" height_density="1.8" height_fog_clear_distance="20">
    <colour r="0.3" g="0.4" b="0.6"/>
  </fog>
  <tone_mapping target_exposure="2.3"/>
</environment_file>"#;

    fn light(from: &str, to: &str) -> ReliefLight {
        assert!(FILE.contains(from));
        ReliefLight::read(&XmlDoc::parse(FILE.replacen(from, to, 1).into_bytes()).unwrap())
    }

    /// Level ground `distance` away, at a height.
    fn ground(height: f32, distance: f32) -> Seen {
        Seen { at: [0.0, height, 0.0], normal: [0.0, 1.0, 0.0], distance, water: false }
    }

    fn sum(c: [u8; 3]) -> u32 {
        c.iter().map(|v| u32::from(*v)).sum()
    }

    #[test]
    fn the_sun_is_where_the_file_says() {
        let d = light("", "").sun_direction;
        assert!((d[0] - 0.866).abs() < 0.001 && (d[1] - 0.5).abs() < 0.001 && d[2].abs() < 0.001, "{d:?}");
    }

    #[test]
    fn each_setting_moves_the_picture_its_way() {
        let (near, far, high) = (ground(1.0, 15.0), ground(1.0, 120.0), ground(10.0, 40.0));
        let usual = light("", "");
        let brighter = |a: &ReliefLight, b: &ReliefLight, s: &Seen, lit: f32| sum(a.pixel(s, lit)) > sum(b.pixel(s, lit));
        assert!(sum(usual.pixel(&near, 1.0)) > sum(usual.pixel(&near, 0.0)), "the sun");
        assert!(brighter(&usual, &light("elevation=\"30\"", "elevation=\"10\""), &near, 1.0), "a lower sun");
        assert!(brighter(&usual, &light("fudge_factor=\"4\"", "fudge_factor=\"1\""), &near, 0.0), "less ambient light");
        assert!(brighter(&usual, &light("exposure=\"2.3\"", "exposure=\"1\""), &near, 1.0), "less exposure");

        // The fog leaves what is near, and takes what is far or low.
        let clear = light("enabled=\"true\"", "enabled=\"false\"");
        assert_eq!(usual.pixel(&near, 1.0), clear.pixel(&near, 1.0));
        assert_eq!(usual.pixel(&high, 1.0), clear.pixel(&high, 1.0));
        assert_ne!(usual.pixel(&ground(1.0, 50.0), 1.0), clear.pixel(&ground(1.0, 50.0), 1.0));
        assert_ne!(usual.pixel(&far, 1.0), clear.pixel(&far, 1.0));
    }

    #[test]
    fn a_file_that_lacks_everything_or_writes_nonsense_is_read() {
        for text in
            ["<lighting_file/>", "<environment_file><lighting sun_colour_scale=\"x\" ambient_scale=\"inf\"/><fog/></environment_file>"]
        {
            let l = ReliefLight::read(&XmlDoc::parse(text.as_bytes().to_vec()).unwrap());
            l.pixel(&ground(1.0, 100.0), 1.0);
        }
    }
}
