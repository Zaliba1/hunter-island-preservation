// SPDX-License-Identifier: MPL-2.0
//! Preserve the illustrated overview and composite only changed terrain and story overlays.

use super::{autorelease, id, msg, msg_class, nil};
use crate::expansion::map_layer;
use crate::frameworks::core_graphics::{cg_image, CGPoint, CGRect, CGSize};
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::image::Image;
use crate::Environment;
use quick_xml::{events::{BytesStart, Event}, Reader};

pub(super) const INIT_MAP_POPUP: u32 = 0x1a4abd; // PrecannedBigMapNode initWithWorld:allowTownWarp:
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct TileMap {
    width: usize,
    height: usize,
    offset: [i32; 2],
    atlas: String,
    first_gid: u32,
    tile: [usize; 2],
    margin: usize,
    spacing: usize,
    smart: Vec<u32>,
    layers: Vec<Vec<u32>>,
}

fn attribute(element: &BytesStart<'_>, key: &str) -> Result<Option<String>> {
    Ok(element.try_get_attribute(key)?.map(|attr| attr.unescape_value().map(|value| value.into_owned())).transpose()?)
}

fn number<T: std::str::FromStr>(element: &BytesStart<'_>, key: &str) -> Result<T> {
    attribute(element, key)?.and_then(|value| value.parse().ok()).ok_or_else(|| format!("Invalid TMX attribute {key}").into())
}

impl TileMap {
    fn read(bytes: &[u8]) -> Result<Self> {
        let xml = std::str::from_utf8(bytes)?;
        let mut reader = Reader::from_str(xml);
        let mut result = Self {
            width: 0, height: 0, offset: [0; 2], atlas: String::new(), first_gid: 0,
            tile: [0; 2], margin: 0, spacing: 0, smart: Vec::new(), layers: Vec::new(),
        };
        let mut tile_id = None;
        loop {
            let event = reader.read_event()?;
            let element = match &event {
                Event::Start(element) | Event::Empty(element) => element,
                Event::End(element) if element.name().as_ref() == b"tile" => {
                    tile_id = None;
                    continue;
                }
                Event::Eof => break,
                _ => continue,
            };
            match element.name().as_ref() {
                b"map" => {
                    result.width = number(element, "width")?;
                    result.height = number(element, "height")?;
                    if result.width == 0 || result.height == 0 || result.width > 1024 || result.height > 1024
                        || attribute(element, "orientation")?.as_deref() != Some("orthogonal")
                    {
                        return Err("Unsupported overview map dimensions".into());
                    }
                }
                b"tileset" => {
                    if result.first_gid != 0 {
                        return Err("Expected a single overworld tileset".into());
                    }
                    result.first_gid = number(element, "firstgid")?;
                    result.tile = [number(element, "tilewidth")?, number(element, "tileheight")?];
                    result.margin = number(element, "margin")?;
                    result.spacing = number(element, "spacing")?;
                }
                b"image" => {
                    let source = attribute(element, "source")?.ok_or("Missing overworld atlas")?;
                    result.atlas = source.rsplit('/').next().unwrap().into();
                }
                b"tile" if matches!(event, Event::Start(_)) => tile_id = Some(number::<u32>(element, "id")?),
                b"property" => match attribute(element, "name")?.as_deref() {
                    Some("smart") if attribute(element, "value")?.as_deref() == Some("1") => {
                        result.smart.push(result.first_gid + tile_id.ok_or("Missing smart tile ID")?);
                    }
                    Some("offset") => {
                        let value = attribute(element, "value")?.ok_or("Missing overlay offset")?;
                        let (x, y) = value.trim_matches(['{', '}']).split_once(',').ok_or("Invalid overlay offset")?;
                        result.offset = [x.trim().parse()?, y.trim().parse()?];
                    }
                    _ => {}
                },
                b"layer" if attribute(element, "visible")?.as_deref() != Some("0") => {
                    let name = attribute(element, "name")?.ok_or("Missing layer name")?;
                    let (_, raw) = map_layer(xml, &name, result.width * result.height)?;
                    result.layers.push(raw.chunks_exact(4).map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap())).collect());
                }
                _ => {}
            }
        }
        if result.first_gid == 0 || result.tile.contains(&0) || result.atlas.is_empty() || result.layers.is_empty() {
            return Err("Incomplete overview TMX".into());
        }
        Ok(result)
    }

    fn top_left(&self) -> [i32; 2] {
        // setupOverlays uses a bottom-left position, with a two-tile offset
        // from the POI projection to the bottom edge.
        [self.offset[0], self.offset[1] + 2 - self.height as i32]
    }

    fn resolve_smart(&self, source: &[u32], columns: u32) -> Vec<u32> {
        let mut output = source.to_vec();
        for y in (0..self.height).step_by(2) {
            for x in (0..self.width).step_by(2) {
                let base = source[y * self.width + x];
                if !self.smart.contains(&base) {
                    continue;
                }
                let different = |x: isize, y: isize| {
                    x >= 0 && y >= 0 && x < self.width as isize && y < self.height as isize
                        && ![base, base + 1, base + columns, base + columns + 1]
                            .contains(&source[y as usize * self.width + x as usize])
                };
                for dy in 0..2.min(self.height - y) {
                    for dx in 0..2.min(self.width - x) {
                        let (tx, ty) = ((x + dx) as isize, (y + dy) as isize);
                        let (nx, ny) = (tx + 2 * dx as isize - 1, ty + 2 * dy as isize - 1);
                        let row = match (different(nx, ty), different(tx, ny)) {
                            (true, true) => 10,
                            (true, false) => 8,
                            (false, true) => 6,
                            (false, false) if different(nx, ny) => 4,
                            _ => 2,
                        };
                        output[ty as usize * self.width + tx as usize] = base + dx as u32 + dy as u32 * columns - row * columns;
                    }
                }
            }
        }
        output
    }
}

struct Overview {
    size: [usize; 2],
    grid: [usize; 2],
    pixels: Vec<u8>,
}

impl Overview {
    fn paint(&mut self, map: &TileMap, atlas: &Image, origin: [i32; 2], stock: Option<&TileMap>) -> Result<()> {
        let (aw, ah) = atlas.dimensions();
        let aw = aw as usize;
        let [tw, th] = map.tile;
        let (step_x, step_y) = (tw + map.spacing, th + map.spacing);
        let columns = aw.checked_sub(2 * map.margin).ok_or("Invalid atlas margin")?
            .saturating_add(map.spacing) / step_x;
        if columns == 0 {
            return Err("Empty overworld atlas".into());
        }
        // Compare resolved cells, including adjacent smart tiles whose
        // coastlines change even though their stored GID stays the same.
        let layers: Vec<_> = map.layers.iter()
            .map(|layer| map.resolve_smart(layer, columns as u32)).collect();
        let mut changed = vec![stock.is_none(); map.width * map.height];
        if let Some(base) = stock {
            if (base.width, base.height, base.layers.len(), &base.atlas)
                != (map.width, map.height, layers.len(), &map.atlas) {
                return Err("Incompatible original overview terrain".into());
            }
            for (layer, edited) in base.layers.iter().zip(&layers) {
                let prior = base.resolve_smart(layer, columns as u32);
                for ((flag, before), after) in changed.iter_mut().zip(prior).zip(edited) {
                    *flag |= before != *after;
                }
            }
        }
        let project = |axis: usize, tile: usize, offset: i32| {
            let cell = (tile as i32 + offset).clamp(0, self.grid[axis] as i32) as usize;
            (cell * self.size[axis] + self.grid[axis] / 2) / self.grid[axis]
        };
        let xs: Vec<_> = (0..=map.width).map(|x| project(0, x, origin[0])).collect();
        let ys: Vec<_> = (0..=map.height).map(|y| project(1, y, origin[1])).collect();
        for tiles in layers {
            for (index, value) in tiles.into_iter().enumerate() {
                if !changed[index] { continue; }
                let gid = value & 0x1fff_ffff;
                if gid == 0 {
                    continue;
                }
                let tile = gid.checked_sub(map.first_gid).ok_or("Invalid overworld GID")? as usize;
                let sx = map.margin + tile % columns * step_x;
                let sy = map.margin + tile / columns * step_y;
                if sx + tw > aw || sy + th > ah as usize {
                    return Err("Overworld tile outside atlas".into());
                }
                let (x, y) = (index % map.width, index / map.width);
                let (w, h) = (xs[x + 1] - xs[x], ys[y + 1] - ys[y]);
                for dy in 0..h {
                    for dx in 0..w {
                        let mut u = (2 * dx + 1) * tw / (2 * w);
                        let mut v = (2 * dy + 1) * th / (2 * h);
                        if value & 0x8000_0000 != 0 { u = tw - 1 - u; }
                        if value & 0x4000_0000 != 0 { v = th - 1 - v; }
                        if value & 0x2000_0000 != 0 { (u, v) = (v * tw / th, u * th / tw); }
                        let from = ((sy + v) * aw + sx + u) * 4;
                        let to = ((ys[y] + dy) * self.size[0] + xs[x] + dx) * 4;
                        let source = &atlas.pixels()[from..from + 4];
                        let dest = &mut self.pixels[to..to + 4];
                        let alpha = source[3];
                        // bigmap-hd.jpg uses about 43% of the daylight atlas
                        // brightness. Both image buffers use premultiplied RGBA.
                        if alpha == 0 { continue; }
                        for (over, under) in source[..3].iter().zip(&mut dest[..3]) {
                            let foreground = *over as u16 * 110;
                            let background = *under as u16 * (255 - alpha as u16);
                            *under = ((foreground + background + 127) / 255) as u8;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn draw(read: impl Fn(&str) -> Result<Vec<u8>>, names: &[String], dimensions: [usize; 2]) -> Result<Image> {
    let terrain = TileMap::read(&read("overworld.tmx")?)?;
    let atlas = Image::from_bytes(&read(&terrain.atlas)?)?;
    let stock = TileMap::read(&read("HunterOverviewBase.tmx")?)?;
    // The compass and the shaded terrain are baked into the original JPEG.
    // Always start from the player's file, never from a previous save's map.
    let art = Image::from_bytes(&read("bigmap-hd.jpg")?)?;
    let (width, height) = art.dimensions();
    if [width as usize, height as usize] != dimensions {
        return Err("Unexpected original overview size".into());
    }
    let mut image = Overview {
        size: dimensions, grid: [terrain.width, terrain.height], pixels: art.pixels().to_vec(),
    };
    drop(art);
    image.paint(&terrain, &atlas, [0, 0], Some(&stock))?;
    for name in names {
        let overlay = TileMap::read(&read(&format!("{name}.tmx"))?)?;
        if overlay.atlas != terrain.atlas {
            return Err("Unexpected overworld overlay atlas".into());
        }
        image.paint(&overlay, &atlas, overlay.top_left(), None)?;
    }
    Ok(Image::from_pixel_vec(image.pixels, (dimensions[0] as u32, dimensions[1] as u32)))
}

fn caption(tag: &str, level: u32) -> Option<String> {
    let tag = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    Some(match tag.as_str() {
        "de" => format!("Fanglevel {level}+"),
        "en" => format!("Catch Lv. {level}+"),
        "fr" => format!("Capture niv. {level}+"),
        "es" => format!("Captura Nv. {level}+"),
        "it" => format!("Cattura Liv. {level}+"),
        "ja" => format!("捕獲 Lv.{level}以上"),
        _ => return None,
    })
}

fn add_capture_label(env: &mut Environment, popup: id, level: u32) {
    let languages: id = msg_class![env; NSLocale preferredLanguages];
    let count: u32 = msg![env; languages count];
    let text = (0..count).find_map(|index| {
        let language: id = msg![env; languages objectAtIndex:index];
        caption(&to_rust_string(env, language), level)
    }).unwrap_or_else(|| format!("Catch Lv. {level}+"));
    let director: id = msg_class![env; CCDirector sharedDirector];
    let size: CGSize = msg![env; director winSize];
    let font_size = (size.height * 0.029).round().max(11.0);
    let value = from_rust_string(env, text);
    let value = autorelease(env, value);
    let font = get_static_str(env, "Helvetica");
    let label: id = msg_class![env; CCLabelTTF labelWithString:value fontName:font fontSize:font_size];
    if label == nil { return; }
    let bounds: CGSize = msg![env; label contentSize];
    let margin = (size.height * 0.018).round();
    let w = (bounds.width + font_size).ceil();
    let h = (bounds.height + font_size * 0.45).ceil();
    let color = u32::from_le_bytes([11, 24, 34, 196]);
    let panel: id = msg_class![env; CCLayerColor layerWithColor:color width:w height:h];
    // The map sprite pans, the popup stays anchored to the viewport.
    () = msg![env; panel setPosition:(CGPoint { x: size.width - margin - w, y: margin })];
    () = msg![env; label setPosition:(CGPoint { x: w / 2.0, y: h / 2.0 })];
    () = msg![env; panel addChild:label z:1i32];
    () = msg![env; popup addChild:panel z:10i32];
    if env.options.capture_frames { log!("Hunter map capture floor: {level}"); }
}

pub(super) fn refresh(env: &mut Environment, popup: id, world: id) {
    if popup == nil {
        return;
    }
    let world_name: id = msg![env; world instanceName];
    if world_name == nil || to_rust_string(env, world_name) != "Overworld" {
        return;
    }
    let sprite: id = msg![env; popup map];
    let original: id = msg![env; sprite texture];
    if original == nil {
        return;
    }
    if env.options.hunter_roguelike {
        if let Some(level) = super::hunter_roguelike::visible_capture_floor(env) {
            add_capture_label(env, popup, level);
        }
    }
    if !env.options.zalibas_expansion { return; }
    let size: CGSize = msg![env; original contentSizeInPixels];
    let (width, height) = (size.width, size.height);
    if !(1.0..=4096.0).contains(&width) || !(1.0..=4096.0).contains(&height) {
        return;
    }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let overlays: id = msg![env; save overlaysForWorld:world_name];
    let count: u32 = msg![env; overlays count];
    let mut names = Vec::new();
    for i in 0..count {
        let name: id = msg![env; overlays objectAtIndex:i];
        let name = to_rust_string(env, name);
        if !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')) {
            names.push(name.into_owned());
        }
    }
    let read = |file: &str| env.fs.read(env.bundle.bundle_path().join(file))
        .map_err(|_| format!("Missing {file}").into());
    let image = match draw(read, &names, [width as usize, height as usize]) {
        Ok(image) => image,
        Err(error) => {
            log!("Expansion world map could not be refreshed: {error}");
            return;
        }
    };
    let kind: i32 = msg![env; original resolutionType];
    let rect: CGRect = msg![env; sprite textureRect];
    let image = cg_image::from_image(env, image);
    let texture: id = msg_class![env; CCTexture2D alloc];
    let texture: id = msg![env; texture initWithCGImage:image resolutionType:kind];
    cg_image::CGImageRelease(env, image);
    if texture != nil {
        () = msg![env; sprite setTexture:texture];
        () = msg![env; sprite setTextureRect:rect];
        () = msg![env; texture release];
        if env.options.capture_frames {
            log!("Expansion world map refreshed with overlays {names:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, io::Read, path::Path};

    #[test]
    fn overview_caption_is_a_minimum_in_every_game_language() {
        for tag in ["de-DE", "en_US", "fr", "it", "es", "ja-JP"] {
            let text = caption(tag, 72).unwrap();
            assert!(text.contains("72+") || text.contains("72以上"));
        }
        assert_eq!(caption("de", 1).unwrap(), "Fanglevel 1+");
        assert!(caption("unknown", 1).is_none());
    }

    #[test]
    fn overview_draws_the_mounted_terrain_and_current_story_overlays() -> Result<()> {
        let Some(path) = std::env::var_os("HI_QA_ORIGINAL_IPA") else { return Ok(()) };
        let path = Path::new(&path);
        let expansion = crate::expansion::build(path, true, false, false, false)?;
        let stock = |name: &str| -> Result<Vec<u8>> {
            let mut ipa = zip::ZipArchive::new(File::open(path)?)?;
            let mut bytes = Vec::new();
            ipa.by_name(&format!("Payload/HunterIsland.app/{name}"))?.read_to_end(&mut bytes)?;
            Ok(bytes)
        };
        let mounted = |name: &str| expansion.get(name).cloned().map_or_else(|| stock(name), Ok);
        let original = Image::from_bytes(&stock("bigmap-hd.jpg")?)?;
        let (w, h) = original.dimensions();
        let dimensions = [w as usize, h as usize];
        let base = draw(mounted, &[], dimensions)?;
        let edits = original.pixels().chunks_exact(4).zip(base.pixels().chunks_exact(4))
            .enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| (i % dimensions[0], i / dimensions[0]))
            .collect::<Vec<_>>();
        assert!(!edits.is_empty() && edits.len() < dimensions[0] * dimensions[1] / 100);
        // Includes the entire compass off the southern shore.
        assert!(!edits.iter().any(|(x, y)| (530..770).contains(x) && (1290..1540).contains(y)));

        for (name, position) in [("GreenpathOverlay", [244, 197]), ("CollapsedCastleOverlay", [172, 197])] {
            let map = TileMap::read(&mounted(&format!("{name}.tmx"))?)?;
            assert_eq!(map.top_left(), position);
            let opened = draw(mounted, &[name.into()], dimensions)?;
            let changed: Vec<_> = base.pixels().chunks_exact(4).zip(opened.pixels().chunks_exact(4))
                .enumerate().filter_map(|(i, (a, b))| (a != b).then_some((i % dimensions[0], i / dimensions[0]))).collect();
            assert!(!changed.is_empty());
            let [x, y] = position.map(|x| x as usize);
            let col = |i| (i * dimensions[0] + 150) / 300;
            let row = |i| (i * dimensions[1] + 140) / 280;
            assert!(changed.iter().all(|&(px, py)| (col(x)..col(x + map.width)).contains(&px)
                && (row(y)..row(y + map.height)).contains(&py)));
        }
        Ok(())
    }
}
