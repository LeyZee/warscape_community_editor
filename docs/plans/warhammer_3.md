# Warhammer III support

**Status** (2026-12-26, branch `wip/wh3-campaign-map`): step 1 done: the Weather tool opens, edits and saves Warhammer III's
`.environment` and `.lighting` files, without drawing them. Steps 4 (a campaign map from above, read only) and 5 (the light on a
relief) are first versions, their limits below. Next: the game's shaders (step 6). Harnesses: `cargo test -p wce_weather --test
environment_sections` and `cargo test -p wce_terrain_io --lib warhammer3` (made-up files; no file of the game is in the repository).

Warhammer III is of a later engine generation than Attila, Rome 2 and Thrones: PFH5 packs, a 64-bit executable, another environment
format, other shaders. The other games' path (docs/plans/rome2.md: a `GameProfile`, tools hidden until they read the game's files)
fits, tool by tool, with one addition: `GameFeatures::rendering` is off, so no renderer is made for it and only tools that edit without
a scene are shown.

## Step 1: environments and lightings edited: done

- `GameProfile::WARHAMMER_3`: the manifest lists the release's packs (all 271 on disk, every language). `default_environment` and the
  launch keys are the game's; the map facts and the graphics catalogue are not read from it: only hidden tools use them.
- The format: [weather_files.md](../formats/weather_files.md#warhammer-iiis-environments-environment_file). The Inspector:
  [weather.md](../tools/weather.md). Three Kingdoms' files have the same root (version 12; docs/plans/three_kingdoms.md): not tried
  here, and its Weather tool stays hidden.
- Checked on the 92 files of the release: each saves byte for byte unedited; each numeric attribute set alone (25,086 edits) changes
  only its own bytes; every Inspector row has an id of its own, and an edit of a number or a colour is one undo entry.
- Checked in the game (Immortal Empires, one camera, before and after): `bretonnia.environment` with a lower sun and another
  `sun_colour`, saved by the editor on Windows and put in a mod pack, lights the campaign map accordingly.
- The Weather definitions panel reads and writes the file as it is (Attila's format); its tooltips and ranges are Attila's, not checked
  here. A rename also writes the names in the environments and the `.environment_group` files.
- The tooltips go by the settings' names and Attila's settings: assumptions. Measured in the game (campaign map): `target_exposure` 2.3
  to 1 takes about 20 % of the light away, `ambient_fudge_factor` 4 to 1 about 22 %, and the height fog is at an absolute height.

## Step 2: the campaign's lighting zones: todo

`terrain/campaigns/<map>/environment_collection.xml` places the environments on a campaign map, as Attila's does, with cylinders
besides the spheres. Editing it needs no renderer.

## Step 3: `.environment_group` files: todo

Several environments by time of day in one file: the Inspector on one of them at a time.

## Step 4: the campaign map from above: first version, read only

The Terrain tool shows a campaign map of the packs from above ([terrain.md](../tools/terrain.md)): it needs no renderer. The files and
their scale: [warhammer_3_campaign_map.md](../formats/warhammer_3_campaign_map.md). Next, each on its own: moving a placed model (every
file of `global_props.bin` is written back byte for byte), the lighting zones of step 2 drawn on the map, the ground.

Not right yet:

- **It is not the game's picture**: a relief of the heights and the models' shapes, to be replaced by the viewport of step 6. A model
  is a height a place here, so an overhang or a bridge is a solid block.
- **It needs readers that rpfm_lib's develop branch does not have**: props of version 30, particle emitters of version 11, composite
  scenes of version 12. This branch takes them from a fork's branch (`Cargo.toml`).

Checked with the game's files: a map of a mod with 416 mountains beside a picture of the game, the prologue's map (highest point 25.5
with the models) and the Realm of Chaos map (487,891 props of 2,166 models, open in 10 s on a desktop PC); the seas of these and of
Immortal Empires. Not checked: a region's colour for 13 of Immortal Empires' 554, and the prologue's regions, whose picture in the
packs is of another version of the map.

Changing a region's border is not one file: the hexes, the borders, the paths and the trade routes are compiled from the same drawing.

## Step 5: the light on a relief: first version, approximate

The Light preview of the Weather tool ([weather.md](../tools/weather.md)) lights a campaign map's relief by the open file. Its numbers
are set by eye against one picture of the game. Next: set against several pictures of known lightings and cameras; the colour tables
and the sky's texture, which are files of the packs; the ground's own colours.

## Step 6: the viewport: todo, the large part

The views are to be the other games', drawn with this game's own shaders; the pictures of steps 4 and 5 go then. The renderer reads
Attila's shaders by name; most of those names are not in Warhammer III's `shaders.pack`, and its lighting is in other units (sun scales
of tens of thousands against 1 to 5). The shaders are read on the branch `feature/wh3-shaders`, and over half of those the editor uses
are there under their source and entry point. Then the sky, then the campaign map's ground with its own textures.
