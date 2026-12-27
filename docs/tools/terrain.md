# Terrain tool (`wce_terrain_tool`)

Behind the `terrain` feature (on by default, not in releases); the plan, its decisions and what is open are
[plans/terrain_editor.md](../plans/terrain_editor.md). It replaces the Assembly Kit's Terry: a battle or campaign map
(`terrain/battles/<map>`, `terrain/campaigns/<map>`) opens as a `MapDocument`, read on a worker (a kit map is filled as BOB fills it)
and streamed around the camera (`wce_map_view::MapView`). Kit maps of Attila and Thrones of Britannia are edited in their raw form;
Rome 2's maps, which exist only built, are edited in that form. The **Map** panel picks the map and shows it from above (the rings, the
view distance); the **Terrain** panel has the editing sections: the LF brush, cell layers, explicit tiles, placements, Terry entities,
the land LF region as a 16-bit PNG, validation (*Check the map*), Export (*Export built files...*, also File > Export > Built files...,
`terrain_export`) and *Launch in game* (`terrain_launch`, as the Tile tool's). Save writes into the projects folder: a kit map into its
kit layout (`assembly_kit/raw_data/terrain/battles`, `.../campaigns`), a built map its working files. Commands start with `terrain_`
(`help` lists them).

A game without a renderer (Warhammer III) has no document here: the **Terrain** panel lists the campaign maps of its packs, and the
**Campaign map** window shows one from above, read only: the ground with the placed models (its mountains are models) and the rivers on
it, shaded, and the regions with their names. What is under the cursor is said below it. `terrain_overview <map>` reads one,
`terrain_overview_wait` says what it holds, `terrain_overview_show` sets what is shown and `terrain_overview_look` goes to a place. The
files: [formats/warhammer_3_campaign_map.md](../formats/warhammer_3_campaign_map.md).
