// SPDX-License-Identifier: MPL-2.0
//! Build the optional read-only resource overlay from the player's original IPA.
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{read::{GzDecoder, ZlibDecoder}, write::{GzEncoder, ZlibEncoder}, Compression};
use plist::Value;
use serde::Deserialize;
use serde_json::Value as Json;
use std::{collections::BTreeMap, error::Error, io::{Cursor, Read, Write}, path::Path};

#[path = "roguelike_resources.rs"]
mod roguelike_resources;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Catalog = BTreeMap<String, Value>;
const LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Recipe {
    sources: BTreeMap<String, String>,
    resources: BTreeMap<String, usize>,
    edits: Vec<Edit>,
    cells: BTreeMap<String, Vec<(usize, u32)>>,
    greenpath: BTreeMap<String, Vec<(usize, u32)>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Edit {
    Ref(Vec<Json>),
    Map(BTreeMap<String, usize>, Vec<String>),
    Array(usize, usize, Vec<usize>),
    Value(Json),
}

impl Edit {
    fn apply(&self, before: Option<&Value>, stock: &Catalog, edits: &[Edit]) -> Result<Value> {
        match self {
            Self::Ref(path) => {
                let mut value = stock.get(path[0].as_str().ok_or("invalid resource name")?).ok_or("missing reference")?;
                for key in &path[1..] {
                    value = match key {
                        Json::String(k) => value.as_dictionary().and_then(|d| d.get(k)),
                        Json::Number(n) => n.as_u64().and_then(|i| value.as_array()?.get(i as usize)),
                        _ => None,
                    }.ok_or("missing original resource field")?;
                }
                Ok(value.clone())
            }
            Self::Map(changes, removed) => {
                let mut dict = before.and_then(Value::as_dictionary).cloned().unwrap_or_default();
                for key in removed { dict.remove(key); }
                for (key, edit) in changes {
                    let result = edits[*edit].apply(dict.get(key), stock, edits)?;
                    dict.insert(key.clone(), result);
                }
                Ok(dict.into())
            }
            Self::Array(start, end, items) => {
                let original = before.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
                let removed = original.get(*start..*end).ok_or("invalid array bounds")?;
                let mut result = original[..*start].to_vec();
                for (i, &edit) in items.iter().enumerate() { result.push(edits[edit].apply(removed.get(i), stock, edits)?); }
                result.extend_from_slice(&original[*end..]);
                Ok(Value::Array(result))
            }
            Self::Value(v) => Ok(match v {
                Json::Bool(b) => (*b).into(),
                Json::String(s) => s.clone().into(),
                Json::Number(n) if n.is_i64() => n.as_i64().unwrap().into(),
                Json::Number(n) if n.is_u64() => n.as_u64().unwrap().into(),
                Json::Number(n) => n.as_f64().ok_or("invalid number")?.into(),
                _ => return Err("unsupported literal".into()),
            }),
        }
    }
}

fn read(mut reader: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    (&mut reader).take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT { return Err("oversized expansion resource".into()); }
    Ok(bytes)
}

pub(crate) fn map_layer(map: &str, name: &str, tile_count: usize) -> Result<(std::ops::Range<usize>, Vec<u8>)> {
    let layer = map.find(&format!("<layer name=\"{name}\"")).ok_or("missing map layer")?;
    let data = "<data encoding=\"base64\" compression=\"zlib\">";
    let start = layer + map[layer..].find(data).ok_or("missing layer data")? + data.len();
    let end = start + map[start..].find("</data>").ok_or("invalid map layer")?;
    let encoded: Vec<u8> = map[start..end].bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let compressed = STANDARD.decode(encoded)?;
    let bytes = read(ZlibDecoder::new(&compressed[..]))?;
    if bytes.len() != tile_count * 4 {
        return Err("unsupported map dimensions".into());
    }
    Ok((start..end, bytes))
}

pub(crate) fn overworld_coverage(bytes: &[u8]) -> Result<crate::expedition_achievements::Overworld> {
    use crate::expedition_achievements::{cell, Overworld, MAP_HEIGHT, MAP_WIDTH, MAP_CELLS};
    let map = std::str::from_utf8(bytes)?;
    let (_, roads) = map_layer(map, "connections", MAP_CELLS * 4)?;
    let (_, points) = map_layer(map, "pois", MAP_CELLS * 4)?;
    let mut cells = std::collections::BTreeSet::new();
    let mut stops = std::collections::BTreeSet::new();
    for y in 0..MAP_HEIGHT {
        for x in 0..MAP_WIDTH {
            // The guest reduces each 2x2 graphical block to one pathing cell.
            let offset = ((y * MAP_WIDTH * 4 + x * 2) * 4) as usize;
            if roads[offset..offset+4] != [0; 4] {
                cells.extend(cell(x, y));
            }
            if points[offset..offset+4] != [0; 4] {
                stops.extend(cell(x, y));
            }
        }
    }
    Ok(Overworld::reachable(&cells, &stops))
}

fn patch_map(bytes: Vec<u8>, cells: &BTreeMap<String, Vec<(usize, u32)>>, tile_count: usize) -> Result<Vec<u8>> {
    let mut map = String::from_utf8(bytes)?;
    for (name, updates) in cells {
        let (range, mut bytes) = map_layer(&map, name, tile_count)?;
        for &(i, tile) in updates { bytes.get_mut(4*i..4*i+4).ok_or("invalid cell")?.copy_from_slice(&tile.to_le_bytes()); }
        let mut compressed = ZlibEncoder::new(Vec::new(), Compression::default());
        compressed.write_all(&bytes)?;
        map.replace_range(range, &STANDARD.encode(compressed.finish()?));
    }
    Ok(map.into_bytes())
}

pub(crate) const ROGUELIKE_REGIONS: &str = "HunterRoguelikeRegions.json";

fn region_bonus(area: u32) -> Option<u8> {
    Some(match area {
        1..=18 => 1, 19..=29 => 3, 30..=47 => 5, 48..=58 => 7,
        59..=69 => 9, 70..=88 => 11, 89..=97 => 13,
        _ => return None,
    })
}

fn coords(point: &str) -> Option<(i32, i32)> {
    let (x, y) = point.strip_prefix("over-")?.split_once('x')?;
    let (x, y) = (x.parse::<i32>().ok()?, y.parse::<i32>().ok()?);
    ((0..150).contains(&x) && (0..140).contains(&y)).then_some((x, y))
}

pub(crate) fn roguelike_bonus(regions: &BTreeMap<String, u8>, point: &str) -> Option<u8> {
    if let Some(&bonus) = regions.get(point) { return Some(bonus); }
    let (x, y) = coords(point)?;
    regions.iter().filter_map(|(name, &bonus)| {
        let (px, py) = coords(name)?;
        Some(((px - x).pow(2) + (py - y).pow(2), bonus))
    }).min().map(|(_, bonus)| bonus)
}

fn outdoor_dungeon_file(point: &Value) -> Option<&str> {
    ["arguments", "zoneChange", "arguments", "dungeon", "arguments"].iter()
        .try_fold(point, |value, key| value.as_dictionary()?.get(*key))?.as_string()
}

struct WildPool {
    file: String,
    area: Option<String>,
    point: String,
    field: roguelike_resources::Field,
    stage: String,
    populator: Value,
}

fn add_wild_pools(
    file: &str, area: Option<&str>, name: &str, point: &Value, ordinal: u32,
    references: &mut Catalog, pools: &mut Vec<WildPool>,
    load: &mut impl FnMut(&str) -> Result<Value>,
) -> Result<()> {
    let Some((x, y)) = coords(name) else { return Ok(()) };
    let Some(table) = roguelike_resources::encounter_table(point) else { return Ok(()) };
    for (stage, definition) in table {
        let Some(populator) = roguelike_resources::reference(definition) else { continue };
        let resolved = if let Some(name) = populator.as_string() {
            if !references.contains_key(name) {
                references.insert(name.into(), load(name)?);
            }
            references[name].clone()
        } else {
            populator.clone()
        };
        pools.push(WildPool {
            file: file.into(), area: area.map(str::to_owned), point: name.into(),
            field: roguelike_resources::Field { area: ordinal, x, y },
            stage: stage.clone(), populator: resolved,
        });
    }
    Ok(())
}

fn raise_wild_spawns(
    files: &mut Catalog, standalone: &Catalog, mut load: impl FnMut(&str) -> Result<Value>,
) -> Result<std::collections::BTreeSet<String>> {
    let mut references = Catalog::new();
    let mut pools = Vec::new();
    let mut mapped = BTreeMap::new();
    for (file, areas) in files.iter() {
        for (area, points) in areas.as_dictionary().ok_or("Invalid outdoors catalog")? {
            let Ok(ordinal) = area.trim_start_matches('A').parse::<u32>() else { continue };
            for (name, point) in points.as_dictionary().ok_or("Invalid outdoors area")? {
                if let Some(position) = coords(name) { mapped.insert(position, ordinal); }
                add_wild_pools(file, Some(area), name, point, ordinal, &mut references, &mut pools, &mut load)?;
            }
        }
    }
    for (file, point) in standalone {
        let Some(name) = file.strip_suffix(".plist") else { continue };
        let Some((x, y)) = coords(name) else { continue };
        if mapped.contains_key(&(x, y)) { continue; }
        let Some(ordinal) = mapped.iter().map(|(&(px, py), &ordinal)| {
            ((px - x).pow(2) + (py - y).pow(2), ordinal)
        }).min().map(|(_, ordinal)| ordinal) else { continue };
        add_wild_pools(file, None, name, point, ordinal, &mut references, &mut pools, &mut load)?;
    }

    let mut first = BTreeMap::new();
    for pool in &pools {
        roguelike_resources::remember_first_field(&pool.populator, &pool.field, &mut first);
    }
    let mut changed = std::collections::BTreeSet::new();
    for pool in pools {
        let Some(populator) = roguelike_resources::raised_pool(&pool.populator, &pool.field, &first) else { continue };
        let resource = files.entry(pool.file.clone())
            .or_insert_with(|| standalone[&pool.file].clone());
        let point = match pool.area {
            Some(area) => resource.as_dictionary_mut().and_then(|d| d.get_mut(&area))
                .and_then(Value::as_dictionary_mut).and_then(|d| d.get_mut(&pool.point))
                .ok_or("Missing Roguelike wild encounter field")?,
            None => resource,
        };
        roguelike_resources::replace_populator(point, &pool.stage, populator)
            .ok_or("Missing Roguelike wild encounter table")?;
        changed.insert(pool.file);
    }
    Ok(changed)
}

#[path = "expansion_balance.rs"]
pub(crate) mod balance;

#[path = "expansion_fixes.rs"]
mod repairs;

pub(crate) fn build(ipa: &Path, expansion: bool, codes: bool, roguelike: bool, hardmode: bool) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut overlay = build_campaign(ipa, expansion, codes, roguelike, hardmode)?;
    if expansion {
        repairs::mount(ipa, &mut overlay)?;
    }
    Ok(overlay)
}

fn build_campaign(ipa: &Path, expansion: bool, codes: bool, roguelike: bool, hardmode: bool) -> Result<BTreeMap<String, Vec<u8>>> {
    let encoded = include_bytes!("expansion.json.gz");
    let recipe: Option<Recipe> = if expansion { Some(serde_json::from_reader(GzDecoder::new(&encoded[..]))?) } else { None };
    let text = crate::preservation::checked_save_key(ipa, Some("5b9572690e5dba80c3f6244c2e45d1c50479b46ed91045f6fd036780178e3b08"))?;
    let mut key = [0; 16];
    for (out, digits) in key.iter_mut().zip(text.chunks_exact(2)) {
        *out = u8::from_str_radix(std::str::from_utf8(digits)?, 16)?;
    }
    let crypt = |op, data: &[u8]| crate::libc::crypto::transform_local(op, 1, &key, &[0;16], data)
        .map_err(|_| "invalid encrypted catalog");
    let mut archive = zip::ZipArchive::new(std::fs::File::open(ipa)?)?;
    let prefix = archive.file_names().find(|n| n.starts_with("Payload/") && n.ends_with(".app/overworld.tmx") && n.split('/').count() == 3)
        .ok_or("missing Hunter Island map")?.trim_end_matches("overworld.tmx").to_owned();
    let mut stock = Catalog::new();
    let mut output = BTreeMap::new();
    let decode = |raw: Vec<u8>| -> Result<Value> {
        let plain = if raw.starts_with(b"bplist") || raw.starts_with(b"<?xml") { raw } else {
            read(GzDecoder::new(&crypt(1, &raw)?[..]))?
        };
        Ok(Value::from_reader(Cursor::new(plain))?)
    };
    let encode = |name: &str, result: &Value| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        result.to_writer_binary(&mut bytes)?;
        if name != "Chats.plist" && !name.ends_with(".strings") {
            let mut compressed = GzEncoder::new(Vec::new(), Compression::default());
            compressed.write_all(&bytes)?;
            bytes = crypt(0, &compressed.finish()?)?;
        }
        Ok(bytes)
    };
    if let Some(recipe) = recipe {
        for (name, digest) in &recipe.sources {
            let raw = read(archive.by_name(&format!("{prefix}{name}"))?)?;
            if crate::preservation::hex(&crate::preservation::hash(&raw)) != *digest {
                return Err(format!("Zalibas Expansion requires the original 2.02 resource {name}").into());
            }
            if name == "overworld.tmx" {
                output.insert(name.clone(), patch_map(raw, &recipe.cells, 300*280)?);
                continue;
            }
            if name == "GreenpathOverlay.tmx" {
                output.insert(name.clone(), patch_map(raw, &recipe.greenpath, 8*24)?);
                continue;
            }
            stock.insert(name.clone(), decode(raw)?);
        }
        let mut encounters = balance::Coverage::default();
        for (name, edit) in recipe.resources {
            let mut result = recipe.edits[edit].apply(stock.get(&name), &stock, &recipe.edits)?;
            balance::apply(&mut result, roguelike || hardmode, &mut encounters)?;
            let bytes = encode(&name, &result)?;
            output.insert(name, bytes);
        }
        if !encounters.complete() { return Err("Missing Expedition formation in recipe".into()); }
    }
    let standalone_points: Vec<_> = if roguelike {
        archive.file_names().filter_map(|path| path.strip_prefix(&prefix))
            .filter(|file| file.strip_suffix(".plist").and_then(coords).is_some())
            .map(str::to_owned).collect()
    } else { Vec::new() };
    let mut load = |name: &str, overlay: &BTreeMap<String, Vec<u8>>| -> Result<Value> {
        if let Some(raw) = overlay.get(name) { return decode(raw.clone()); }
        if let Some(value) = stock.get(name) { return Ok(value.clone()); }
        decode(read(archive.by_name(&format!("{prefix}{name}"))?)?)
    };
    if codes {
        let monsters = load("Monsters.plist", &output)?;
        let mut towns = load("Towns.plist", &output)?;
        crate::gravestone::towns(&mut towns, &monsters)?;
        output.insert("Towns.plist".into(), encode("Towns.plist", &towns)?);
        let mut items = load("Items.plist", &output)?;
        crate::gravestone::items(&mut items)?;
        output.insert("Items.plist".into(), encode("Items.plist", &items)?);
        for (locale, hint) in crate::gravestone::PROMPTS {
            let name = format!("{locale}.lproj/Localizable.strings");
            let mut strings = load(&name, &output)?;
            let strings_dict = strings.as_dictionary_mut().ok_or("Invalid localization")?;
            // MonsterJoin and SpiritTotem format the species' localized name
            // through the pickup type's own format string.
            for (original,alias) in [("MonsterJoin","GravestoneJoin"), ("SpiritTotem","GravestoneTotem")] {
                let format = strings_dict.get(&format!("Renderable{original}NameKey"))
                    .ok_or("Missing localized pickup name")?.clone();
                strings_dict.insert(format!("Renderable{alias}NameKey"), format);
            }
            let key = "DI.DIQuestionChatKey";
            let prompt = strings_dict.get(key).and_then(Value::as_string).ok_or("Missing gravestone question")?;
            strings_dict.insert(key.into(), format!("{prompt} {hint}").into());
            output.insert(name.clone(), encode(&name, &strings)?);
        }
    }
    if roguelike {
        let mut items = load("Items.plist", &output)?;
        roguelike_resources::limit_ocarinas(&mut items);
        output.insert("Items.plist".into(), encode("Items.plist", &items)?);

        let combines = load("Combines.plist", &output)?;
        let recipes = combines.as_dictionary().ok_or("Invalid fusion catalog")?;
        let mut settings = load("GameSettings.plist", &output)?;
        let hidden = settings.as_dictionary_mut().and_then(|d| d.get_mut("hiddenRecipes"))
            .and_then(Value::as_array_mut).ok_or("Invalid hidden recipe list")?;
        hidden.retain(|entry| !entry.as_string().is_some_and(|name| recipes.contains_key(name)));
        output.insert("GameSettings.plist".into(), encode("GameSettings.plist", &settings)?);

        // The six outdoor catalogs contain 97 numbered areas. Towns, dungeon
        // entrances and the expansion spurs use the nearest outdoor area.
        let world = load("Overworld.plist", &output)?;
        let files = world.as_dictionary().and_then(|w| w.get("poiFiles"))
            .and_then(Value::as_array).ok_or("Invalid overworld catalog")?;
        let mut regions = BTreeMap::new();
        let mut dungeon_files = Vec::new();
        let mut wild_areas = Catalog::new();
        for file in files.iter().filter_map(Value::as_string).filter(|name| name.starts_with('A')) {
            let areas = load(file, &output)?;
            for (name, area) in areas.as_dictionary().ok_or("Invalid overworld areas")? {
                let Some(bonus) = name.trim_start_matches('A').parse().ok().and_then(region_bonus) else { continue; };
                for (point, definition) in area.as_dictionary().ok_or("Invalid overworld area")?.iter().filter(|(name, _)| name.starts_with("over-")) {
                    regions.insert(point.clone(), bonus);
                    if let Some(file) = outdoor_dungeon_file(definition) {
                        dungeon_files.push((file.to_owned(), bonus));
                    }
                }
            }
            wild_areas.insert(file.into(), areas);
        }
        if regions.values().copied().collect::<std::collections::BTreeSet<_>>().len() != 7 {
            return Err("Missing Roguelike regions".into());
        }
        let cities = load("DungeonAndCity.plist", &output)?;
        let dungeons = cities.as_dictionary().and_then(|d| d.get("Dungeons"))
            .and_then(Value::as_dictionary).ok_or("Invalid dungeon entrances")?;
        for (point, definition) in dungeons {
            if let (Some(file), Some(bonus)) = (outdoor_dungeon_file(definition), roguelike_bonus(&regions, point)) {
                dungeon_files.push((file.to_owned(), bonus));
            }
        }
        for (file, bonus) in dungeon_files {
            if let Some(name) = file.strip_suffix(".plist") {
                regions.insert(name.to_owned(), bonus);
            }
            if let Ok(definition) = load(&file, &output) {
                if let Some(name) = definition.as_dictionary().and_then(|d| d.get("instanceName")).and_then(Value::as_string) {
                    regions.insert(name.to_owned(), bonus);
                }
            }
        }
        let mut standalone = Catalog::new();
        for file in standalone_points {
            let point = load(&file, &output)?;
            if roguelike_resources::encounter_table(&point).is_some() {
                standalone.insert(file, point);
            }
        }
        let changed = raise_wild_spawns(&mut wild_areas, &standalone, |name| load(name, &output))?;
        for file in changed {
            output.insert(file.clone(), encode(&file, &wild_areas[&file])?);
        }
        output.insert(ROGUELIKE_REGIONS.into(), serde_json::to_vec(&regions)?);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_are_exclusive_to_expansion() -> Result<()> {
        let Some(original) = std::env::var_os("HI_QA_ORIGINAL_IPA") else { return Ok(()); };
        let ipa = Path::new(&original);
        for codes in [false, true] {
            for roguelike in [false, true] {
                let base = build(ipa, false, codes, roguelike, false)?;
                assert_eq!(base, build_campaign(ipa, false, codes, roguelike, false)?);
                assert!(!base.contains_key("HunterIsland"));
            }
        }
        let original = build_campaign(ipa, true, true, true, false)?;
        let corrected = build(ipa, true, true, true, false)?;
        for (name, value) in &original {
            if name != "Chats.plist" && !name.ends_with("/Localizable.strings") {
                assert_eq!(&corrected[name], value, "{name} changed");
            }
        }
        let german = Value::from_reader(Cursor::new(&corrected["de.lproj/Localizable.strings"]))?;
        let german = german.as_dictionary().unwrap();
        assert_eq!(german["CapturePopupTitleKey"].as_string(), Some("Fangoptionen"));
        assert!(german.contains_key("Generic.QuestLimitReachedChatKey"));
        assert!(german.contains_key("RenderableGravestoneJoinNameKey"));
        assert_eq!(&corrected["HunterIsland"][0xb469c..0xb46a0], &[0xbc, 0xee, 0x60, 0x0b]);
        let mut archive = zip::ZipArchive::new(std::fs::File::open(ipa)?)?;
        let stock_binary = read(archive.by_name("Payload/HunterIsland.app/HunterIsland")?)?;
        assert_eq!(corrected["HunterIsland"].len(), stock_binary.len());
        assert_eq!(&corrected["HunterIsland"][0x1a2362..0x1a2366], &[0x63, 0xf6, 0x4d, 0xf8]);
        assert_eq!(&corrected["HunterIsland"][0xb5de4..0xb5de6], &[0x2b, 0x46]);
        assert_eq!(&corrected["HunterIsland"][0xb5dfa..0xb5e02], &[0x01, 0x68, 0x99, 0x42, 0xc8, 0xbf, 0x03, 0x60]);
        for (index, (old, new)) in stock_binary.iter().zip(&corrected["HunterIsland"]).enumerate() {
            if old != new {
                assert!(matches!(index, 0xb469c..=0xb469f | 0xa73d6..=0xa73db | 0x5400..=0x5427
                    | 0x5440..=0x5451 | 0x5480..=0x5497 | 0x54a0..=0x54e1
                    | 0xb5d2c..=0xb5d37 | 0xb5d78..=0xb5d7f | 0xb5de4..=0xb5de5 | 0xb5dea..=0xb5deb
                    | 0xb5dfa..=0xb5e1b | 0x12c1a4..=0x12c1a7
                    | 0x1a2362..=0x1a2365 | 3045350..=3045354), "unexpected executable change at {index:#x}");
            }
        }
        Ok(())
    }

    #[test]
    fn packaged_recipe_has_six_languages_and_map_changes() {
        let bytes = include_bytes!("expansion.json.gz");
        let recipe: Recipe = serde_json::from_reader(GzDecoder::new(&bytes[..])).unwrap();
        assert_eq!(recipe.resources.len(), 55);
        assert!(recipe.resources.contains_key("over-88x90.plist"));
        assert!(recipe.resources.contains_key("over-90x90.plist"));
        assert_eq!(recipe.resources.keys().filter(|name| name.ends_with(".strings")).count(), 6);
        assert_eq!(recipe.cells.values().map(Vec::len).sum::<usize>(), 184);
    }

    #[test]
    fn roguelike_builds_all_seven_regions_with_or_without_the_expansion() -> Result<()> {
        let Some(original) = std::env::var_os("HI_QA_ORIGINAL_IPA") else { return Ok(()); };
        let ipa = Path::new(&original);
        let text = crate::preservation::save_key(ipa)?;
        let mut key = [0;16];
        for (byte, pair) in key.iter_mut().zip(text.chunks_exact(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(pair)?, 16)?;
        }
        let decode = |encrypted: &[u8]| -> Result<Value> {
            let compressed = crate::libc::crypto::transform_local(1, 1, &key, &[0;16], encrypted)
                .map_err(|_| "invalid Roguelike resource")?;
            Ok(Value::from_reader(Cursor::new(read(GzDecoder::new(&compressed[..]))?))?)
        };
        for expansion in [false, true] {
            let output = build(ipa, expansion, false, true, false)?;
            let regions: BTreeMap<String, u8> = serde_json::from_slice(&output[ROGUELIKE_REGIONS])?;
            assert!(regions.len() > 900);
            assert_eq!(regions["over-28x105"], 1);
            assert_eq!(regions["over-115x47"], 9);
            assert_eq!(regions["over-26x16"], 11);
            assert_eq!(regions["over-16x49"], 13);
            assert!(output.contains_key("GameSettings.plist"));

            let items = decode(&output["Items.plist"])?;
            let uniques = items.as_dictionary().unwrap()["Gems"].as_dictionary().unwrap()["Uniques"]
                .as_dictionary().unwrap();
            let mut element_values = 0;
            for (name, gem) in uniques {
                if !name.contains("Ocarina") { continue; }
                let Some(stats) = gem.as_dictionary().and_then(|gem| gem.get("stats"))
                    .and_then(Value::as_dictionary) else { continue };
                for (stat, value) in stats {
                    if stat.ends_with("Boost") && value.as_signed_integer().is_some_and(|n| n > 0) {
                        assert!(value.as_signed_integer().unwrap() <= 20, "{name} {stat}");
                        element_values += 1;
                    }
                }
            }
            assert!(element_values >= 35);
            let holy = uniques["HalfCrystalOcarinaHoly"].as_dictionary().unwrap()["stats"].as_dictionary().unwrap();
            assert_eq!(holy["LifeBoost"].as_signed_integer(), Some(20));
            assert_eq!(holy["DeathBoost"].as_signed_integer(), Some(-40));
            assert_eq!(holy["Attack"].as_signed_integer(), Some(15));

            let areas = decode(&output["A1toA18.plist"])?;
            let areas = areas.as_dictionary().unwrap();
            for (area, tile, species) in [
                ("A1", "over-26x107", "Dinoturtle01"), ("A1", "over-26x109", "Icecat01"),
                ("A1", "over-28x105", "Fireboar01"), ("A1", "over-28x107", "Electricgorilla01"),
                ("A8", "over-28x92", "Earthdragon01"), ("A8", "over-30x91", "Firedragon01"),
                ("A8", "over-31x89", "Waterdragon01"), ("A8", "over-32x87", "Winddragon01"),
            ] {
                let tile = &areas[area].as_dictionary().unwrap()[tile];
                let table = roguelike_resources::encounter_table(tile).unwrap();
                let populator = roguelike_resources::reference(&table["1"]).unwrap().as_dictionary().unwrap();
                let args = populator["arguments"].as_dictionary().unwrap();
                let rows = args["types"].as_array().unwrap().iter().map(|row| row.as_dictionary().unwrap());
                let mut total = 0;
                let mut weight = 0;
                for row in rows {
                    let chance = row["chance"].as_unsigned_integer().unwrap();
                    assert!(chance > 0);
                    total += chance;
                    if row["type"].as_string() == Some(species) { weight += chance; }
                }
                assert_eq!((total, weight), (10_000, 500), "{species}");
                let fixed = args["fixedEncounters"].as_array().unwrap()[0].as_dictionary().unwrap();
                assert_eq!(fixed["exactFloor"].as_unsigned_integer(), Some(2_000));
            }
        }
        Ok(())
    }

    #[test]
    fn local_gravestone_codes_follow_book_order_before_and_after_the_riddle() -> Result<()> {
        let Some(path) = std::env::var_os("HI_QA_ORIGINAL_IPA") else { return Ok(()) };
        let ipa = Path::new(&path);
        let text = crate::preservation::save_key(ipa)?;
        let mut key = [0; 16];
        for (byte, pair) in key.iter_mut().zip(text.chunks_exact(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(pair)?,16)?;
        }
        for expansion in [false,true] {
            let overlay = build(ipa,expansion,true,false,false)?;
            let plain = crate::libc::crypto::transform_local(1,1,&key,&[0;16],&overlay["Towns.plist"]).unwrap();
            let towns = Value::from_reader(Cursor::new(read(GzDecoder::new(&plain[..]))?))?;
            let buildings = towns.as_dictionary().unwrap()["over-26x111"].as_dictionary().unwrap()["buildings"].as_array().unwrap();
            let mut states = Vec::new();
            for b in buildings.iter().filter_map(Value::as_dictionary) {
                let Some(args) = b.get("arguments").and_then(Value::as_dictionary) else { continue };
                if args.get("promptEvent").and_then(Value::as_string)!=Some("chat:DI.DIQuestion") { continue; }
                let answers = args["answerEvents"].as_dictionary().unwrap();
                let mut species = std::collections::BTreeSet::new();
                for n in 1..=360 {
                    let event = &answers[&n.to_string()];
                    assert_eq!(event, &answers[&format!("{n:03}")]);
                    let grant = event.as_dictionary().unwrap()["arguments"].as_dictionary().unwrap();
                    assert_eq!(grant["forceNotUnique"].as_boolean(), Some(true));
                    let loot = grant["treasureData"].as_dictionary().unwrap()["items"].as_array().unwrap();
                    let item = loot[0].as_dictionary().unwrap()["data"].as_dictionary().unwrap();
                    assert_eq!(item["type"].as_string(), Some(if n<=353 {crate::gravestone::JOIN} else {crate::gravestone::TOTEM}));
                    let short = item["arguments"].as_dictionary().unwrap()["shortType"].as_string().unwrap();
                    assert!(species.insert(short));
                    assert!(!item["arguments"].as_dictionary().unwrap().contains_key("tier"));
                    for (suffix, tier) in [("E", 0), ("D", 1), ("C", 2), ("B", 3), ("A", 4), ("S", 5)] {
                        let key = format!("{n}{suffix}");
                        if n > 353 {
                            assert!(!answers.contains_key(&key));
                            continue;
                        }
                        let ranked = &answers[&key];
                        assert_eq!(ranked, &answers[&format!("{n:03}{suffix}")]);
                        let mut expected = event.clone();
                        let grant = expected.as_dictionary_mut().unwrap()["arguments"].as_dictionary_mut().unwrap();
                        let loot = grant["treasureData"].as_dictionary_mut().unwrap()["items"].as_array_mut().unwrap();
                        let data = loot[0].as_dictionary_mut().unwrap()["data"].as_dictionary_mut().unwrap();
                        data["arguments"].as_dictionary_mut().unwrap().insert("tier".into(), tier.into());
                        assert_eq!(ranked, &expected, "{key}");
                    }
                    if n==1 {assert_eq!(short,"Electricgorilla01");}
                    if n==360 {assert_eq!(short,"Tiamat");}
                }
                let condition = b["conditions"].as_dictionary().unwrap()["chats"].as_string().unwrap();
                assert_eq!(answers.contains_key("DIQuestionAnswer"),condition.starts_with('!'));
                for invalid in ["0", "361", "000S", "361S", "123X", "123SS", "S123", "123 S"] {
                    assert!(!answers.contains_key(invalid));
                }
                states.push(condition);
            }
            assert_eq!(states, ["!DI.DIRightAnswer","DI.DIRightAnswer"]);
            for (locale,hint) in crate::gravestone::PROMPTS {
                let strings = Value::from_reader(Cursor::new(&overlay[&format!("{locale}.lproj/Localizable.strings")]))?;
                assert!(strings.as_dictionary().unwrap()["DI.DIQuestionChatKey"].as_string().unwrap().contains(hint));
            }
        }
        Ok(())
    }

    #[test]
    fn local_original_matches_authored_expansion() -> Result<()> {
        let Some(original) = std::env::var_os("HI_QA_ORIGINAL_IPA") else { return Ok(()) };
        let reference = std::env::var_os("HI_QA_EXPANSION_IPA").ok_or("missing private QA reference")?;
        let overlay = build_campaign(Path::new(&original), true, false, false, false)?;
        let mut archive = zip::ZipArchive::new(std::fs::File::open(reference)?)?;
        let prefix = archive.file_names().find(|n| n.ends_with(".app/overworld.tmx")).unwrap().trim_end_matches("overworld.tmx").to_owned();
        let text = crate::preservation::save_key(Path::new(&original))?;
        let mut key = [0;16];
        for (out, pair) in key.iter_mut().zip(text.chunks_exact(2)) {
            *out = u8::from_str_radix(std::str::from_utf8(pair)?,16)?;
        }
        for (name, bytes) in overlay {
            let expected = read(archive.by_name(&(prefix.clone()+&name))?)?;
            if name.ends_with(".tmx") {
                // Keep the XML structure, compare the actual tiles after inflating each layer.
                fn contents(raw: Vec<u8>) -> Result<(String, Vec<Vec<u8>>)> {
                    let text = String::from_utf8(raw)?;
                    let tag = "<data encoding=\"base64\" compression=\"zlib\">";
                    let mut xml = String::new();
                    let mut tiles = Vec::new();
                    let mut rest = text.as_str();
                    while let Some(i) = rest.find(tag) {
                        let start = i+tag.len();
                        xml.push_str(&rest[..start]);
                        rest = &rest[start..];
                        let end = rest.find("</data>").ok_or("unterminated layer")?;
                        let encoded: Vec<u8> = rest[..end].bytes().filter(|c|!c.is_ascii_whitespace()).collect();
                        tiles.push(read(ZlibDecoder::new(&STANDARD.decode(encoded)?[..]))?);
                        rest = &rest[end..];
                    }
                    xml.push_str(rest);
                    Ok((xml,tiles))
                }
                assert!(contents(bytes)? == contents(expected)?, "world map mismatch");
            } else {
                let decode = |data: Vec<u8>| -> Result<Value> {
                    let raw = if data.starts_with(b"bplist") {data} else {
                        let plain = crate::libc::crypto::transform_local(1,1,&key,&[0;16],&data).map_err(|_| "invalid reference")?;
                        read(GzDecoder::new(&plain[..]))?
                    };
                    Ok(Value::from_reader(Cursor::new(raw))?)
                };
                let mut authored = decode(expected)?;
                balance::apply(&mut authored, false, &mut balance::Coverage::default())?;
                assert!(decode(bytes)? == authored, "expansion mismatch in {name}");
            }
        }
        Ok(())
    }
}
