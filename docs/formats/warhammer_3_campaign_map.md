# Warhammer III's campaign maps in the packs

What `wce_terrain_io::warhammer3` reads of them, and nothing writes. Checked by `campaign_overview_check` (an example of
`wce_terrain_io`). Map units: x east, y up, z north, from the south-west corner.

| File | What it holds |
| --- | --- |
| `terrain/campaigns/<map>/full_height_map.dds` | the ground's heights |
| `terrain/campaigns/<map>/tile_mask.dds` | what is land, sea or outside the world |
| `terrain/campaigns/<map>/global_props.bin` | the placed models: mountains, rocks, buildings, plants, rivers |
| `terrain/campaigns/<map>/models/river_*.wsmodel` | the rivers' surfaces, placed by `global_props.bin` |
| `campaign_maps/<map>/<campaign>_lookup.tga` | the regions, 2 or 4 pixels a column of hexes |
| `campaign_maps/<map>/<campaign>_lookup_minimap.tga` | the same picture, a quarter as wide; not read |
| `campaign_maps/<map>/map_data.esf` | the regions' keys, the grid's size, what is next to what |

A map's folder can have `pieces/event_*/`, each with the same files for a part of the map that an event changes: they are not maps.

Several campaigns' maps share one terrain: `campaign_maps/` then has a folder that `terrain/campaigns/` does not.

## Scale

A column of hexes is 0.666325 map units wide and a hex 0.769406 high; `HEX_MAP_DATA` of `map_data.esf` has the grid's columns and rows.
The height map has 8 samples a hex both ways, and 4 rows more for the odd columns, which are half a hex further north. A small map's
can be a few columns wider than the regions (240 for 238).

The regions' picture is 2 or 4 pixels a column of hexes. Its pixels are square on some maps (Realm of Chaos, and one built with the
game's tools), and have the proportions of a hex on others (Immortal Empires, the prologue): `Regions::covers` takes what comes nearest
to the map's height. With it, the 226 points of the Realm of Chaos map's keys are on 226 colours, and 541 of the 554 of Immortal
Empires on their own.

Found on a map whose objects are known: the height map's sample under each of 5,400 props is within 0.04 of the prop's own height for
half of them, and 99 % of the props are in the region their file is named after. Another offset, proportion or direction makes both
worse.

The game's own hexes (what its scripts and `map_data.esf` count in) are centred on a slightly wider step: the first column is on the
west edge and the last one on the east edge (`hex_at`).

## `full_height_map.dds`

BC6H, signed or not, one mip, rows from the south. The red channel is the height in map units; the sea is drawn at 0.
`wce_formats::bc6h` decodes it on the CPU.

It does not say what is sea: the ground hidden under the open sea is near 1 on the Realm of Chaos map.

The ground is low hills: the high mountains are models that lie on it.

## `tile_mask.dds`

An uncompressed DDS of a byte a pixel, one mip, rows from the south, 2 pixels a hex both ways:

| Value | On the maps |
| --- | --- |
| 16 | land |
| 32 | sea, and the rivers as wide as a hex |
| 64 | outside the world: around the realms of Chaos, beyond the south of Immortal Empires. ASSUMPTION: nothing is drawn there |
| 0 | thin lines on land, along most of the regions' borders |

Seen by laying the picture over the relief and the regions of three of the game's maps.

## `global_props.bin`

    u32 count
    count x { the file's name, ended by a zero; u32 start, from the end of this list }
    the files, one after the other

Each file is a BMD of version 27 (`bmd_objects.<region>.<n>.bin`, thousands of them), read by rpfm_lib: its props are of version 30,
its particle emitters of version 11, its composite scenes of version 12. A prop's model is a `.rigid_model_v2`, or a `.wsmodel`: an XML
that names one in `<geometry>` and gives its materials. Its vertices are around each block's pivot, as in every rigid model
([tile_ted.md](tile_ted.md)): a mountain drawn without it is half under the ground.

The files place each other as prefabs, without moving them: one places a file for each region's cell, which places one a layer
(`bmd_objects.<region>.<n>.<layer>.bin`), and that one has the props. `campaign_type_mask` of a prefab is the kinds of campaign the
file is in, a bit each; bit 0 is on in all but a few.

A prop with `apply_height_patch` (the mountains) lies on the ground like a sheet: each vertex is its own height above the ground under
it, and the prop's position has a height of about 0. The others' positions are map units from the sea.

The rivers' vertices are of rigid model format 13: position and two UVs as floats, then the normal, the tangent, the bitangent and a
colour, 48 bytes.

## `<campaign>_lookup.tga`

A map's folder can have several: the campaign's is the largest, the others (`elector_counts_small_lookup.tga`) are of a part of the
map. The prologue's is of other regions than its `map_data.esf`: 15 keys on 8 colours.

Type 1 (a colour map, 16 bits a pixel), rows from the north, though the header says from the south. The colours are the `r`, `g`, `b`
of `regions_tables`. A region's key: `THEATRES_AND_REGIONS_FOR_UI` of `map_data.esf` lists the keys, each with a point in its region
(map units from the south-west); the game's text of a key is `regions_onscreen_<key>`.
