# Warhammer III's sky and its way to the screen

How the campaign's sky is drawn with the game's own files and shaders, as the renderer does it (`wce_render::warhammer_3`). Read on
2026-12-26 from the release's packs and from the shaders' disassembly. **Not compared with a frame of the game yet**: what is inferred
is marked ASSUMPTION.

## From the environment to the shader

Nothing here is named in the executable: each file names the next.

| File | What it gives |
| --- | --- |
| `.environment` | `environment_prefab`: the sky's prefab. `lighting@skydome_texture_file`: a texture over the sky's material's |
| `prefabs/*.bmd` | the props: a `.wsmodel` and a transform each. `sky_campaign.bmd` has one, at 900 times the model's size |
| `.wsmodel` | the geometry, and a material for each mesh and level of detail. Without a `version`: in the meshes' order |
| `.rigid_model_v2` | version 8. `skyboxes/skydome_full` is a whole sphere |
| `.xml.material` | the `.xml.shader`, the textures by the shader's names, the parameters |
| `.xml.shader` | the source, the entry points (`vs`, `ps`...), and the rasterizer, depth and blend states |
| `fxc/<source>_<hash>.hlsl_compiled` | the shader of that source and entry point ([warhammer_3_shaders.md](warhammer_3_shaders.md)) |

`skydome.hlsl`, Attila's sky, is there too, but `render_skydome` is off in the campaign's environments.

## `basic_sky.xml.hlsl` (`vs40_main`, `ps_skybox`)

- A vertex is its position times `max(w, 1)`, the uvs, the normal, tangent and bitangent as the file's bytes (0 to 1), and the colour.
  The instance brings the world matrix's three rows (`POSITION1` to `POSITION3`) and six vectors this pixel shader doesn't read.
- The states: counter-clockwise faces culled, no depth clip, no depth, no blend.
- `xml_auto_array_parameters` is a structured buffer of one element, the material's parameters in the file's order: `flow_power`,
  `flow_speed`, `horizon_flow_fade_width`, `horizon_flow_start`, `pole_colour` (3), `pole_flow_mask_width`, `pole_tint_amount`.
- `t_skydome_texture_array` replaces the material's `t_xml_base_colour` when `g_skydome_texture_array_enabled` is set: up to eight
  slices, each with its weight. ASSUMPTION: the game crossfades the weathers of a campaign map with them; one is drawn here.
- The colour is the texture's times `g_cubemap_sun_colour_scale` times 7.61524e-5. ASSUMPTION: that constant is the environment's
  `lighting@sun_colour_scale`, by its name. `lighting@sky_colour_scale` has the same value in 48 of the 87 files, another in 28 and
  0 in 11, some of them with a sky.
- ASSUMPTION: `g_wind_direction` is (sin, cos) of `weather@wind_dir_degrees`. Only a sky that flows shows it.

## `hdr_to_screen.hlsl` (`vs40_main`, `ps40_main_sm40`)

The scene's half floats to the screen: the tone mapping by the luminance (`tone_mapping@brightness` and `@burn`), then `g_brightness`
and `g_inv_gamma_output` (ASSUMPTION: the graphics options' brightness and gamma, as Attila's), then `colour_matrix` (the identity
here), then the mean by `lut_weights` of three lookup tables of 32 x 32 x 32 (`lut/<post_processing@lut_texture_file>.dds`).
ASSUMPTION: the other two are those of the weathers it crossfades with; the first alone is taken here.

The automatic exposure's settings (`target_exposure`...) are not applied: this pass has no constant for them, and where the game uses
them is not found yet.

## What is drawn

Of the release's 87 environments, 63 show their sky, the 51 with the campaign's prefab among them (`skavenblight.environment` black: its
sun scale is 1, the others' tens of thousands). The other 24:

- 6 name no prefab: no sky.
- 16, all of battles but two, have a sky of another shader, not drawn yet: `wh_skydome_01.xml.hlsl` (9) and
  `wh_skydome_lightning.xml.hlsl` (7, with planes of `rigid_matte_plane_ethereal.xml.hlsl`).
- 2 have a prefab with props of version 30, which rpfm_lib does not read.
