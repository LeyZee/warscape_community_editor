# Warhammer III support

**Status** (2026-12-26, branch `feature/wh3-sky`): step 1 done: the Weather tool opens, edits and saves Warhammer III's
`.environment` and `.lighting` files. Step 4 started: the viewport draws the environments' sky with the game's own shaders. Next: the
ground of the campaign map. Harness: `cargo test -p wce_weather --test environment_sections` and `cargo test -p wce_render --test
warhammer_3` (made-up files; no file of the game is in the repository).

Warhammer III is of a later engine generation than Attila, Rome 2 and Thrones: PFH5 packs, a 64-bit executable, another environment
format, other shaders. The other games' path (docs/plans/rome2.md: a `GameProfile`, tools hidden until they read the game's files)
fits, tool by tool, with one addition: `GameFeatures::rendering` is off, so only tools that edit without a scene are shown, and
`GameFeatures::sky_only` on, so its renderer is made for the sky.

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

## Step 4: the viewport: the sky done, the rest todo, the large part

The renderer reads Attila's shaders by name. Warhammer III has other files and names, but its shaders are read, and over half of those
the editor uses are there under their source and entry point ([warhammer_3_shaders.md](../re/warhammer_3_shaders.md)); its lighting is in
other units (sun scales of tens of thousands against 1 to 5). The views are to be the other games', drawn with this game's own shaders.
To be planned from captures, as docs/plans/campaign_tilemap_rome2.md.

- The passes are their own (`wce_render::warhammer_3`) behind the other games' `Renderer`: a tool or a panel sees one renderer, and no pass
  of Attila's or Rome 2's changes.
- Done: the sky and the last pass, from the environment's prefab to the screen ([warhammer_3_sky.md](../re/warhammer_3_sky.md)); 63 of
  the release's 87 environments. Attila's and Rome 2's frames are the same bytes before and after.
- Todo: comparing it with a capture of the game (the doc's ASSUMPTIONs), the two other sky shaders, then the ground.
