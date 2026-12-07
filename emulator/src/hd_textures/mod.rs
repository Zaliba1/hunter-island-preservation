// SPDX-License-Identifier: MPL-2.0
//! Optional, local Hunter Island artwork cache. Guest sprite geometry
//! and the contents of the imported IPA are unchanged.
mod artwork;
mod model;
use artwork::Artwork;
#[cfg(test)]
mod tests;

use crate::image::Image;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use zip::ZipArchive;

const MAX_SIDE: usize = 2048;
const MAX_PIXELS: usize = 1024 * 1024;
const MAX_MEMBER: u64 = 6 * 1024 * 1024;

#[derive(Clone)]
struct Sprite {
    size: (usize, usize),
    artwork: Artwork,
    index: usize,
    key: String,
    // Opaque points survive the game's straight/premultiplied conversions.
    probes: Vec<(usize, [u8; 3])>,
}

struct Job {
    artwork: Artwork,
    key: String,
    index: usize,
}

// Town backgrounds can each exceed 13 MiB. Keep a small, byte-bounded
// working set per game and release the least recently used uploads first.
const UPLOAD_BUDGET: usize = (if cfg!(target_os = "android") { 16 } else { 40 }) * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Layout {
    size: (usize, usize),
    stride: usize,
    format: u32,
    ty: u32,
    maximum: usize,
}

struct Upload {
    layout: Layout,
    digest: [u8; 32],
    scale: usize,
    pixels: Arc<Vec<u8>>,
    // A temporary image must give way to the worker's finished artwork.
    preview: Option<String>,
}

#[derive(Default)]
struct Uploads {
    recent: VecDeque<Upload>,
    bytes: usize,
}

impl Uploads {
    fn remember(&mut self, item: Upload, budget: usize) {
        let bytes = item.pixels.capacity();
        if bytes > budget {
            return;
        }
        while self.bytes + bytes > budget || self.recent.len() >= 64 {
            self.bytes -= self.recent.pop_front().unwrap().pixels.capacity();
        }
        self.bytes += bytes;
        self.recent.push_back(item);
    }

    fn take(&mut self, layout: Layout, digest: [u8; 32]) -> Option<Upload> {
        let pos = self.recent.iter().rposition(|u| u.layout == layout && u.digest == digest)?;
        let item = self.recent.remove(pos)?;
        self.bytes -= item.pixels.capacity();
        Some(item)
    }
}

pub struct Cache {
    archive: ZipArchive<File>,
    sprites: HashMap<(usize, usize), Vec<Sprite>>,
    directory: PathBuf,
    jobs: Sender<Job>,
    done: Receiver<String>,
    pending: HashSet<String>,
    uploads: Uploads,
}

fn monster(name: &str) -> bool {
    let Some(base) = name.strip_suffix("-hd.png") else {
        return false;
    };
    if [
        "Arborus",
        "Dahag",
        "Esapid",
        "Noah",
        "Rakkengar",
        "Thravezzat",
        "Tiamat",
    ]
    .contains(&base)
    {
        return true;
    }
    let bytes = base.as_bytes();
    bytes.len() > 2
        && !base.starts_with("TournamentNPC")
        && bytes[..bytes.len() - 2].iter().all(u8::is_ascii_alphabetic)
        && bytes[bytes.len() - 2..].iter().all(u8::is_ascii_digit)
}

// Dialogs use either a plain image name or {image, forceSide}. Resolve
// only standalone PNGs from the same app bundle as the dialog table.
fn dialog_portraits(archive: &mut ZipArchive<File>) -> HashSet<String> {
    let tables: Vec<_> = archive
        .file_names()
        .filter(|path| {
            let mut parts = path.split('/');
            parts.next() == Some("Payload")
                && parts.next().is_some_and(|p| p.ends_with(".app"))
                && parts.next() == Some("Chats.plist")
                && parts.next().is_none()
        })
        .map(str::to_owned)
        .collect();
    let mut names = HashSet::new();
    for table in tables {
        let prefix = table.strip_suffix("Chats.plist").unwrap();
        let mut bytes = Vec::new();
        let Ok(member) = archive.by_name(&table) else {
            continue;
        };
        if member.size() > MAX_MEMBER
            || member.take(MAX_MEMBER + 1).read_to_end(&mut bytes).is_err()
            || bytes.len() as u64 > MAX_MEMBER
        {
            continue;
        }
        let Ok(plist::Value::Dictionary(chats)) = plist::Value::from_reader(io::Cursor::new(bytes))
        else {
            continue;
        };
        let mut add = |chat: &plist::Dictionary| {
            let Some(images) = chat.get("images").and_then(plist::Value::as_array) else {
                return;
            };
            for image in images {
                let name = image
                    .as_string()
                    .or_else(|| image.as_dictionary()?.get("image")?.as_string());
                let Some(base) = name.and_then(|n| n.strip_suffix(".png")) else {
                    continue;
                };
                if base != "empty"
                    && !base.is_empty()
                    && base
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                {
                    names.insert(format!("{prefix}{base}-hd.png"));
                }
            }
        };
        // The retail table has both top-level and chapter-scoped conversations.
        for group in chats.values().filter_map(plist::Value::as_dictionary) {
            add(group);
            for chat in group.values().filter_map(plist::Value::as_dictionary) {
                add(chat);
            }
        }
    }
    names
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid texture data")
}

fn image_data(archive: &mut ZipArchive<File>, index: usize) -> io::Result<Vec<u8>> {
    let mut member = archive.by_index(index)?;
    if member.size() > MAX_MEMBER {
        return Err(invalid());
    }
    let mut data = Vec::new();
    member
        .by_ref()
        .take(MAX_MEMBER + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_MEMBER {
        return Err(invalid());
    }
    let (w, h) = artwork::dimensions(&data).ok_or_else(invalid)?;
    let town_sheet = matches!(
        member.name().rsplit('/').next(),
        Some("towntiles-hd.png" | "worldmap-hd.png")
    ) && (w, h) == (1024, 2048);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || (w * h > MAX_PIXELS && !town_sheet) {
        return Err(invalid());
    }
    Ok(data)
}

fn probes(image: &Image) -> Vec<(usize, [u8; 3])> {
    let opaque = image
        .pixels()
        .chunks_exact(4)
        .filter(|p| p[3] == 255)
        .count();
    let step = (opaque / 96).max(1);
    image
        .pixels()
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, p)| p[3] == 255)
        .step_by(step)
        .take(96)
        .map(|(i, p)| (i, [p[0], p[1], p[2]]))
        .collect()
}

fn read_cache(path: &Path, len: usize) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if file.metadata()?.len() > len as u64 + 65536 {
        return Err(invalid());
    }
    let mut data = Vec::new();
    ZlibDecoder::new(file)
        .take((len + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() != len {
        return Err(invalid());
    }
    Ok(data)
}

fn write_cache(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut enc = ZlibEncoder::new(File::create_new(&tmp)?, Compression::fast());
        enc.write_all(data)?;
        enc.finish()?.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

impl Cache {
    pub fn open(ipa: &Path, directory: PathBuf) -> io::Result<Self> {
        let mut archive = ZipArchive::new(File::open(ipa)?)?;
        let mut sprites: HashMap<_, Vec<_>> = HashMap::new();
        let portraits = dialog_portraits(&mut archive);
        for index in 0..archive.len() {
            let entry = archive.by_index(index)?;
            let path = entry.name().to_owned();
            drop(entry);
            let mut parts = path.split('/');
            if parts.next() != Some("Payload") || !parts.next().is_some_and(|p| p.ends_with(".app"))
            {
                continue;
            }
            let Some(name) = parts.next() else { continue };
            if parts.next().is_some() {
                continue;
            }
            let is_atlas = matches!(name, "MonsterPortraits-hd.png" | "HeroWalkFrames-hd.png");
            let kind = match name {
                "Tavern.jpg"
                | "CourtRoom.jpg"
                | "StoneHouse.jpg"
                | "Bazaar.jpg"
                | "Cathedral.jpg"
                | "CommandCenter.jpg"
                | "EngineRoom.jpg"
                | "SandHouse.jpg"
                | "ShopScreen.jpg"
                | "ArenaCombat.jpg"
                | "BeachCombat.jpg"
                | "BridgeCombat.jpg"
                | "CastleCombat.jpg"
                | "CaveCombat.jpg"
                | "DesertCombat.jpg"
                | "DungeonCombat.jpg"
                | "FieldCombat.jpg"
                | "FireCaveCombat.jpg"
                | "ForestCombat.jpg"
                | "HighlandCombat.jpg"
                | "MountainCombat.jpg"
                | "PyramidCombat.jpg"
                | "RoadCombat.jpg"
                | "RuinsCombat.jpg"
                | "SnowCaveCombat.jpg"
                | "SnowFieldCombat.jpg"
                | "SnowForestCombat.jpg"
                | "SnowMountainCombat.jpg"
                | "SpaceShipCombat.jpg"
                | "WallCombat.jpg"
                | "WaterCaveCombat.jpg" => Artwork::Painted,
                "towntiles-hd.png" | "worldmap-hd.png" => Artwork::TownTiles,
                "retreatButton-hd.png"
                | "monstersButton-hd.png"
                | "delayButton-hd.png"
                | "rarityStar-hd.png"
                | "smallRarityStar-hd.png"
                | "largeRarityStar-hd.png" => Artwork::HudSymbol,
                n if monster(n) => Artwork::Monster,
                // Fixed hero portraits include the two AssistantImage variants.
                "male_01-hd.png"
                | "female_01-hd.png"
                | "malefull_01-hd.png"
                | "femalefull_01-hd.png" => Artwork::Portrait,
                n if n
                    .strip_prefix("TournamentNPC")
                    .and_then(|s| s.strip_suffix("-hd.png"))
                    .and_then(|s| s.parse::<u8>().ok())
                    .is_some_and(|i| (1..=24).contains(&i)) =>
                {
                    Artwork::Portrait
                }
                _ if portraits.contains(&path) => Artwork::Portrait,
                _ if is_atlas => Artwork::Portrait, // replaced after validating the local frame table
                _ => continue,
            };
            let Ok(data) = image_data(&mut archive, index) else {
                continue;
            };
            let (w, h) = artwork::dimensions(&data).unwrap();
            let mut digest = Sha256::new();
            digest.update(&data);
            let kind = if is_atlas {
                let Ok(Artwork::Atlas(frames)) = artwork::atlas(&mut archive, &path, w, h) else {
                    continue;
                };
                for rect in frames.iter() {
                    for n in rect {
                        digest.update((*n as u32).to_be_bytes());
                    }
                }
                Artwork::Atlas(frames)
            } else {
                kind
            };
            let key = match kind {
                Artwork::HudSymbol => format!("hud2-v1-{:x}", digest.finalize()),
                Artwork::Monster => format!("{:x}", digest.finalize()),
                Artwork::Portrait | Artwork::Atlas(_) => format!("art2-v2-{:x}", digest.finalize()),
                _ => format!("art2-v1-{:x}", digest.finalize()),
            };
            let Ok(img) = Image::from_bytes(&data) else {
                continue;
            };
            let probes = probes(&img);
            if probes.len() < 16 {
                continue;
            }
            let (w, h) = img.dimensions();
            let size = (w as usize, h as usize);
            let sprite = Sprite {
                size,
                index,
                key,
                artwork: kind,
                probes,
            };
            // Cocos can allocate a power-of-two backing texture for a JPEG.
            let backing = (size.0.next_power_of_two(), size.1.next_power_of_two());
            if backing != size && matches!(sprite.artwork, Artwork::Painted) {
                sprites.entry(backing).or_default().push(sprite.clone());
            }
            sprites.entry(size).or_default().push(sprite);
        }
        fs::create_dir_all(&directory)?;
        if fs::symlink_metadata(&directory)?.file_type().is_symlink() {
            return Err(invalid());
        }
        // Queue each encountered source once, including bursts at scene changes.
        // Only indices and keys wait in memory; the worker decodes one image at a time.
        let mut worker_archive = ZipArchive::new(File::open(ipa)?)?;
        let (jobs, queue) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel();
        let dir = directory.clone();
        std::thread::Builder::new()
            .name("local-hd-textures".into())
            .spawn(move || {
                let mut model = None;
                while let Ok(job) = queue.recv() {
                    let path = dir.join(&job.key);
                    let result = (|| {
                        let bytes = image_data(&mut worker_archive, job.index)?;
                        let image = Image::from_bytes(&bytes).map_err(|_| invalid())?;
                        let (w, h) = image.dimensions();
                        let scale = job.artwork.scale();
                        let hd = job.artwork.render(
                            model.get_or_insert_with(model::Model::load),
                            image.pixels(),
                            w as usize,
                            h as usize,
                        );
                        write_cache(&path, &hd)?;
                        Ok::<_, io::Error>((w, h, scale))
                    })();
                    match result {
                        Ok((w, h, scale)) => {
                            log!(
                                "Local HD texture cached: {w}x{h} -> {}x{}",
                                w as usize * scale,
                                h as usize * scale
                            );
                        }
                        Err(e) => {
                            log!("Local HD texture could not be cached: {e}");
                        }
                    }
                    if finished.send(job.key).is_err() {
                        break;
                    }
                }
            })?;
        log!(
            "Local Real-ESRGAN: indexed {} artwork textures",
            sprites
                .iter()
                .map(|(size, list)| list.iter().filter(|s| s.size == *size).count())
                .sum::<usize>()
        );
        Ok(Self {
            archive,
            sprites,
            directory,
            jobs,
            done,
            pending: HashSet::new(),
            uploads: Uploads::default(),
        })
    }

    pub fn has_size(&self, w: i32, h: i32) -> bool {
        self.sprites.contains_key(&(w as usize, h as usize))
    }

    pub fn replacement(
        &mut self,
        size: (usize, usize),
        raw: &[u8],
        stride: usize,
        format: u32,
        ty: u32,
        maximum: usize,
    ) -> Option<(usize, Arc<Vec<u8>>)> {
        for key in self.done.try_iter() {
            self.pending.remove(&key);
        }
        // Hash all source bytes, including padding. A matching size or a few
        // matching probe pixels alone cannot identify a previously verified upload.
        let layout = Layout { size, stride, format, ty, maximum };
        let mut digest = None;
        if self.uploads.recent.iter().any(|u| u.layout == layout) {
            let hash = Sha256::digest(raw).into();
            digest = Some(hash);
            if let Some(item) = self.uploads.take(layout, hash) {
                let current = item.preview.as_ref().is_none_or(|key| {
                    self.pending.contains(key) && !self.directory.join(key).is_file()
                });
                if current {
                    let result = (item.scale, item.pixels.clone());
                    self.uploads.remember(item, UPLOAD_BUDGET);
                    return Some(result);
                }
            }
        }
        let (scale, data, preview) = self.prepare(layout, raw)?;
        let pixels = Arc::new(data);
        self.uploads.remember(Upload {
            layout,
            digest: digest.unwrap_or_else(|| Sha256::digest(raw).into()),
            scale,
            pixels: pixels.clone(),
            preview,
        }, UPLOAD_BUDGET);
        Some((scale, pixels))
    }

    fn prepare(&mut self, layout: Layout, raw: &[u8]) -> Option<(usize, Vec<u8>, Option<String>)> {
        let Layout { size, stride, format, ty, maximum } = layout;
        let (w, h) = size;
        let candidates = self.sprites.get(&size)?;
        let pixel = |i: usize| -> [u8; 4] {
            let row = (i / w) * stride;
            let x = i % w;
            if ty == 0x8033 {
                let p = row + x * 2;
                let v = u16::from_ne_bytes([raw[p], raw[p + 1]]);
                return [12, 8, 4, 0].map(|s| (((v >> s) & 15) * 17) as u8);
            }
            if ty == 0x8363 {
                let i = row + x * 2;
                let v = u16::from_ne_bytes([raw[i], raw[i + 1]]);
                return [
                    ((v >> 11) * 255 / 31) as u8,
                    (((v >> 5) & 63) * 255 / 63) as u8,
                    ((v & 31) * 255 / 31) as u8,
                    255,
                ];
            }
            if format == 0x1907 {
                let i = row + x * 3;
                return [raw[i], raw[i + 1], raw[i + 2], 255];
            }
            let p = &raw[row + x * 4..][..4];
            if format == 0x80e1 {
                [p[2], p[1], p[0], p[3]]
            } else {
                [p[0], p[1], p[2], p[3]]
            }
        };
        // Samples cheaply reject unrelated UI and atlas uploads. Verify the
        // full silhouette and color before substituting any texture.
        let (sprite, image, top) = candidates.iter().find_map(|s| {
            if w * s.artwork.scale() > maximum || h * s.artwork.scale() > maximum {
                return None;
            }
            let (sw, sh) = s.size;
            let offsets = [0, h - sh];
            for &top in &offsets[..if sh == h { 1 } else { 2 }] {
                let source_pixel = |i: usize| {
                    if sw == w {
                        pixel(top * w + i)
                    } else {
                        pixel((top + i / sw) * w + i % sw)
                    }
                };
                if !s.probes.iter().all(|(i, rgb)| {
                    let p = source_pixel(*i);
                    p[3] >= 240 && (0..3).all(|c| p[c].abs_diff(rgb[c]) <= 17)
                }) {
                    continue;
                }
                let data = image_data(&mut self.archive, s.index).ok()?;
                let img = Image::from_bytes(&data).ok()?;
                if img
                    .pixels()
                    .chunks_exact(4)
                    .enumerate()
                    .all(|(i, original)| {
                        let p = source_pixel(i);
                        original[3].abs_diff(p[3]) <= 17
                            && (0..3).all(|c| {
                                let premult =
                                    ((u16::from(p[c]) * u16::from(p[3]) + 127) / 255) as u8;
                                original[c].abs_diff(p[c]) <= 17
                                    || original[c].abs_diff(premult) <= 17
                            })
                    })
                {
                    return Some((s, img, top));
                }
            }
            None
        })?;
        let scale = sprite.artwork.scale();
        if matches!(sprite.artwork, Artwork::HudSymbol | Artwork::TownTiles) {
            return Some((scale, sprite.artwork.immediate(image.pixels(), w, h)?, None));
        }
        let (sw, sh) = sprite.size;
        let upload = |hd: Vec<u8>| {
            if sprite.size == size {
                return (scale, hd);
            }
            // Keep the guest UVs, edge texels and padding on both cache paths.
            let row_bytes = w * scale * 4;
            let mut out = vec![0; row_bytes * h * scale];
            for y in 0..h {
                let inside = (top..top + sh).contains(&y);
                let start = if inside { sw } else { 0 };
                let row = y * scale * row_bytes;
                for x in start..w {
                    let color = pixel(y * w + x);
                    let dst = row + x * scale * 4;
                    for chunk in out[dst..dst + scale * 4].chunks_exact_mut(4) {
                        chunk.copy_from_slice(&color);
                    }
                }
                for dy in 0..scale {
                    let dst = row + dy * row_bytes;
                    if dy > 0 {
                        out.copy_within(
                            row + start * scale * 4..row + row_bytes,
                            dst + start * scale * 4,
                        );
                    }
                    if inside {
                        let n = sw * scale * 4;
                        let src = ((y - top) * scale + dy) * n;
                        out[dst..dst + n].copy_from_slice(&hd[src..src + n]);
                    }
                }
            }
            (scale, out)
        };
        let path = self.directory.join(&sprite.key);
        if let Ok(bytes) = read_cache(&path, sw * sh * scale * scale * 4) {
            let (scale, pixels) = upload(bytes);
            return Some((scale, pixels, None));
        }
        if !self.pending.contains(&sprite.key) {
            let job = Job {
                artwork: sprite.artwork.clone(),
                key: sprite.key.clone(),
                index: sprite.index,
            };
            if self.jobs.send(job).is_ok() {
                self.pending.insert(sprite.key.clone());
            }
        }
        let (scale, pixels) = upload(sprite.artwork.immediate(image.pixels(), sw, sh)?);
        Some((scale, pixels, Some(sprite.key.clone())))
    }
}
