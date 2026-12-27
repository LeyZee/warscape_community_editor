> ## Work in progress: Warhammer III's campaign maps
>
> This branch is here to be looked at and talked about, not merged. It adds to the Terrain tool a view from above of a Warhammer III
> campaign map (relief, mountains, rivers, sea, regions), **read only and without textures**, and to the Weather tool a rough preview
> of a lighting on that relief.
>
> ![A campaign map of a mod in the Terrain tool](wip/campaign-map.jpg)
>
> ![The mountains of the same map, closer](wip/campaign-map-mountains.jpg)
>
> *A map of my own in the Terrain tool: its regions, then its mountains, which are models placed on the ground.*
>
> **Since the first version**: the placed mountains stand where they do in the game, the sea is where the map's own files say, the
> regions lie on their land, and the Realm of Chaos map opens in about ten seconds instead of never.
>
> **What is not right yet**
>
> - **It is not the game's picture.** The relief is drawn from the heights and the models' shapes, without the game's shaders,
>   textures or trees. It goes once the editor draws Warhammer III as it draws the other games.
> - **Nothing on the map can be edited or saved.** Moving a placed model is to come after the ground.
> - **The light preview is approximate**, set by eye against one picture of the game.
> - **It needs readers that RPFM does not have yet**: `Cargo.toml` takes them from a branch of a fork, so this one builds as it is.
> - Rome II and Thrones were not tried in the editor with this branch, only by the repository's tests.
>
> **To try it**, build as below, but with every tool, as the Terrain tool is not in the releases: `cargo build --release -p wce_app`.
> Choose Total War: WARHAMMER III at the top right, open the Terrain tool and pick a map in the **Terrain** panel; the preview is the
> **Light preview** window of the Weather tool. What is done and what is next: [docs/plans/warhammer_3.md](docs/plans/warhammer_3.md).

# Warscape Community Editor

**An all-in-one modding editor for Total War games on the Warscape engine.**

With Warscape Community Editor (WCE) you create new content for Total War games: build the battlefields your battles are fought on,
tune the weather and lighting, rework the interface and edit the game's sounds, all in one application. Its 3D view draws everything
with **the game's own shaders**, so what you see in the editor is what you get in the game.

<p align="center">
  <img src="https://github.com/user-attachments/assets/572c01d3-4599-4cb5-8481-e7911767d3ed" alt="The Tile editor with a battle tile open" width="100%">
</p>

## Supported games

- Total War: ATTILA
- Total War Saga: Thrones of Britannia
- Total War: Rome II
- Total War: THREE KINGDOMS, being added editor by editor ([what works](docs/plans/three_kingdoms.md))
- Total War: WARHAMMER III: the weather and lighting files, and the campaign maps seen from above, without the 3D view
  ([what is left](docs/plans/warhammer_3.md))

The editor runs on **Windows** and **Linux**.

## Editors

### Tile editor

Build the battlefields your battles are fought on, from a single field to a whole fortified city:

- Place and arrange buildings, props, trees, effects and lights, with snapping and multi-selection.
- Sculpt and paint the ground with brushes, stamps and images.
- Draw roads, rivers, walls and fences, and generate a city's siege AI in one click.
- Give rivers, lakes and sea coasts their shores: reed beds, stones, beaches, rocky banks and cliffs, fords and waterfalls.
- See your tile among its neighbours on the campaign map, in any of the game's weathers.
- Keep every version of a tile (a city's sizes, its alternatives) in one project.
- Open tiles from the Assembly Kit, or straight from the game.
- Save them for the Assembly Kit, or export them ready for the game or as a mod pack, minimap included.
- **Launch in game**: one click and the game starts straight into a battle on your tile.

### Prefab editor

Build groups of buildings and props once and reuse them in any tile. Change a prefab, and every tile that uses it updates.

### Weather and lighting editor

Edit the game's weather and lighting (sun, sky, clouds, fog, rain and snow, colours) with a live preview on a sample map or on the tile
you are working on, and pick which weather a battle uses.

### UI editor

Open the game's interface layouts, edit them on a canvas or as XML, make skins of your own, and export them back to the game's format
or into a mod pack.

### Audio editor

Browse the game's sounds with their names: search them, see what plays when, and listen to them. Replace sounds with your own WAV or Ogg
files, add variations, and edit the music playlists and the units' voice lines.

### For every editor

- Undo and redo for every edit, and autosave with recovery after a crash.
- Works with the mods you have installed.
- Updates itself (Help > Update Manager).
- Installs the Total War add-on for Blender, to make models of your own (Settings > Folders).
- Teams can share their models, prefabs and vegetation through a git repository (needs git installed).

## Installing

Download the latest version from the [releases page](https://github.com/MrJox/warscape_community_editor/releases):

- **Windows**: unzip `wce-<version>-windows-x64.zip` anywhere and run `wce.exe`.
- **Linux**: `flatpak install --user wce-<version>-linux-x86_64.flatpak`, then start it from the menu or with
  `flatpak run io.github.mrjox.WarscapeCommunityEditor`.

On first run the editor asks for the game's folder (and finds it on its own when it can). The Assembly Kit is optional: with it, you can
open and save the kit's tiles. On Linux, the editor works with the Windows version of the games, installed through Steam's Proton.

## Building from source

**Windows**: you need [Rust](https://rustup.rs) 1.91 or newer, and Visual Studio 2022's C++ build tools with CMake.

```powershell
cargo build --release -p wce_app --no-default-features --features release
```

**Linux**: you need [Rust](https://rustup.rs) 1.91 or newer, a Vulkan driver, CMake 3.24+, Ninja, a C/C++ compiler, git, meson, glslang, autoconf,
automake, libtool, bison, flex, perl, Wine, and the SDL3 and Vulkan headers. On Arch Linux:

```sh
sudo pacman -S cmake ninja meson glslang autoconf automake libtool bison flex perl wine sdl3 vulkan-headers vulkan-icd-loader
cmake -S . -B build -G Ninja
cargo build --release -p wce_app --no-default-features --features release
```

The editor is `target/release/wce` (`wce.exe` on Windows). On Linux, file dialogs need the XDG Desktop Portal (most desktops have it) or zenity.

Contributors: how the editor works is in [docs/editor.md](docs/editor.md), the roadmap in [PLAN.md](PLAN.md), the checks in
[docs/baseline.md](docs/baseline.md), and the project's rules in [AGENTS.md](AGENTS.md).

## Credits

Built on [RPFM](https://github.com/Frodo45127/rpfm) for the game's files, [Dear ImGui](https://github.com/ocornut/imgui) for the
interface and [DXVK](https://github.com/doitsujin/dxvk) on Linux; the full list is in [THIRD_PARTY.md](THIRD_PARTY.md).

Warscape Community Editor is a fan project, not affiliated with or endorsed by Creative Assembly or SEGA. Total War and the games' names
are their trademarks. The editor ships no game content: it reads it from your own installation.

## License

The editor's original code and documentation are licensed under the GNU General Public License version 3 only. See [LICENSE](LICENSE).
Third-party components remain under their own licenses.
