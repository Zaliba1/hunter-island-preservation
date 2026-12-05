// SPDX-License-Identifier: MPL-2.0
//! Native prize ledger integration and the Expansion's reward screens.

use super::{autorelease, expedition_milestones, expedition_progress, expedition_statistics,
    hunter_additional_arena, hunter_silver_exchange, id, msg, msg_class, nil, ObjC, SEL};
use crate::abi::GuestFunction;
use crate::expedition_rewards::{egg_species, Egg, Rewards, PROPERTY, RANK_PRICE, WISH_PRICE};
use crate::frameworks::core_graphics::{CGPoint, CGSize};
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::libc::stdlib::arc4random;
use crate::Environment;
use serde::Deserialize;
use std::{collections::{BTreeMap, BTreeSet}, sync::OnceLock};

const MENU_TAG: i32 = 0x4849_5257;
const OPEN: &str = "touchHLEHunterOpenRewards:";
const DISMISS: &str = "touchHLEHunterCloseRewards:";
const HOME: &str = "touchHLEHunterReturnToRewards:";
const EGG: &str = "touchHLEHunterSelectRewardEgg:";
const PAGE: &str = "touchHLEHunterRewardPage:";
const HATCH: &str = "touchHLEHunterHatchReward:";
const PAGE_SIZE: usize = 16;
const TAG_STRIDE: i32 = 1000;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Routes {
    nursery: bool,
    gold: bool,
    quest: Option<Vec<String>>,
    pois: Vec<String>,
    dungeons: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
struct Pool {
    nursery: Vec<String>,
    routes: BTreeMap<String, Routes>,
}

fn pool() -> &'static Pool {
    static DATA: OnceLock<Pool> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("../expedition_reward_pool.json")).unwrap())
}

#[derive(Deserialize)]
pub(super) struct Text {
    title: String,
    wins: String,
    marks: String,
    collector: String,
    wish: String,
    rank: String,
    free: String,
    help: String,
    collector_help: String,
    collector_fallback: String,
    nursery_lock: String,
    unavailable: String,
    choose: String,
    hatch: String,
    back: String,
    close: String,
    pub earned: String,
    pub endurance: String,
    pub endurance_won: String,
    pub lineup: String,
    achievement_prizes: [String; 5],
}

pub(super) fn locale(env: &mut Environment) -> &'static Text {
    static DATA: OnceLock<BTreeMap<String, Text>> = OnceLock::new();
    let strings = DATA.get_or_init(|| serde_json::from_str(include_str!("../expedition_reward_text.json")).unwrap());
    let languages: id = msg_class![env; NSLocale preferredLanguages];
    let count: u32 = msg![env; languages count];
    for index in 0..count {
        let language: id = msg![env; languages objectAtIndex:index];
        let language = to_rust_string(env, language);
        if let Some(text) = language.split(['-', '_']).next().and_then(|code| strings.get(&code.to_ascii_lowercase())) {
            return text;
        }
    }
    &strings["en"]
}

pub(super) fn achievement_prize(env: &mut Environment, achievement: &str) -> Option<std::borrow::Cow<'static, str>> {
    let entry = match achievement {
        "first_encounter" => 0,
        "first_victory" => 1,
        "cartographer" => 2,
        "master_of_the_void" => 3,
        "completionist" => 4,
        _ => return None,
    };
    let template = locale(env).achievement_prizes[entry].as_str();
    let silver = match entry {
        0 => crate::expedition_rewards::FIRST_ENCOUNTER_SILVER,
        1 => crate::expedition_rewards::FIRST_VICTORY_SILVER,
        _ => return Some(std::borrow::Cow::Borrowed(template)),
    };
    let silver = if env.options.hunter_roguelike { super::hunter_roguelike::reduced_reward(silver, 1) } else { silver };
    Some(std::borrow::Cow::Owned(template.replace("{silver}", &silver.to_string())))
}

fn string(env: &mut Environment, value: impl Into<String>) -> id {
    let value = from_rust_string(env, value.into());
    autorelease(env, value)
}

fn read(env: &mut Environment, save: id) -> Option<(Rewards, bool)> {
    if save == nil { return None; }
    let key = get_static_str(env, PROPERTY);
    let value: id = msg![env; save propertyValueForKey:key];
    if value != nil {
        let class = env.objc.get_known_class("NSString", &mut env.mem);
        let is_string: bool = msg![env; value isKindOfClass:class];
        return is_string.then(|| Rewards::decode(&to_rust_string(env, value))).flatten()
            .map(|rewards| (rewards, false));
    }
    let mut rewards = Rewards::default();
    if let Some(progress) = expedition_progress::read(env, save) {
        for team in progress.recent_arena_wins().filter(|team| hunter_additional_arena::valid_team(team)) {
            rewards.arena_result(team, true);
        }
    }
    Some((rewards, true))
}

fn write(env: &mut Environment, save: id, prizes: &Rewards) -> bool {
    let Ok(data) = serde_json::to_string(prizes) else { return false; };
    let value = from_rust_string(env, data);
    let key = get_static_str(env, PROPERTY);
    () = msg![env; save setPropertyValue:value forKey:key];
    () = msg![env; value release];
    true
}

pub(super) fn grant_achievements(env: &mut Environment, save: id, unlocked: u32) -> bool {
    let Some((mut prizes, migrated)) = read(env, save) else { return false; };
    let (changed, silver) = prizes.achievements(unlocked);
    if !(changed || migrated) || !write(env, save, &prizes) { return false; }
    if silver > 0 {
        () = msg![env; save addSilver:silver];
    }
    if migrated && prizes.collector_eggs > 0 {
        expedition_statistics::queue_collector_egg(env);
    }
    true
}

pub(super) fn arena_result(env: &mut Environment, team: &str, victory: bool) -> bool {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let Some((mut prizes, migrated)) = read(env, save) else { return false; };
    let before = if migrated { 0 } else { prizes.collector_eggs };
    let changed = prizes.arena_result(team, victory);
    if !(changed || migrated) || !write(env, save, &prizes) { return false; }
    if prizes.collector_eggs > before {
        expedition_statistics::queue_collector_egg(env);
    }
    true
}

pub(super) fn endurance_complete(env: &mut Environment) {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let Some((mut prizes, _)) = read(env, save) else { return; };
    prizes.endurance_complete();
    if write(env, save, &prizes) {
        () = msg![env; save safeSaveToFile];
        expedition_statistics::queue_endurance(env);
    }
}

pub(super) fn first_win_recorded(env: &mut Environment, team: &str) -> bool {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    read(env, save).is_some_and(|(prizes, _)| prizes.first_wins.contains(team))
}

fn nursery_open(env: &mut Environment, save: id, quests: &BTreeSet<String>) -> bool {
    if !(quests.contains("Expedition.HiRegister300") && quests.contains("Priory.DefeatTiamat")) {
        return false;
    }
    let chat = get_static_str(env, "EndGame.InfiniteDungeon");
    msg![env; save hasSeenChatDialog:chat]
}

fn unlocked_egg_species(env: &mut Environment, save: id, quests: &BTreeSet<String>) -> Vec<&'static str> {
    let nursery = nursery_open(env, save, quests);
    // By the epilogue the regular Gold Egg is available through the post-town shop.
    let shop = quests.contains("Priory.DefeatTiamat");
    let mut visited = BTreeMap::new();
    let mut depths = BTreeMap::new();
    pool().routes.iter().filter(|(_, route)| {
        route.gold && shop || route.nursery && nursery
            || route.quest.as_ref().is_some_and(|requirements| requirements.iter().all(|q| quests.contains(q)))
            || route.pois.iter().any(|poi| *visited.entry(poi).or_insert_with(|| {
                let key = get_static_str(env, poi);
                msg![env; save hasEverCompletedPOI:key]
            }))
            || route.dungeons.iter().any(|(dungeon, floor)| {
                let deepest = depths.entry(dungeon).or_insert_with(|| {
                    let key = get_static_str(env, dungeon);
                    let waypoints: id = msg![env; save waypointsForDungeon:key];
                    let count: u32 = msg![env; waypoints count];
                    let mut deepest = 0;
                    for index in 0..count {
                        let value: id = msg![env; waypoints objectAtIndex:index];
                        let floor: i32 = msg![env; value intValue];
                        deepest = deepest.max(floor.max(0) as u32);
                    }
                    deepest
                });
                *deepest >= *floor
            })
    }).map(|(name, _)| name.as_str()).collect()
}

fn candidates(env: &mut Environment, save: id, egg: Egg) -> Vec<&'static str> {
    if egg == Egg::Wish {
        return pool().nursery.iter().map(String::as_str).collect();
    }
    let owned = expedition_milestones::owned_forms(env, save);
    let quests = expedition_milestones::completed_quests(env, save);
    egg_species(unlocked_egg_species(env, save, &quests), &owned, true)
}

pub(super) fn add_orlen_button(env: &mut Environment, town: id, target: id, items: id, size: CGSize) {
    if town == nil { return; }
    let instance: id = msg![env; town instanceName];
    if instance == nil || to_rust_string(env, instance) != "over-26x111" { return; }
    add_open_button(env, target, items, size, -0.365, 0.0);
}

pub(super) fn monster_name(env: &mut Environment, species: &str) -> String {
    let key = string(env, species);
    let monster: id = msg_class![env; MonsterpediaBookData bookTemplateMonsterWithShortTypeName:key];
    let localized: id = msg![env; monster localizedName];
    if localized == nil { species.to_owned() } else { to_rust_string(env, localized).into_owned() }
}

pub(super) fn register_menu_touch(env: &mut Environment, menu: id, imp: GuestFunction) -> bool {
    hunter_silver_exchange::register_tagged_menu_touch(env, menu, imp, MENU_TAG)
}

pub(super) fn add_open_button(env: &mut Environment, target: id, items: id, size: CGSize, x: f32, y: f32) {
    if !env.options.zalibas_expansion { return; }
    let metaclass = ObjC::read_isa(target, &env.mem);
    let callback = &(action as fn(&mut Environment, id, SEL, id));
    for name in [OPEN, DISMISS, HOME, EGG, PAGE, HATCH] {
        hunter_silver_exchange::register_action(env, metaclass, name, b"v12@0:4@8", callback);
    }
    let text = locale(env);
    button(env, items, target, OPEN, &text.title, 0, CGPoint { x: size.width * x, y: size.height * y },
        size.height * 0.03, size.width * 0.22);
}

fn button(env: &mut Environment, items: id, target: id, verb: &'static str, caption: &str,
          tag: i32, pos: CGPoint, font_size: f32, max_width: f32) {
    let selector = env.objc.lookup_selector(verb).unwrap();
    let label = string(env, caption);
    let item: id = msg_class![env; CCMenuItemFont itemWithString:label target:target selector:selector];
    () = msg![env; item setFontSize:(font_size.round() as u32)];
    let bounds: CGSize = msg![env; item contentSize];
    if bounds.width > max_width {
        () = msg![env; item setScale:(max_width / bounds.width)];
    }
    () = msg![env; item setTag:tag];
    () = msg![env; item setPosition:pos];
    () = msg![env; items addObject:item];
}

fn label(env: &mut Environment, scene: id, value: &str, size: CGSize, y: f32, scale: f32) {
    let font = get_static_str(env, "Helvetica");
    let value = string(env, value);
    let label: id = msg_class![env; CCLabelTTF labelWithString:value fontName:font fontSize:(size.height * scale)];
    let bounds: CGSize = msg![env; label contentSize];
    if bounds.width > size.width * 0.93 {
        () = msg![env; label setScale:(size.width * 0.93 / bounds.width)];
    }
    () = msg![env; label setPosition:(CGPoint { x: size.width * 0.5, y: size.height * y })];
    () = msg![env; scene addChild:label];
}

fn name(text: &Text, egg: Egg) -> &str {
    match egg {
        Egg::Collector => &text.collector,
        Egg::Wish => &text.wish,
        Egg::RankS => &text.rank,
    }
}

fn egg_code(egg: Egg) -> i32 {
    match egg { Egg::Collector => 0, Egg::Wish => 1, Egg::RankS => 2 }
}

fn present(env: &mut Environment, target: id, selection: Option<(Egg, usize)>, push: bool, receipt: Option<&str>) {
    let text = locale(env);
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let Some((prizes, _)) = read(env, save) else { popup(env, &text.title, &text.unavailable); return; };
    let director: id = msg_class![env; CCDirector sharedDirector];
    let size: CGSize = msg![env; director winSize];
    let scene: id = msg_class![env; CCScene node];
    let shade = u32::from_le_bytes([35, 29, 22, 255]);
    let backdrop: id = msg_class![env; CCLayerColor layerWithColor:shade width:(size.width) height:(size.height)];
    () = msg![env; scene addChild:backdrop];
    let items: id = msg_class![env; NSMutableArray array];
    let pos = |x, y| CGPoint { x: size.width * x, y: size.height * y };
    let normal = size.height * 0.035;
    let width = size.width * 0.43;
    if let Some((egg, page)) = selection {
        let choices = candidates(env, save, egg);
        let pages = choices.len().div_ceil(PAGE_SIZE);
        if pages == 0 || page >= pages { popup(env, &text.title, &text.unavailable); return; }
        label(env, scene, name(text, egg), size, 0.917, 0.058);
        let help = if egg == Egg::Collector { &text.collector_fallback } else { &text.choose };
        label(env, scene, help, size, 0.833, 0.031);
        let skip = page * PAGE_SIZE;
        let mode = egg_code(egg) * TAG_STRIDE;
        for (index, species) in choices.iter().skip(skip).take(PAGE_SIZE).enumerate() {
            let name = monster_name(env, species);
            let x = if index % 2 == 0 { 0.265 } else { 0.735 };
            let y = 0.745 - (index / 2) as f32 * 0.076;
            button(env, items, target, HATCH, &name, mode + (skip + index) as i32, pos(x, y), normal, width);
        }
        if page > 0 { button(env, items, target, PAGE, "‹", mode + page as i32 - 1, pos(0.27, 0.075), normal, width); }
        if page + 1 < pages { button(env, items, target, PAGE, "›", mode + page as i32 + 1, pos(0.73, 0.075), normal, width); }
        label(env, scene, &format!("{}/{}", page + 1, pages), size, 0.128, 0.027);
        button(env, items, target, HOME, &text.back, 0, pos(0.5, 0.075), normal, width);
    } else {
        label(env, scene, &text.title, size, 0.908, 0.061);
        label(env, scene, &format!("{}  {}/10      {}  {}", text.wins, prizes.first_wins.len(), text.marks, prizes.marks), size, 0.795, 0.036);
        label(env, scene, &text.help, size, 0.716, 0.029);
        label(env, scene, receipt.unwrap_or(&text.collector_help), size, 0.662, 0.027);
        let cost = |voucher, price| if voucher > 0 { format!("{} ×{voucher}", text.free) } else { format!("{} {price}", text.marks) };
        let offers = [(Egg::Collector, format!("×{}", prizes.collector_eggs)),
                      (Egg::Wish, cost(prizes.wish_vouchers, WISH_PRICE)),
                      (Egg::RankS, cost(prizes.rank_vouchers, RANK_PRICE))];
        for (index, (egg, value)) in offers.into_iter().enumerate() {
            let y = 0.57 - index as f32 * 0.155;
            button(env, items, target, EGG, name(text, egg), egg_code(egg) * TAG_STRIDE, pos(0.5, y), normal, size.width * 0.8);
            label(env, scene, &value, size, y - 0.048, 0.027);
        }
        button(env, items, target, DISMISS, &text.close, 0, pos(0.5, 0.075), normal, width);
    }
    let menu: id = msg_class![env; CCMenu menuWithArray:items];
    () = msg![env; menu setPosition:(CGPoint { x: 0.0, y: 0.0 })];
    () = msg![env; scene addChild:menu z:20i32 tag:MENU_TAG];
    if push { () = msg![env; director pushScene:scene]; } else { () = msg![env; director replaceScene:scene]; }
}

pub(super) fn popup(env: &mut Environment, title: &str, body: &str) {
    let close = locale(env);
    let title = string(env, title);
    let body = string(env, body);
    let close = string(env, close.close.as_str());
    let _: id = msg_class![env; MonsterHatchPopup showPopupWithTitle:title message:body closeButtonName:close];
}

fn action(env: &mut Environment, target: id, selector: SEL, sender: id) {
    #[derive(PartialEq)]
    enum Choice { Egg, Page, Hatch }
    let choice = match selector.as_str(&env.mem) {
        OPEN => { present(env, target, None, true, None); return; }
        HOME => { present(env, target, None, false, None); return; }
        DISMISS => {
            let director: id = msg_class![env; CCDirector sharedDirector];
            () = msg![env; director popScene];
            return;
        }
        EGG => Choice::Egg,
        PAGE => Choice::Page,
        HATCH => Choice::Hatch,
        _ => return,
    };
    let tag: i32 = msg![env; sender tag];
    let egg = match tag / TAG_STRIDE { 0 => Egg::Collector, 1 => Egg::Wish, 2 => Egg::RankS, _ => return };
    let index = (tag % TAG_STRIDE) as usize;
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let text = locale(env);
    let Some((mut prizes, _)) = read(env, save) else { return; };
    if !prizes.available(egg) {
        popup(env, name(text, egg), &text.unavailable);
        return;
    }
    let quests = expedition_milestones::completed_quests(env, save);
    // Exploration vouchers can be used as soon as the player completes the map.
    if (egg == Egg::Wish && prizes.wish_vouchers == 0 || egg == Egg::RankS && prizes.rank_vouchers == 0)
        && !nursery_open(env, save, &quests)
    {
        popup(env, name(text, egg), &text.nursery_lock);
        return;
    }
    if egg == Egg::Collector {
        let owned = expedition_milestones::owned_forms(env, save);
        let missing = egg_species(unlocked_egg_species(env, save, &quests), &owned, false);
        if !missing.is_empty() {
            if choice == Choice::Egg {
                let roll = arc4random(env) as usize % missing.len();
                hatch(env, target, save, &mut prizes, egg, missing[roll], 4);
            } else {
                present(env, target, None, false, None);
            }
            return;
        }
    }
    if choice == Choice::Hatch {
        let options = candidates(env, save, egg);
        if let Some(&species) = options.get(index) {
            hatch(env, target, save, &mut prizes, egg, species, if egg == Egg::Wish { 4 } else { 5 });
        }
    } else {
        present(env, target, Some((egg, index)), false, None);
    }
}

fn hatch(env: &mut Environment, target: id, save: id, prizes: &mut Rewards, egg: Egg, species: &str, rank: u32) {
    let text = locale(env);
    let player: id = msg_class![env; Player sharedInstance];
    let type_name = string(env, species);
    let monster: id = msg_class![env; Monster monsterOfShortType:type_name level:1u32];
    if player == nil || monster == nil || !prizes.available(egg) {
        popup(env, name(text, egg), &text.unavailable);
        return;
    }
    let tier: u32 = msg![env; monster tier];
    for _ in tier..rank {
        () = msg![env; monster increaseTier];
    }
    let tier: u32 = msg![env; monster tier];
    let bench: id = msg![env; player monstersOnBench];
    if tier != rank || bench == nil {
        popup(env, name(text, egg), &text.unavailable);
        return;
    }
    super::hunter_history::mark_acquisition(env, monster, crate::monster_origin::ARENA_EGG);
    () = msg![env; player addBenchMonster:monster silently:true];
    let added: bool = msg![env; bench containsObject:monster];
    if !added || !prizes.redeem(egg) { return; }
    if !write(env, save, prizes) { return; }
    () = msg![env; save safeSaveToFile];
    let localized = monster_name(env, species);
    let letter = if rank == 5 { "S" } else { "A" };
    let receipt = format!("{}  {localized} · {letter}", text.hatch);
    present(env, target, None, false, Some(&receipt));
    log!("Expansion egg hatched: {species} · rank {letter}");
}
