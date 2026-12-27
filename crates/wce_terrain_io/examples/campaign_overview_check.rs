//! Warhammer III's campaign maps in the packs, as the Terrain tool shows them from above (`wce_terrain_io::warhammer3`): what each holds and
//! how long it takes, every file of `global_props.bin` written back against itself, and how much the placed models raise the ground: the
//! mountains, which lie on it, and the others. Exit 1 on a difference.
//!
//!   WCE_GAME_KEY=warhammer_3 cargo run --release -p wce_terrain_io --example campaign_overview_check -- <game dir> [--vanilla] [map filter]
//!   (WCE_MOD_PACKS: the mods in place of the launcher's, WCE_OVERLAY: loose folders, `;` separated)

use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

use rayon::prelude::*;
use wce_terrain_io::warhammer3::{MAPS, Placed, Relief, Shape, maps, placed_shape, props, region_keys, regions, rewritten};
use wce_vfs::files::Files;
use wce_vfs::{Config, GameProfile, Vfs};

fn check(vfs: &dyn Files, map: &str) -> Result<bool, String> {
    let dir = format!("terrain/campaigns/{map}");
    let start = Instant::now();
    let ms = |since: Instant| since.elapsed().as_millis();
    let dds = vfs.read(&format!("{dir}/full_height_map.dds"))?;
    let mut ground = Relief::read(&dds, u32::MAX)?;
    let span = ground.heights.iter().fold([f32::MAX, f32::MIN], |s, &v| [s[0].min(v), s[1].max(v)]);
    println!("{map}: {} x {}, {:.1} x {:.1} units, heights {span:?}, {} ms", ground.w, ground.h, ground.size[0], ground.size[1], ms(start));

    let before = ground.clone();
    let flooded = vfs.read(&format!("{dir}/tile_mask.dds")).and_then(|b| ground.flood(&b));
    let under = ground.heights.iter().zip(&before.heights).filter(|(a, b)| a != b).count();
    println!("  tile_mask.dds: {}", flooded.map_or_else(|e| e, |()| format!("{under} samples of sea bed above 0")));

    let keys = vfs.read(&format!("campaign_maps/{map}/map_data.esf")).and_then(|b| region_keys(&b));
    println!("  map_data.esf: {} regions", keys.as_ref().map_or_else(Clone::clone, |k| k.len().to_string()));
    for file in vfs.list(&format!("campaign_maps/{map}/"), ".tga") {
        match regions(&vfs.read(&file)?) {
            Ok(r) => {
                // Each key's point is in a region of its own: the picture is the right way up.
                let (size, _) = r.covers(ground.size);
                let cell = |p: &[f32; 2]| r.cells[r.pixel(size, [f64::from(p[0]), size[1] - f64::from(p[1])])];
                let found: HashSet<u16> = keys.iter().flatten().map(|(_, at)| cell(at)).collect();
                println!("  {file}: {} x {}, {} colours, {} with a key", r.w, r.h, r.colours.len(), found.len());
            }
            Err(e) => println!("  {file}: {e}"),
        }
    }

    let start = Instant::now();
    let bytes = vfs.read(&format!("{dir}/global_props.bin"))?;
    let placed = props(&bytes)?;
    let (count, models) = (placed.props.len(), placed.models.len());
    println!("  {count} props of {models} models, {} prefabs, {} bytes, {} ms", placed.prefabs, bytes.len(), ms(start));
    placed.unread.iter().take(5).for_each(|e| println!("    not read: {e} (of {} such files)", placed.unread.len()));
    let mut kinds: BTreeMap<u64, usize> = BTreeMap::new();
    placed.props.iter().for_each(|p| *kinds.entry(p.kinds).or_default() += 1);
    println!("    by kinds of campaign: {}", kinds.iter().map(|(k, n)| format!("{k:b}: {n}")).collect::<Vec<_>>().join(", "));
    let same = rewritten(&bytes)? == bytes;
    println!("  written back: {}", if same { "the same" } else { "DIFFERS" });

    let start = Instant::now();
    let shapes: Vec<Result<Shape, String>> = {
        let models = placed.models.par_iter().zip(placed.detailed());
        models.map(|(m, d)| placed_shape(|p| vfs.read(p), m, d)).collect()
    };
    println!("  models read in {} ms, {} not read", ms(start), shapes.iter().filter(|s| s.is_err()).count());

    // By reason, each with its count and first model: a missing file's reason is its own path, so they are one.
    let mut reasons: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (model, e) in placed.models.iter().zip(&shapes).filter_map(|(m, s)| Some((m, s.as_ref().err()?))) {
        reasons.entry(if vfs.exists(model) { e.as_str() } else { "not in the packs" }).or_default().push(model);
    }

    reasons.iter().for_each(|(e, m)| println!("    {} x {e} ({})", m.len(), m[0]));

    let of = |on_ground: bool| -> Vec<Placed> {
        let props = placed.props.iter().filter(|p| p.on_ground == on_ground);
        props.filter_map(|p| Some(Placed { shape: shapes[p.model as usize].as_ref().ok()?, transform: &p.transform, on_ground })).collect()
    };
    let (mountains, others) = (of(true), of(false));
    for (what, placed) in [("mountains", &mountains), ("other models", &others)] {
        let start = Instant::now();
        let mut raised = ground.clone();
        raised.raise(placed);
        let mut by: Vec<f32> = raised.heights.iter().zip(&ground.heights).map(|(r, g)| r - g).filter(|&d| d > 0.5).collect();
        by.sort_by(f32::total_cmp);
        let at = |share: f64| by.get((by.len() as f64 * share) as usize).copied().unwrap_or(0.0);
        println!(
            "  {} {what} raise {:.1} % of the map by more than 0.5: by {:.2} / {:.2} / {:.2} (50, 90, 99 %), {} ms",
            placed.len(),
            by.len() as f64 / raised.heights.len() as f64 * 100.0,
            at(0.5),
            at(0.9),
            at(0.99),
            ms(start)
        );
    }

    Ok(same)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = Config::new(&a[0], GameProfile::from_env().clone());
    if a.iter().any(|x| x == "--vanilla") {
        cfg.mod_packs = Some(vec![]);
    }

    if let Ok(mods) = std::env::var("WCE_MOD_PACKS") {
        cfg.mod_packs = Some(mods.split(';').map(str::to_owned).collect());
    }

    if let Ok(folders) = std::env::var("WCE_OVERLAY") {
        cfg.overlay_folders = folders.split(';').map(std::path::PathBuf::from).collect();
    }

    let filter = a.iter().skip(1).find(|x| !x.starts_with("--")).cloned().unwrap_or_default();
    let vfs: &dyn Files = &Vfs::mount(&cfg).expect("vfs");
    let mut good = true;
    for map in &maps(&vfs.list(MAPS[0], MAPS[1])) {
        if map.contains(&filter) {
            good &= check(vfs, map).unwrap_or_else(|e| {
                println!("{map}: {e}");
                false
            });
        }
    }

    std::process::exit(i32::from(!good));
}
