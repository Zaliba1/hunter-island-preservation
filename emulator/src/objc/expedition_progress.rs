// SPDX-License-Identifier: MPL-2.0
//! Save-backed overworld visits and repeatable challenge progress.

use super::{expedition_statistics, hunter_battle_ai, id, msg, msg_class, nil};
use crate::abi::GuestFunction;
use crate::expedition_achievements::{cell, movement_cells, KnownVisits, Overworld, Progress, MAP_BADGE, MAP_HEIGHT, PROPERTY};
use crate::frameworks::core_graphics::{CGPoint, CGSize};
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::hunter_statistics::tile_coordinates;
use crate::Environment;
use std::sync::Arc;

const WORLD_ENTER: u32 = 0x13afd1;
const WALK_FINISHED: u32 = 0x13ac0d;
const WORLD_DEALLOC: u32 = 0x139695;
const TILED_WALK: u32 = 0x1382b9;
const WARP: u32 = 0x13b6b9;
const MOVE_UPDATE: u32 = 0x250a9;

#[derive(Default)]
pub(super) struct Tracker {
    map: Option<Arc<Overworld>>,
    known: Option<KnownVisits>,
    world: id,
    marker: id,
    tile_width: f32,
    tile_height: f32,
    previous: Option<u16>,
    walking: bool,
}

pub(super) fn read(env: &mut Environment, save: id) -> Option<Progress> {
    Progress::decode(&property(env, save)?)
}

fn property(env: &mut Environment, save: id) -> Option<std::borrow::Cow<'static, str>> {
    let key = get_static_str(env, PROPERTY);
    let value: id = msg![env; save propertyValueForKey:key];
    if value == nil {
        return Some("{}".into());
    }
    let string = env.objc.get_known_class("NSString", &mut env.mem);
    let is_string: bool = msg![env; value isKindOfClass:string];
    is_string.then(|| to_rust_string(env, value))
}

pub(super) fn write(env: &mut Environment, save: id, progress: &Progress) -> bool {
    let Ok(data) = serde_json::to_string(progress) else { return false };
    set_property(env, save, data);
    true
}

fn set_property(env: &mut Environment, save: id, data: String) {
    env.objc.expedition_tracker.known = None;
    let value = from_rust_string(env, data);
    let key = get_static_str(env, PROPERTY);
    () = msg![env; save setPropertyValue:value forKey:key];
    () = msg![env; value release];
}

pub(super) fn before_call(env: &mut Environment, node: id, imp: GuestFunction) {
    let address = imp.addr_with_thumb_bit();
    if !matches!(address, WORLD_ENTER | WALK_FINISHED | WORLD_DEALLOC | TILED_WALK | WARP) {
        return;
    }
    if address == WORLD_ENTER {
        let regs = *env.cpu.regs();
        let flags = env.cpu.cpsr();
        enter_world(env, node);
        *env.cpu.regs_mut() = regs;
        env.cpu.set_cpsr(flags);
    } else if env.objc.expedition_tracker.world == node {
        match address {
            WALK_FINISHED => {
                let regs = *env.cpu.regs();
                let flags = env.cpu.cpsr();
                env.objc.expedition_tracker.walking = false;
                record_arrival(env, node);
                *env.cpu.regs_mut() = regs;
                env.cpu.set_cpsr(flags);
            }
            WORLD_DEALLOC => {
                env.objc.expedition_tracker.known = None;
                env.objc.expedition_tracker.world = nil;
                env.objc.expedition_tracker.marker = nil;
                env.objc.expedition_tracker.previous = None;
                env.objc.expedition_tracker.walking = false;
            }
            TILED_WALK => env.objc.expedition_tracker.walking = true,
            WARP => env.objc.expedition_tracker.walking = false,
            _ => {}
        }
    }
}

pub(super) fn tracks_move(env: &Environment, action: id, imp: GuestFunction) -> bool {
    let tracker = &env.objc.expedition_tracker;
    imp.addr_with_thumb_bit() == MOVE_UPDATE && tracker.walking && tracker.marker != nil
        && id::from_bits(hunter_battle_ai::ivar(env, action, 8)) == tracker.marker
}

pub(super) fn after_move(env: &mut Environment) {
    let marker = env.objc.expedition_tracker.marker;
    if marker == nil {
        return;
    }
    let position: CGPoint = msg![env; marker position];
    let tracker = &mut env.objc.expedition_tracker;
    let x = position.x / tracker.tile_width;
    let y = position.y / tracker.tile_height;
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let Some(current) = cell(x.floor() as i32, MAP_HEIGHT - 1 - y.floor() as i32) else { return };
    if tracker.previous == Some(current) {
        return;
    }
    let visited = movement_cells(tracker.previous, current);
    tracker.previous = Some(current);
    visit(env, visited);
}

pub(super) fn map(env: &mut Environment) -> Option<Arc<Overworld>> {
    if env.objc.expedition_tracker.map.is_none() {
        let path = env.bundle.bundle_path().join("overworld.tmx");
        let raw = env.fs.read(path).ok()?;
        let map = crate::expansion::overworld_coverage(&raw).ok()?;
        if map.is_empty() {
            return None;
        }
        env.objc.expedition_tracker.map = Some(Arc::new(map));
    }
    env.objc.expedition_tracker.map.clone()
}

fn enter_world(env: &mut Environment, node: id) {
    if !hunter_battle_ai::compatible(env)
        || hunter_battle_ai::class_name(env, node) != Some("TiledWorldNode")
    {
        return;
    }
    let preview: bool = msg![env; node mapForDisplayOnly];
    let world: id = msg![env; node world];
    let name: id = msg![env; world instanceName];
    if preview || name == nil || to_rust_string(env, name) != "Overworld" {
        return;
    }
    if map(env).is_none() {
        return;
    }
    let size: CGSize = msg![env; node tileSize];
    let marker: id = msg![env; node playerMarker];
    if size.width <= 0.0 || size.height <= 0.0 || marker == nil {
        return;
    }
    let tracker = &mut env.objc.expedition_tracker;
    tracker.world = node;
    tracker.known = None;
    tracker.marker = marker;
    tracker.previous = None;
    tracker.tile_width = size.width;
    tracker.tile_height = size.height;
    tracker.walking = false;
    record_arrival(env, node);
}

fn record_arrival(env: &mut Environment, node: id) {
    let poi_node: id = msg![env; node currentPOINode];
    let poi: id = msg![env; poi_node pointOfInterest];
    let name: id = msg![env; poi instanceName];
    if name == nil {
        return;
    }
    let Some((x, y)) = tile_coordinates(&to_rust_string(env, name)) else { return };
    let Some(tile) = cell(i32::from(x), i32::from(y)) else { return };
    env.objc.expedition_tracker.previous = Some(tile);
    visit(env, [tile]);
}

fn visit(env: &mut Environment, visited: impl AsRef<[u16]>) {
    let Some(map) = env.objc.expedition_tracker.map.clone() else { return };
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if save == nil {
        return;
    }
    let visited = visited.as_ref();
    let Some(raw) = property(env, save) else { return };
    let unchanged = env.objc.expedition_tracker.known.as_ref().is_some_and(|known|
        known.covers(&map, save.to_bits(), &raw, visited));
    if env.options.capture_frames && env.options.live_test_taps {
        log!("Expansion overworld diagnostic: cells={visited:?} same_known={unchanged}");
    }
    if unchanged { return; }
    env.objc.expedition_tracker.known = None;
    let Some(mut progress) = Progress::decode(&raw) else { return };
    let before = progress.map_complete;
    let changed = progress.discover(&map, visited.iter().copied());
    let confirmed = if changed {
        let Ok(data) = serde_json::to_string(&progress) else { return };
        set_property(env, save, data.clone());
        // A rejected guest write must not prime the shortcut or award a star.
        if property(env, save).as_deref() != Some(&data) { return; }
        data
    } else { raw.into_owned() };
    let count = progress.tiles.len();
    env.objc.expedition_tracker.known = Some(KnownVisits {
        map, save: save.to_bits(), raw: confirmed, tiles: progress.tiles,
    });
    if !changed { return; }
    if env.options.capture_frames {
        log!("Expansion overworld: visited {}/{} tiles", count, progress.tile_goal);
    }
    if progress.map_complete && !before {
        expedition_statistics::queue_unlocks(env, MAP_BADGE);
        () = msg![env; save safeSaveToFile];
    }
}
