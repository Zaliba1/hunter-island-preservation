// SPDX-License-Identifier: MPL-2.0
//! Bridge Hunter Island's native NPC turns to the embedded Hardmode policies.
use super::{id, msg, msg_class, nil, release, ObjC};
use crate::abi::GuestFunction;
use crate::frameworks::foundation::ns_string;
use crate::libc::stdlib::arc4random;
use crate::mem::Ptr;
use crate::Environment;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::{Cursor, Read};
use std::ptr::NonNull;
use std::sync::{mpsc, Arc};

// JS_Eval reads a final NUL at input[length].
const SCRIPT: &str = concat!(include_str!("../hunter_ai_model.js"), "\0");
const INFINITE_DURATION: i32 = i32::MAX;
const CATALOG_LIMIT: u64 = 16 * 1024 * 1024;
const SCENE_WITH_ENCOUNTER: u32 = 0x16d511;
const BATTLE_START: u32 = 0x82a01;
const TURN_COMPLETE: u32 = 0xb827d;

extern "C" {
    fn hunter_ai_new(script: *const c_char, length: usize) -> *mut c_void;
    fn hunter_ai_call(
        runtime: *mut c_void, method: *const c_char, json: *const c_char, length: usize,
        ok: *mut c_int,
    ) -> *const c_char;
    fn hunter_ai_free_text(runtime: *mut c_void, text: *const c_char);
    fn hunter_ai_free(runtime: *mut c_void);
}

struct Runtime(NonNull<c_void>);

impl Runtime {
    fn new() -> Result<Self, String> {
        NonNull::new(unsafe { hunter_ai_new(SCRIPT.as_ptr().cast(), SCRIPT.len() - 1) })
            .map(Self)
            .ok_or_else(|| "could not load the embedded policy".into())
    }

    fn call(&self, method: &CStr, input: &str) -> Result<String, String> {
        let runtime = self.0.as_ptr();
        let mut ok = 0;
        let reply = unsafe {
            hunter_ai_call(runtime, method.as_ptr(), input.as_ptr().cast(), input.len(), &mut ok)
        };
        if reply.is_null() {
            return Err("the policy returned no result".into());
        }
        let text = unsafe { CStr::from_ptr(reply) }.to_string_lossy().into_owned();
        unsafe { hunter_ai_free_text(runtime, reply) };
        if ok == 0 { Err(text) } else { Ok(text) }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { hunter_ai_free(self.0.as_ptr()) };
    }
}

struct Request {
    method: &'static CStr,
    input: Arc<String>,
    reply: mpsc::Sender<Result<String, String>>,
}

// The worker owns QuickJS for its whole lifetime. Only owned resource bytes
// and turn descriptions cross threads. The game still validates and queues
// the result synchronously, before any other guest code can change the turn.
enum Engine {
    Local(Runtime),
    Worker(mpsc::SyncSender<Request>),
}

impl Engine {
    fn start(load: impl FnOnce() -> Result<Runtime, String> + Send + 'static) -> std::io::Result<Self> {
        let (send, receive) = mpsc::sync_channel::<Request>(1);
        std::thread::Builder::new().name("hunter-battle-ai".into()).spawn(move || {
            let runtime = load();
            // Dropping the environment disconnects the channel and frees the
            // context on the same thread that created it.
            for request in receive {
                let result = runtime.as_ref().map_err(Clone::clone)
                    .and_then(|runtime| runtime.call(request.method, &request.input));
                if request.reply.send(result).is_err() { break; }
            }
        })?;
        Ok(Self::Worker(send))
    }

    fn call(&self, method: &'static CStr, input: &Arc<String>) -> Result<String, String> {
        match self {
            Self::Local(runtime) => runtime.call(method, input),
            Self::Worker(worker) => {
                let (reply, result) = mpsc::channel();
                worker.send(Request { method, input: Arc::clone(input), reply })
                    .map_err(|_| "battle AI worker stopped".to_owned())?;
                result.recv().map_err(|_| "battle AI worker stopped".to_owned())?
            }
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    compatible: Option<bool>,
    policy: Option<Result<Engine, String>>,
    fallback_logged: bool,
    waits: WaitChain,
}

#[derive(Default)]
struct WaitChain {
    count: u32,
    sides: u8,
}

impl WaitChain {
    fn count(&self) -> u32 {
        if self.sides == 0b11 { self.count } else { 0 }
    }

    fn record(&mut self, delay_side: Option<u8>) {
        if let Some(side) = delay_side {
            self.count = self.count.saturating_add(1);
            self.sides |= 1 << side;
        } else {
            *self = Self::default();
        }
    }
}

pub(super) fn observe_turn(env: &mut Environment, living: id, imp: GuestFunction) {
    match imp.addr_with_thumb_bit() {
        SCENE_WITH_ENCOUNTER | BATTLE_START | TURN_COMPLETE if !compatible(env) => (),
        SCENE_WITH_ENCOUNTER | BATTLE_START => {
            if imp.addr_with_thumb_bit() == BATTLE_START {
                env.objc.hunter_battle_ai.waits = WaitChain::default();
            }
            // Start while the scene is being built. Some encounters reach
            // battle start directly and can immediately give the enemy a turn.
            // If spawning fails, the first turn still has the local path.
            if env.objc.hunter_battle_ai.policy.is_none() {
                if let Ok(resources) = read_resources(env) {
                    if let Ok(worker) = Engine::start(move || load_policy(resources)) {
                        env.objc.hunter_battle_ai.policy = Some(Ok(worker));
                    }
                }
            }
        }
        TURN_COMPLETE => {
            let regs = *env.cpu.regs();
            let flags = env.cpu.cpsr();
            let ability: id = msg![env; living queuedAbility];
            let name: id = msg![env; ability fullName];
            let delay_side = if name != nil && ns_string::to_rust_string(env, name) == "Utility.Delay" {
                let battle: id = msg_class![env; Battle sharedInstance];
                let team: id = msg![env; battle teamForLiving:living];
                let side: u8 = msg![env; team teamNumber];
                (team != nil && side < 2).then_some(side)
            } else {
                None
            };
            env.objc.hunter_battle_ai.waits.record(delay_side);
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
        }
        _ => (),
    }
}

fn bytes(env: &Environment, address: u32, length: u32) -> Option<&[u8]> {
    env.mem.get_bytes_fallible(Ptr::from_bits(address), length)
}

fn word(env: &Environment, address: u32) -> Option<u32> {
    Some(u32::from_le_bytes(bytes(env, address, 4)?.try_into().ok()?))
}

pub(super) fn ivar(env: &Environment, object: id, offset: u32) -> u32 {
    word(env, object.to_bits() + offset).unwrap_or(0)
}

pub(super) fn compatible(env: &mut Environment) -> bool {
    if let Some(result) = env.objc.hunter_battle_ai.compatible {
        return result;
    }
    let result = env.bundle.bundle_identifier() == "pockettrend.hunterisland"
        && env.bundle.bundle_version() == "2.02"
        && ([0x81240, 0x85974, 0x86544, 0xb5c04, 0xa0c40]
            .into_iter()
            .try_fold(Vec::new(), |mut code, addr| {
                code.extend_from_slice(bytes(env, addr, 32)?);
                Some(code)
            }))
            .is_some_and(|code| crate::preservation::hash(&code) == [
                0x2a, 0x84, 0x96, 0xaf, 0x0e, 0x44, 0x2b, 0x00,
                0x58, 0xa0, 0x70, 0x03, 0xb0, 0x8d, 0x16, 0x0d,
                0x13, 0x68, 0x9d, 0xd1, 0x73, 0x97, 0xce, 0xc1,
                0xe9, 0xda, 0xdb, 0x92, 0xb2, 0x48, 0xe6, 0x71,
            ]);
    env.objc.hunter_battle_ai.compatible = Some(result);
    result
}

fn resource_key(env: &Environment) -> Option<[u8; 16]> {
    // These are the eight CFString fragments used by the original resource loaders.
    let mut hex = Vec::new();
    for address in [
        0xbcf44 + 0x30c4a0, 0xb49c0 + 0x314674, 0xb9a34 + 0x30f7c0, 0xb18e0 + 0x3174d4,
        0x9e4dc + 0x3297c8, 0xadfc8 + 0x31aa4c, 0xac5e8 + 0x31c3cc, 0xa5ca8 + 0x32278c,
    ] {
        let length = word(env, address + 12)?;
        if word(env, address + 4)? != 0x7c8 || !(1..=16).contains(&length) {
            return None;
        }
        hex.extend_from_slice(bytes(env, word(env, address + 8)?, length)?);
    }
    let mut key = [0; 16];
    if hex.len() != 32 {
        return None;
    }
    for (byte, pair) in key.iter_mut().zip(hex.chunks_exact(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

struct Resources {
    key: Option<[u8; 16]>,
    files: Vec<(&'static str, Vec<u8>)>,
}

fn read_resources(env: &Environment) -> Result<Resources, String> {
    let mut files = Vec::new();
    for name in ["Monsters", "Jobs", "Abilities", "AbilityComponents", "Buffs", "BuffComponents", "GameSettings"] {
        let path = env.bundle.bundle_path().join(&format!("{name}.plist"));
        let raw = env.fs.read(path).map_err(|_| format!("could not read {name}"))?;
        files.push((name, raw));
    }
    Ok(Resources { key: resource_key(env), files })
}

fn load_policy(Resources { key, files }: Resources) -> Result<Runtime, String> {
    let mut catalog = Map::new();
    for (name, raw) in files {
        let plist = match plist::Value::from_reader(Cursor::new(&raw)) {
            Ok(plist) => plist,
            Err(_) => {
                let key = key.ok_or("could not read the game resource metadata")?;
                let decoded = crate::libc::crypto::aes_transform(1, 1, &key, &[0; 16], &raw)
                    .map_err(|_| format!("could not open {name}"))?;
                let mut xml = Vec::new();
                flate2::read::GzDecoder::new(decoded.as_slice()).take(CATALOG_LIMIT + 1)
                    .read_to_end(&mut xml).map_err(|_| format!("could not decompress {name}"))?;
                if xml.len() as u64 > CATALOG_LIMIT {
                    return Err(format!("resource exceeds its limit: {name}"));
                }
                plist::Value::from_reader(Cursor::new(xml)).map_err(|err| format!("{name}: {err}"))?
            }
        };
        catalog.insert(name.into(), serde_json::to_value(plist).map_err(|err| err.to_string())?);
    }
    let policy = Runtime::new()?;
    policy.call(CStr::from_bytes_with_nul(b"hunterAiLoad\0").unwrap(), &Value::Object(catalog).to_string())?;
    Ok(policy)
}

pub(super) fn class_name(env: &Environment, object: id) -> Option<&str> {
    (object != nil).then(|| env.objc.try_get_class_name(ObjC::read_isa(object, &env.mem))).flatten()
}

pub(super) fn scripted_encounter(env: &mut Environment, battle: id, encounter: id) -> bool {
    match class_name(env, encounter) {
        Some("ArenaEncounter" | "TownEncounter" | "TournamentEncounter") => return true,
        None | Some("MultiplayerEncounter") => return false,
        _ => {}
    }
    let fixed: bool = msg![env; encounter fixedEncounter];
    let quest: id = msg![env; battle questKey];
    let unique: id = msg![env; battle uniqueKey];
    let reward: id = msg![env; battle battleRewardKey];
    let events = id::from_bits(ivar(env, encounter, 28));
    let timed_events: u32 = msg![env; events count];
    fixed || quest != nil || unique != nil || reward != nil || timed_events != 0
        || [12, 16, 20, 24, 32, 36, 40].into_iter().any(|offset| ivar(env, encounter, offset) != 0)
}

fn list(env: &mut Environment, array: id, limit: u32) -> Option<Vec<id>> {
    let count: u32 = msg![env; array count];
    if count > limit {
        return None;
    }
    Some((0..count).map(|index| msg![env; array objectAtIndex:index]).collect())
}

fn unique_id(env: &mut Environment, member: id) -> u32 {
    msg![env; member uniqueID]
}

fn timed_effects(env: &mut Environment, member: id, state: &mut Value) {
    let buff_list: id = msg![env; member buffs];
    let mut haste = Vec::new();
    let mut guard = Vec::new();
    let mut sleep = Vec::new();
    let mut poison = Vec::new();
    let mut stun = Vec::new();
    let mut barrier = Vec::new();
    let mut haste_seen = 0.0;
    for buff in list(env, buff_list, 128).unwrap_or_default() {
        let timed: bool = msg![env; buff hasDuration];
        let until: i32 = if timed { msg![env; buff durationLeft] } else { INFINITE_DURATION };
        if until <= 0 { continue; }
        let name: id = msg![env; buff stackName];
        let name = if name == nil { String::new() } else { ns_string::to_rust_string(env, name).into_owned() };
        let modifier: f32 = msg![env; buff calculateHaste];
        haste_seen += modifier;
        if modifier != 0.0 { haste.push(json!({ "until": until, "modifier": modifier })); }
        let priority: i32 = msg![env; buff targetPriorityAdjustment];
        if priority != 0 { guard.push(json!({ "until": until, "priority": priority })); }
        if name.to_ascii_lowercase().contains("sleep") { sleep.push(json!({ "until": until })); }
        let component_list: id = msg![env; buff components];
        let mut reductions = Vec::new();
        let mut charges = None;
        for component in list(env, component_list, 64).unwrap_or_default() {
            match class_name(env, component) {
                Some("DamageOverTimeBuffComponent") => {
                    let rate = f32::from_bits(ivar(env, component, 72));
                    let carry = f32::from_bits(ivar(env, component, 76));
                    if rate.is_finite() && rate > 0.0 && carry.is_finite() {
                        poison.push(json!({ "until": until, "rate": rate, "carry": carry,
                            "sourceId": state["id"], "nativeHp": true }));
                    }
                }
                Some("BlockDeathBuffComponent") => {
                    let previous = state["blockDeathUntil"].as_i64().unwrap_or_default();
                    state["blockDeathUntil"] = json!(previous.max(i64::from(until)));
                }
                Some("StunProcBuffComponent") => {
                    stun.push(json!(ivar(env, component, 68)));
                }
                Some("PreventDamageBuffComponent") => {
                    let flat = ivar(env, component, 68);
                    let reduction = f32::from_bits(ivar(env, component, 72));
                    let elements = ["Life", "Death", "Water", "Fire", "Earth", "Air", "Arcane"];
                    let flags = bytes(env, component.to_bits() + 76, elements.len() as u32).unwrap_or_default();
                    let elements: Vec<_> = elements.into_iter().zip(flags).filter_map(|(name, &set)| (set != 0).then_some(name)).collect();
                    if reduction.is_finite() && (0.0..=1.0).contains(&reduction) {
                        reductions.push(json!({ "name": name, "flatReduction": flat,
                            "percentReduction": reduction, "allowedElements": elements }));
                    }
                }
                Some("RemoveOnHurtBuffComponent") => charges = Some(ivar(env, component, 68)),
                _ => {}
            }
        }
        barrier.extend(reductions.into_iter().map(|mut reduction| {
            reduction["remainingHits"] = json!(charges.unwrap_or(u32::MAX));
            reduction
        }));
    }
    let native_haste: f32 = msg![env; member calculateHaste];
    if native_haste.is_finite() && (native_haste - haste_seen).abs() > f32::EPSILON {
        haste.push(json!({ "until": INFINITE_DURATION, "modifier": native_haste - haste_seen }));
    }
    for (key, effects) in [
        ("hasteEffects", haste), ("guardEffects", guard), ("sleepEffects", sleep),
        ("poisonEffects", poison), ("stunGifts", stun), ("buffs", barrier),
    ] {
        if !effects.is_empty() { state[key] = Value::Array(effects); }
    }
}

fn member(env: &mut Environment, battle: id, living: id, active: bool) -> Option<Value> {
    let species = super::hunter_history::monster_species(env, living)?;
    let hp: i32 = msg![env; living hp];
    let level: i32 = msg![env; living level];
    let kills: i32 = msg![env; living killsMade];
    let elapsed: i32 = msg![env; living timeInCombat];
    let wait: i32 = if active { msg![env; battle timeDelayForLiving:living] } else { 0 };
    let mut stats = Map::new();
    for (index, key) in ["MaxHP", "Attack", "Magic", "Speed", "Defense", "Resist"].into_iter().enumerate() {
        let stat: i32 = msg![env; living valueForCachedStat:(index as i32)];
        stats.insert(key.into(), json!(stat));
    }
    let mut state = json!({
        "id": unique_id(env, living).to_string(), "monsterId": species, "hp": hp.max(0),
        "level": level, "kills": kills, "enteredAt": -elapsed.max(0), "wait": wait.max(0),
    });
    state["stats"] = Value::Object(stats);
    if active {
        timed_effects(env, living, &mut state);
    }
    Some(state)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Policy {
    V6,
}

fn select_policy(additional_arena: bool, roguelike: bool, scripted_hardmode: bool) -> Option<Policy> {
    if additional_arena || roguelike || scripted_hardmode { Some(Policy::V6) }
    else { None }
}

// Serialize borrowed members directly. Building nested json! values used to
// copy every member into a team, then copy both teams into the turn again.
// Field order matches the sorted JSON object that the policy received before.
#[derive(Serialize)]
struct TurnTeam {
    active: Vec<Value>,
    dead: u32,
    reserve: Vec<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TurnSnapshot {
    actor_id: String,
    allow_retreat: bool,
    idle_waits: u32,
    order: Vec<String>,
    roguelike: bool,
    slots: Vec<i32>,
    teams: Vec<TurnTeam>,
    version: String,
}

impl TurnSnapshot {
    fn payload(&self) -> Result<Arc<String>, String> {
        serde_json::to_string(self).map(Arc::new).map_err(|error| error.to_string())
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Move {
    Ability { slot: i32, target_ids: Vec<String>, #[serde(default)] last_attack: bool },
    Delay,
}

fn usable_abilities(env: &mut Environment, actor: id) -> Option<std::collections::BTreeMap<i32, id>> {
    let usable = env.objc.get_known_class("UsableAbility", &mut env.mem);
    let ability_list: id = msg![env; actor abilities];
    let mut abilities = std::collections::BTreeMap::new();
    for ability in list(env, ability_list, 64)? {
        let valid: bool = msg![env; ability isKindOfClass:usable];
        if valid {
            let slot: i32 = msg![env; ability slot];
            if slot > 0 { abilities.insert(slot, ability); }
        }
    }
    Some(abilities)
}

fn queue_delay(env: &mut Environment, actor: id, battle: id) -> bool {
    let ability: id = msg_class![env; MonsterTurnPanel buildDelayAbilityForMonster:actor];
    if ability == nil { return false; }
    () = msg![env; actor queAbility:ability withArguments:nil abilityPeformEnvironment:battle];
    true
}

// Keep Roguelike on the native V6 path even when a combatant or effect is not
// in the model. Ask the game about legality before using an offensive move.
fn v6_legal_fallback(env: &mut Environment, ai: id, actor: id, battle: id) -> bool {
    let opponent: id = msg![env; battle enemyTeamForLiving:actor];
    let active: id = msg![env; opponent targetableMembers];
    let targets = list(env, active, 8).unwrap_or_default();
    let mut attacks = Vec::new();
    for (slot, ability) in usable_abilities(env, actor).unwrap_or_default() {
        let picker: id = msg![env; ability targetPickerData];
        let risky: bool = msg![env; picker randomAll];
        let self_only: bool = msg![env; picker selfOnly];
        let friends: i32 = msg![env; picker friendlyTargetsNeeded];
        let required: i32 = msg![env; picker enemyTargetsNeeded];
        let all: bool = msg![env; picker allEnemies];
        if risky || self_only || friends > 0 || (!all && required < 1) { continue; }
        let count = if all { targets.len() } else { (required as usize).min(targets.len()) };
        if count > 0 { attacks.push((std::cmp::Reverse(count), slot, ability)); }
    }
    attacks.sort_by_key(|&(count, slot, _)| (count, slot));
    for (std::cmp::Reverse(count), slot, ability) in attacks {
        for mask in 1u32..1u32 << targets.len() {
            if mask.count_ones() as usize != count { continue; }
            let selected: Vec<_> = targets.iter().enumerate()
                .filter_map(|(index, &target)| ((mask >> index) & 1 != 0).then_some((0, target))).collect();
            if use_ability(env, ai, actor, battle, ability, &selected) {
                if env.options.capture_frames { log!("Hardmode V6 legal fallback: slot {slot}"); }
                return true;
            }
        }
    }
    let delayed = queue_delay(env, actor, battle);
    if delayed && env.options.capture_frames { log!("Hardmode V6 legal fallback: delay"); }
    delayed
}

fn take_turn(env: &mut Environment, ai: id, actor: id, battle: id, policy: Policy) -> Result<bool, String> {
    if env.objc.hunter_battle_ai.policy.is_none() {
        let policy = read_resources(env).and_then(load_policy).map(Engine::Local);
        env.objc.hunter_battle_ai.policy = Some(policy);
    }
    let teams: id = msg![env; battle teams];
    let teams = list(env, teams, 2).filter(|teams| teams.len() == 2).ok_or("unexpected teams")?;
    let mut snapshot_teams = Vec::with_capacity(2);
    let mut targets = std::collections::HashMap::new();
    let actor_id = unique_id(env, actor).to_string();
    let mut order = Vec::new();
    // Only borrow native ability pointers for this exact actor and turn.
    // The guest still validates all targets immediately before queueing.
    let mut actor_slots = None;
    for (side, team) in teams.into_iter().enumerate() {
        let active: id = msg![env; team targetableMembers];
        let reserve: id = msg![env; team replacements];
        let dead: id = msg![env; team deadMembers];
        let mut active_states = Vec::new();
        for living in list(env, active, 4).ok_or("unexpected active party")? {
            let mut state = member(env, battle, living, true).ok_or("unsupported active combatant")?;
            if env.options.hunter_roguelike {
                if let Some(abilities) = usable_abilities(env, living) {
                    state["nativeSlots"] = json!(abilities.keys().collect::<Vec<_>>());
                    if living == actor { actor_slots = Some(abilities); }
                }
            }
            if state["hp"].as_i64() == Some(0) { continue; }
            let key = state["id"].as_str().unwrap().to_owned();
            order.push((state["wait"].as_i64().unwrap(), key != actor_id, key.clone()));
            targets.insert(key, (side, living));
            active_states.push(state);
        }
        let reserve_states: Option<Vec<_>> = list(env, reserve, 150).ok_or("unexpected reserve")?
            .into_iter().map(|living| member(env, battle, living, false)).collect();
        let dead_count: u32 = msg![env; dead count];
        snapshot_teams.push(TurnTeam {
            active: active_states,
            dead: dead_count.min(150),
            reserve: reserve_states.ok_or("unsupported reserve combatant")?,
        });
    }
    // Use the native queue as the tie-breaker, then move the actual active actor to the front.
    let queue: id = msg![env; battle queOrder];
    let queue_index: std::collections::HashMap<_, _> = list(env, queue, 32).unwrap_or_default()
        .into_iter().enumerate().map(|(index, living)| (living.to_bits(), index)).collect();
    order.sort_by_key(|(wait, other, key)| (*other, *wait, queue_index.get(&targets[key].1.to_bits()).copied()));
    let order: Vec<_> = order.into_iter().map(|(_, _, key)| key).collect();
    let abilities = actor_slots.or_else(|| usable_abilities(env, actor)).ok_or("unexpected ability list")?;
    let allow_retreat: bool = msg![env; battle allowRetreat];
    let payload = TurnSnapshot {
        actor_id,
        allow_retreat,
        idle_waits: env.objc.hunter_battle_ai.waits.count(),
        order,
        roguelike: env.options.hunter_roguelike,
        slots: abilities.keys().copied().collect(),
        teams: snapshot_teams,
        version: format!("{policy:?}"),
    }.payload()?;
    let mut rejected_last_attack = false;
    let mut attempted = std::collections::HashSet::new();
    for method in [c"hunterAiChoose", c"hunterAiSearch", c"hunterAiFallback"] {
        if method == c"hunterAiSearch" && !rejected_last_attack { continue; }
        let runtime = env.objc.hunter_battle_ai.policy.as_ref().unwrap().as_ref().map_err(Clone::clone)?;
        let output = runtime.call(method, &payload)?;
        let choices: Vec<Move> = serde_json::from_str(&output).map_err(|err| err.to_string())?;
        for choice in choices {
            let (slot, target_ids, last_attack) = match choice {
                Move::Ability { slot, target_ids, last_attack } => (slot, target_ids, last_attack),
                Move::Delay => {
                    if !queue_delay(env, actor, battle) { continue; }
                    if env.options.capture_frames { log!("Hardmode {policy:?} native turn: delay"); }
                    return Ok(true);
                }
            };
            rejected_last_attack |= last_attack;
            if !attempted.insert((slot, target_ids.clone())) { continue; }
            let Some(&ability) = abilities.get(&slot) else { continue; };
            let selected: Option<Vec<_>> = target_ids.iter().map(|key| targets.get(key).copied()).collect();
            if let Some(selected) = selected {
                if use_ability(env, ai, actor, battle, ability, &selected) {
                    if env.options.capture_frames {
                        let kind = if last_attack { "last attack" } else { "native turn" };
                        log!("Hardmode {policy:?} {kind}: slot {slot} targets {target_ids:?}");
                    }
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn put(env: &mut Environment, dictionary: id, key: &str, value: id) {
    let key = ns_string::from_rust_string(env, key.into());
    () = msg![env; dictionary setObject:value forKey:key];
    release(env, key);
}

fn use_ability(env: &mut Environment, ai: id, actor: id, battle: id, ability: id, targets: &[(usize, id)]) -> bool {
    let picker: id = msg![env; ability targetPickerData];
    let self_only: bool = msg![env; picker selfOnly];
    let random_all: bool = msg![env; picker randomAll];
    let exclude_self: bool = msg![env; picker allButSelf];
    let all_friends: bool = msg![env; picker allFriends];
    let all_enemies: bool = msg![env; picker allEnemies];
    let friends_needed: i32 = msg![env; picker friendlyTargetsNeeded];
    let enemies_needed: i32 = msg![env; picker enemyTargetsNeeded];
    let matching: bool = msg![env; picker addMatchingElementMonsters];
    let mut selected = if self_only { vec![(1, actor)] } else { targets.to_vec() };
    let friendly_team: id = msg![env; battle teamForLiving:actor];
    let enemy_team: id = msg![env; battle enemyTeamForLiving:actor];
    if random_all {
        let side = usize::from((arc4random(env) & 1) == 0);
        let team = if side == 1 { friendly_team } else { enemy_team };
        let active: id = msg![env; team targetableMembers];
        let count: u32 = msg![env; active count];
        if count == 0 { return false; }
        let index = arc4random(env) % count;
        let living: id = msg![env; active objectAtIndex:index];
        selected = vec![(side, living)];
    }
    for (side, team, all, count) in [
        (0, enemy_team, all_enemies || exclude_self, enemies_needed),
        (1, friendly_team, all_friends || exclude_self, friends_needed),
    ] {
        if random_all || self_only { break; }
        if all {
            let active: id = msg![env; team targetableMembers];
            let Some(active) = list(env, active, 4) else { return false; };
            selected.retain(|&(target_side, _)| target_side != side);
            selected.extend(active.into_iter().filter(|&member| !exclude_self || member != actor).map(|member| (side, member)));
        } else {
            let active: id = msg![env; team targetableMembers];
            let available: u32 = msg![env; active count];
            let required = count.max(0).min(available as i32) as usize;
            let supplied = selected.iter().filter(|&&(s, _)| s == side).count();
            if supplied != required && !(matching && side == 0 && supplied >= required) {
                return false;
            }
        }
    }
    let arguments: id = msg_class![env; NSMutableDictionary dictionary];
    let friends: id = msg_class![env; NSMutableArray array];
    let enemies: id = msg_class![env; NSMutableArray array];
    let once: bool = msg![env; ability aiOncePerTarget];
    let instance_name: id = msg![env; ability instanceName];
    let mut history: id = msg![env; ai abilitiesUsedOnTargets];
    let previous: id = if once && instance_name != nil { msg![env; history objectForKey:instance_name] } else { nil };
    let mut used = Vec::new();
    for (side, living) in selected {
        let uid = unique_id(env, living);
        if once {
            if instance_name == nil { return false; }
            let key = ns_string::from_rust_string(env, uid.to_string());
            let seen: id = msg![env; previous objectForKey:key];
            release(env, key);
            if seen != nil { return false; }
            used.push(uid);
        }
        let target: id = msg_class![env; NSNumber numberWithUnsignedInt:uid];
        let list = if side == 1 { friends } else { enemies };
        () = msg![env; list addObject:target];
    }
    let chosen_side = random_all.then(|| {
        let count: u32 = msg![env; friends count];
        usize::from(count != 0)
    });
    if chosen_side != Some(0) { put(env, arguments, "friendlyTargets", friends); }
    if !self_only && chosen_side != Some(1) { put(env, arguments, "enemyTargets", enemies); }
    let blocked: id = msg![env; ability blockUseReasonForLiving:actor inCombat:true abilityArguments:arguments];
    if blocked != nil { return false; }
    if !used.is_empty() {
        if history == nil {
            history = msg_class![env; NSMutableDictionary dictionary];
            () = msg![env; ai setAbilitiesUsedOnTargets:history];
        }
        let seen = if previous == nil {
            let dictionary: id = msg_class![env; NSMutableDictionary dictionary];
            () = msg![env; history setObject:dictionary forKey:instance_name];
            dictionary
        } else { previous };
        let yes: id = msg_class![env; NSNumber numberWithBool:true];
        for uid in used { put(env, seen, &uid.to_string(), yes); }
    }
    () = msg![env; actor queAbility:ability withArguments:arguments abilityPeformEnvironment:battle];
    true
}

pub(super) fn try_assign(env: &mut Environment, ai: id, actor: id) -> bool {
    if actor == nil || !compatible(env) { return false; }
    let battle: id = msg_class![env; Battle sharedInstance];
    let active: id = msg![env; battle activeLiving];
    let queued: id = msg![env; actor queuedAbility];
    if active != actor || queued != nil { return false; }
    let team: id = msg![env; battle teamForLiving:actor];
    let side: i32 = msg![env; team teamNumber];
    let encounter: id = msg![env; battle encounter];
    if side != 1 {
        return false;
    }
    let arena = super::hunter_additional_arena::is_current(env, encounter);
    let roguelike = env.options.hunter_roguelike;
    let scripted_hardmode = !arena && !roguelike && env.options.hunter_hardmode_v6
        && scripted_encounter(env, battle, encounter);
    let Some(policy) = select_policy(arena, roguelike, scripted_hardmode) else { return false; };
    if env.options.capture_frames {
        log!("Hardmode {policy:?} encounter: {:?}", class_name(env, encounter));
    }
    match take_turn(env, ai, actor, battle, policy) {
        Ok(true) => true,
        result => {
            let reason = result.err().unwrap_or_else(|| "no legal policy move".into());
            if roguelike && v6_legal_fallback(env, ai, actor, battle) {
                if !env.objc.hunter_battle_ai.fallback_logged || env.options.capture_frames {
                    log!("Hardmode V6 model unavailable; used a legal native move: {reason}");
                    env.objc.hunter_battle_ai.fallback_logged = true;
                }
                return true;
            }
            if !env.objc.hunter_battle_ai.fallback_logged || env.options.capture_frames {
                log!("Hardmode {policy:?} native fallback: {reason}");
                env.objc.hunter_battle_ai.fallback_logged = true;
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{select_policy, Engine, Policy, Runtime, TurnSnapshot, TurnTeam, WaitChain};
    use serde_json::json;

    fn previous_payload(turn: &TurnSnapshot) -> String {
        let teams: Vec<_> = turn.teams.iter().map(|t| json!({
            "active": t.active, "reserve": t.reserve, "dead": t.dead,
        })).collect();
        json!({
            "actorId": turn.actor_id, "order": turn.order, "allowRetreat": turn.allow_retreat,
            "teams": teams, "slots": turn.slots, "version": turn.version,
            "idleWaits": turn.idle_waits, "roguelike": turn.roguelike,
        }).to_string()
    }

    #[test]
    fn serialized_turns_match_through_the_full_reserve_limit() {
        let output = std::env::var_os("HI_QA_AI_TIMINGS");
        let mut measurements = Vec::new();
        for n in [0, 1, 12, 35, 150] {
            for rogue in [false, true] {
                let team = |side: i32| {
                    let member = |i: i32| {
                        let mut state = json!({
                            "id": (side*1000+i).to_string(), "monsterId": "Beast.Firewolf01",
                            "hp": 1234-i, "level": 99, "kills": 1, "enteredAt": -12, "wait": i,
                            "stats": {"MaxHP": 1300, "Attack": 200, "Magic": 180,
                                "Speed": 18, "Defense": 224, "Resist": 212}
                        });
                        if i < 3 && rogue { state["nativeSlots"] = json!([1, 3, 4]); }
                        if i == 0 { state["poisonEffects"] = json!([{
                            "until": 523, "rate": 1.25, "carry": 0.125, "sourceId": "1000", "nativeHp": true
                        }]); }
                        state
                    };
                    TurnTeam {
                        active: (0..3).map(member).collect(),
                        reserve: (3..n+3).map(member).collect(),
                        dead: (150-n) as u32,
                    }
                };
                let turn = TurnSnapshot {
                    actor_id: "1000".into(), allow_retreat: n % 2 == 0, idle_waits: n as u32,
                    order: [1000, 0, 1, 1001, 2, 1002].map(|i| i.to_string()).to_vec(),
                    roguelike: rogue, slots: vec![1, 3, 4], teams: vec![team(0), team(1)], version: "V6".into(),
                };
                let before = previous_payload(&turn);
                assert_eq!(before, *turn.payload().unwrap());
                if output.is_none() { continue; }
                // Optional paired microbenchmark. Do not assert wall time in CI.
                let measure = |new: bool| {
                    let start = std::time::Instant::now();
                    for _ in 0..10 {
                        if new { std::hint::black_box(turn.payload().unwrap()); }
                        else { std::hint::black_box(previous_payload(&turn)); }
                    }
                    u64::try_from(start.elapsed().as_nanos() / 10).unwrap()
                };
                for round in 0..9 {
                    let first = round % 2 == 0;
                    let a = measure(first);
                    let b = measure(!first);
                    let (old_ns, new_ns) = if first { (b, a) } else { (a, b) };
                    measurements.push(json!([n, rogue, before.len(), old_ns, new_ns]));
                }
            }
        }
        if let Some(path) = output {
            std::fs::write(path, serde_json::to_vec(&measurements).unwrap()).unwrap();
        }
    }

    #[test]
    fn background_policy_reuses_its_context_and_reports_errors() {
        let payload = |text: &str| std::sync::Arc::new(text.to_owned());
        let worker = Engine::start(Runtime::new).unwrap();
        for text in ["first", "second"] {
            assert_eq!(worker.call(c"String", &payload(text)).unwrap(), text);
        }
        assert!(worker.call(c"hunterAiChoose", &payload("{}")).is_err());
        assert_eq!(worker.call(c"String", &payload("again")).unwrap(), "again");
        let failed = Engine::start(|| Err("bad catalog".into())).unwrap();
        assert_eq!(failed.call(c"hunterAiChoose", &payload("{}")).unwrap_err(), "bad catalog");
    }

    #[test]
    fn embedded_hardmode_loads_in_the_native_runtime() {
        assert!(Runtime::new().is_ok());
    }

    #[test]
    fn all_enabled_modes_select_v6() {
        assert_eq!(select_policy(true, true, true), Some(Policy::V6));
        assert_eq!(select_policy(true, false, false), Some(Policy::V6));
        assert_eq!(select_policy(false, true, true), Some(Policy::V6));
        assert_eq!(select_policy(false, true, false), Some(Policy::V6));
        assert_eq!(select_policy(false, false, true), Some(Policy::V6));
        assert_eq!(select_policy(false, false, false), None);
    }

    #[test]
    fn idle_waits_require_both_sides_and_end_on_another_action() {
        let mut waits = WaitChain::default();
        waits.record(Some(1));
        waits.record(Some(1));
        assert_eq!(waits.count(), 0);
        waits.record(Some(0));
        assert_eq!(waits.count(), 3);
        waits.record(None);
        assert_eq!(waits.count(), 0);
    }
}
