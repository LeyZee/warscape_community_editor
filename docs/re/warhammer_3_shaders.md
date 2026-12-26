# Warhammer III's shaders: where they are and what they share with Attila's

Read on 2026-12-26 from the release's `shaders.pack`: every shader decoded and reflected, none failing. Nothing here was measured in a
frame of the game: the values it writes into the constants are not known, and a constant of the same name and place as Attila's is only
assumed (ASSUMPTION) to have the same meaning.

Tool: `shader_info` (wce_d3d11 example) with `WCE_GAME_KEY=warhammer_3`: `shader_info <game> skydome ps40_skygen` shows the shaders of
`skydome.hlsl` with that entry point: their constants, resources and signatures.

## The files

`fxc/<source>_<hash>.hlsl_compiled`, the source with `_` for `/` and `.`, the hash of 32 digits:
`fxc/fx_skydome_hlsl_11cd….hlsl_compiled` is one of `fx/skydome.hlsl`. The file (`HlslCompiled` in rpfm_lib) holds the source's path,
the entry point, the stage (`PS`), the shader model, flags, the defines and the bytecode: Direct3D 11, shader model 5.0, reflection
kept.

- 11,394 files of 919 sources: 8,590 pixel, 2,096 vertex, 528 geometry, 137 compute, 22 domain and 21 hull shaders.
- **Source, entry point, stage and defines name one file each**, so that is a shader's name here. The source gives the start of the
  file's name, and no source has more than 111 files: finding a shader opens those only, no index of the pack is needed.
- The defines have no values. `SM_5_0` is in every file, `PIXEL_SHADER` and `VERTEX_SHADER` go with the stage; those that choose a
  variant are `ENABLE_SHADOWS` (3,866 files), `INSTANCE_PREVIOUS_WORLD` (260), `ENABLE_POINT_SHADOWS` and
  `POINT_SHADOWS_HARDWARE_GATHER_5_0` (16).
- Every vertex shader's file holds two shaders. The second has no outputs. Not known: when the game uses it.
- 736 of the sources (8,596 files) are `*.xml.hlsl`: by their names, generated from a material's XML (ASSUMPTION), nearly all in
  `shaders/`. The other 183 are in `fx/` and `shaders/`; 91 of Attila's 111 sources are there under the same name.

## Against the shaders the editor uses

Attila's name `dx11_default_sm_3_0_skydome.hlsl_ps_ps30_skygen` is `skydome.hlsl`, `ps30_skygen`; Warhammer III's entry points say
`vs40_` / `ps40_` where Attila's say `vs30_` / `ps30_`. Of the 202 pairs of source and entry point the editor names, that aside:

| | Pairs | Which |
| --- | --- | --- |
| There | 108 | sky, clouds, sun, lens flare, ocean, rivers, lakes, campaign borders and shroud, the lit rigid and weighted materials |
| The source is there, not the entry point | 74 | tone mapping, battle fog, point lights, terrain composite, decals, SSAO, MSAA variants, `rigidcommon` and `weightedcommon`'s vertex shaders |
| No such source | 20 | order-independent transparency, MLAA, god rays, depth of field, the particles' simulation |

Of Attila's 108 constant buffers, 69 are there by name (Attila's `camera_VS_PS` is `camera`):

- Every variable at the same place: `skydome_PS`, `cloud_plane_PS` / `_VS`, `lense_flare_PS` / `_VS`, the ocean's
  (`OceanSharedConstants`, `ocean_v2_*`), `river_CB`, `waterplane_VS`, `campaign_CB`, `campaign_border_PS`, `grass_PS`,
  `texture_blend_PS`.
- Changed: `camera` (1,056 bytes, Attila's 576: the variables are there, moved, with the previous frame's beside them),
  `lighting_VS_PS` (480 bytes, 192: 11 of 12 variables, 10 at the same place), `rigid_config_PS`, `shadowmap_PS`, `hdr_to_screen_PS`,
  the terrain's.
- Not there under these names: `weather_shared`, `fog_VS_PS`, `point_light_PS`, the terrain's virtual texture, the particles' own.
