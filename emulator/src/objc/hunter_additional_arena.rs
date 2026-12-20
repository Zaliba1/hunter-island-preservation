// SPDX-License-Identifier: MPL-2.0
//! Optional guest-native arena encounters. Party members here are fresh, battle-only monsters.
use super::{autorelease, expedition_milestones, expedition_progress, expedition_reward_menu, hunter_battle_ai, hunter_silver_exchange, id, msg, msg_class, nil, ObjC, SEL};
use crate::abi::GuestFunction;
use crate::frameworks::core_graphics::{CGPoint, CGSize};
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::mem::Ptr;
use crate::Environment;
use serde::Deserialize;
use std::{collections::{BTreeMap, HashSet}, sync::OnceLock};

const TOURNAMENT_ENTER: u32 = 0x12885d;
const TOURNAMENT_SCENE: u32 = 0x127119;
const TOURNAMENT_CLASSES: u32 = 6;
const SETUP_ENEMY_TIER: u32 = 0xbceb9;
const RESULT_WIN: u32 = 0x96985;
const RESULT_LOSS: u32 = 0x97185;
const END_ENCOUNTER: u32 = 0x97b59;
const DEALLOC_TOWN_ENCOUNTER: u32 = 0x17f721;
const MENU_TAG: i32 = 0x4849_4152;
const LEVEL: u32 = 75;
const RANK_S: u32 = 5;
const ENEMY_OCARINA: &str = "Gems.Uniques.GoldOcarina";
const TIER_IVAR: u32 = 340; // Living.tier in the checked Hunter Island 2.02 image.
const OPEN: &str = "touchHLEHunterOpenAdditionalArena:";
const CLOSE: &str = "touchHLEHunterCloseAdditionalArena:";
const SELECT: &str = "touchHLEHunterSelectAdditionalArenaTeam:";
const ENDURANCE: &str = "touchHLEHunterStartEndurance:";
const LINEUP: &str = "touchHLEHunterShowArenaLineup:";
const ENDURANCE_TEAMS: [usize; 3] = [0, 4, 9];
const TEAM_SETUP: u32 = 0x86415;
const HP_IVAR: u32 = 64; // Living.hp in Hunter Island 2.02.
const COMPLETIONIST: u32 = 1 << (crate::hunter_statistics::ACHIEVEMENT_COUNT - 1);

struct Endurance {
    round: usize,
    save: id,
    survivors: Vec<(String, i32)>,
    player_ocarina: id,
}

#[derive(Debug, PartialEq, Eq)]
struct PracticeConfirmation {
    opponent: &'static str,
    roster: Vec<String>,
}

#[derive(Default)]
pub(super) struct State {
    encounter: Option<id>,
    opponent: Option<&'static str>,
    members: HashSet<id>,
    endurance: Option<Endurance>,
    endurance_fight: bool,
    friends: Vec<id>,
    pending_hp: Vec<(id, i32)>,
    practice: bool,
    pending_practice: Option<PracticeConfirmation>,
}

#[derive(Deserialize)]
struct Arena {
    teams: Vec<Team>,
    locales: BTreeMap<String, Text>,
}

#[derive(Deserialize)]
struct Team {
    id: String,
    roster: Vec<String>,
}

#[derive(Deserialize)]
struct Text {
    title: String,
    choose: String,
    close: String,
    empty: String,
    failed: String,
    team: String,
    practice: String,
    endurance_duplicates: String,
    teams: Vec<String>,
}

pub(super) fn valid_team(value: &str) -> bool {
    data().teams.iter().any(|team| team.id == value)
}

fn data() -> &'static Arena {
    static ARENA: OnceLock<Arena> = OnceLock::new();
    ARENA.get_or_init(|| serde_json::from_str(include_str!("../../../mods/additional-arena/arena.json")).unwrap())
}

fn locale(env: &mut Environment) -> &'static Text {
    let languages: id = msg_class![env; NSLocale preferredLanguages];
    let count: u32 = msg![env; languages count];
    for i in 0..count {
        let language: id = msg![env; languages objectAtIndex:i];
        let tag = to_rust_string(env, language);
        if let Some(text) = tag.split(['-', '_']).next().and_then(|code| data().locales.get(&code.to_ascii_lowercase())) {
            return text;
        }
    }
    &data().locales["en"]
}

fn text(env: &mut Environment, value: impl Into<String>) -> id {
    let value = from_rust_string(env, value.into());
    autorelease(env, value)
}

fn put(env: &mut Environment, dictionary: id, key: &'static str, value: id) {
    let key = get_static_str(env, key);
    () = msg![env; dictionary setObject:value forKey:key];
}

pub(super) fn is_current(env: &Environment, encounter: id) -> bool {
    env.objc.hunter_additional_arena.encounter == Some(encounter)
}

pub(super) fn active(env: &Environment) -> bool {
    env.objc.hunter_additional_arena.encounter.is_some()
}

pub(super) fn practice(env: &Environment, encounter: id) -> bool {
    is_current(env, encounter) && practice_active(env)
}

pub(super) fn practice_active(env: &Environment) -> bool {
    env.objc.hunter_additional_arena.practice
}

pub(super) fn available(env: &Environment) -> bool {
    env.options.hunter_additional_arena || env.options.zalibas_expansion
}

pub(super) fn opponent(env: &Environment, encounter: id) -> Option<&'static str> {
    if is_current(env, encounter) {
        env.objc.hunter_additional_arena.opponent
    } else {
        None
    }
}

pub(super) fn before_guest_call(env: &mut Environment, receiver: id, imp: GuestFunction) -> bool {
    match imp.addr_with_thumb_bit() {
        TOURNAMENT_SCENE if hunter_battle_ai::compatible(env) => {
            let regs = *env.cpu.regs();
            let flags = env.cpu.cpsr();
            let completed = tournament_completed(env);
            let scene = if completed {
                register_menu_actions(env, receiver);
                opponents_scene(env, receiver)
            } else {
                nil
            };
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
            if completed {
                env.cpu.regs_mut()[0] = scene.to_bits();
            }
            completed
        }
        SETUP_ENEMY_TIER if env.objc.hunter_additional_arena.members.contains(&receiver) => true,
        RESULT_WIN | RESULT_LOSS if is_current(env, receiver) => {
            let won = imp.addr_with_thumb_bit() == RESULT_WIN;
            finish_endurance(env, won);
            clear_encounter(env);
            if won {
                () = msg![env; receiver combatVictoryFinished:nil];
            } else {
                () = msg![env; receiver combatLossFinished:nil];
            }
            true
        }
        END_ENCOUNTER | DEALLOC_TOWN_ENCOUNTER if is_current(env, receiver) => {
            finish_endurance(env, false);
            clear_encounter(env);
            false
        }
        _ => false,
    }
}

fn clear_encounter(env: &mut Environment) {
    let state = &mut env.objc.hunter_additional_arena;
    state.encounter = None;
    state.opponent = None;
    state.members.clear();
    state.friends.clear();
    state.pending_hp.clear();
    state.endurance_fight = false;
    state.practice = false;
    state.pending_practice = None;
}

fn cancel_endurance(env: &mut Environment) {
    if let Some(run) = env.objc.hunter_additional_arena.endurance.take() {
        () = msg![env; (run.player_ocarina) release];
    }
}

fn finish_endurance(env: &mut Environment, won: bool) {
    if !env.objc.hunter_additional_arena.endurance_fight { return; }
    if !won {
        cancel_endurance(env);
        return;
    }
    let friends = env.objc.hunter_additional_arena.friends.clone();
    let mut survivors = Vec::new();
    for member in friends {
        let hp: i32 = msg![env; member hp];
        if hp > 0 {
            let name: id = msg![env; member instanceName];
            survivors.push((to_rust_string(env, name).into_owned(), hp));
        }
    }
    let Some(run) = &mut env.objc.hunter_additional_arena.endurance else { return; };
    if run.round + 1 == ENDURANCE_TEAMS.len() {
        cancel_endurance(env);
        expedition_reward_menu::endurance_complete(env);
    } else if survivors.is_empty() {
        cancel_endurance(env);
    } else {
        run.round += 1;
        if env.options.capture_frames {
            log!("Expansion endurance advanced to round {} with {} survivors · HP {:?}", run.round + 1,
                survivors.len(), survivors.iter().map(|(_, hp)| hp).collect::<Vec<_>>());
        }
        run.survivors = survivors;
    }
}

fn endurance_round(env: &mut Environment) -> Option<usize> {
    if !env.options.zalibas_expansion { return None; }
    let save: id = msg_class![env; UserSavedData sharedInstance];
    if let Some(run) = &env.objc.hunter_additional_arena.endurance {
        if run.save == save { return Some(run.round); }
        cancel_endurance(env);
    }
    let mut progress = expedition_progress::read(env, save)?;
    progress.endgame = expedition_milestones::campaign(env, save);
    (expedition_milestones::unlocked(env, save, &progress) & COMPLETIONIST != 0).then_some(0)
}

fn restore_endurance_health(env: &mut Environment) {
    let mut pending = std::mem::take(&mut env.objc.hunter_additional_arena.pending_hp);
    let mut restored = Vec::new();
    pending.retain(|&(member, saved_hp)| {
        // Only this side's setup has assigned positive HP to these fresh monsters.
        let hp: i32 = msg![env; member hp];
        if hp <= 0 { return true; }
        let carried = saved_hp.min(hp);
        env.mem.write(Ptr::from_bits(member.to_bits() + HP_IVAR), carried);
        restored.push(carried);
        false
    });
    env.objc.hunter_additional_arena.pending_hp = pending;
    if env.options.capture_frames && !restored.is_empty() {
        log!("Expansion endurance carried HP {restored:?}");
    }
}

fn tournament_completed(env: &mut Environment) -> bool {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let index: u32 = msg![env; save currentTournamentIndex];
    index >= TOURNAMENT_CLASSES
}

fn register_menu_actions(env: &mut Environment, class: id) -> SEL {
    let metaclass = ObjC::read_isa(class, &env.mem);
    let callback = &(menu_action as fn(&mut Environment, id, SEL, id));
    let open = hunter_silver_exchange::register_action(env, metaclass, OPEN, b"v12@0:4@8", callback);
    for action in [SELECT, CLOSE, ENDURANCE, LINEUP] {
        hunter_silver_exchange::register_action(env, metaclass, action, b"v12@0:4@8", callback);
    }
    open
}

pub(super) fn after_guest_call(env: &mut Environment, node: id, imp: GuestFunction) {
    if imp.addr_with_thumb_bit() == TEAM_SETUP {
        restore_endurance_health(env);
        return;
    }
    if imp.addr_with_thumb_bit() != TOURNAMENT_ENTER || !hunter_battle_ai::compatible(env) {
        return;
    }
    let existing: id = msg![env; node getChildByTag:MENU_TAG];
    if existing != nil {
        return;
    }
    let class = ObjC::read_isa(node, &env.mem);
    let open = register_menu_actions(env, class);

    let strings = locale(env);
    let label = text(env, strings.title.as_str());
    let button: id = msg_class![env; CCMenuItemFont itemWithString:label target:class selector:open];
    let director: id = msg_class![env; CCDirector sharedDirector];
    let size: CGSize = msg![env; director winSize];
    () = msg![env; button setFontSize:((size.width * 0.028).round() as u32)];
    let bounds: CGSize = msg![env; button contentSize];
    let padding = size.width * 0.009;
    let brown = u32::from_le_bytes([92, 50, 21, 245]);
    let background: id = msg_class![env; CCLayerColor layerWithColor:brown
        width:(bounds.width + 2.0 * padding) height:(bounds.height + padding)];
    () = msg![env; background setPosition:(CGPoint { x: -padding, y: -padding * 0.5 })];
    () = msg![env; button addChild:background z:(-1i32)];
    let buttons: id = msg_class![env; NSArray arrayWithObject:button];
    let menu: id = msg_class![env; CCMenu menuWithArray:buttons];
    () = msg![env; menu setPosition:(CGPoint { x: size.width * 0.50, y: size.height * 0.08 })];
    () = msg![env; node addChild:menu z:20i32 tag:MENU_TAG];
    log!("Additional Arena Fights menu ready");
}

pub(super) fn register_menu_touch(env: &mut Environment, node: id, imp: GuestFunction) -> bool {
    hunter_silver_exchange::register_tagged_menu_touch(env, node, imp, MENU_TAG)
}

fn opponents_scene(env: &mut Environment, target: id) -> id {
    let strings = locale(env);
    let director: id = msg_class![env; CCDirector sharedDirector];
    let size: CGSize = msg![env; director winSize];
    let scene: id = msg_class![env; CCScene node];
    let asset = get_static_str(env, "ArenaCombat.jpg");
    let picture: id = msg_class![env; CCSprite spriteWithFile:asset];
    if picture != nil {
        let bounds: CGSize = msg![env; picture contentSize];
        () = msg![env; picture setScaleX:(size.width / bounds.width)];
        () = msg![env; picture setScaleY:(size.height / bounds.height)];
        () = msg![env; picture setPosition:(CGPoint { x: size.width * 0.5, y: size.height * 0.5 })];
        () = msg![env; scene addChild:picture];
    }
    let shade = u32::from_le_bytes([13, 11, 9, 229]);
    let backdrop: id = msg_class![env; CCLayerColor layerWithColor:shade width:(size.width) height:(size.height)];
    () = msg![env; scene addChild:backdrop];
    let font = get_static_str(env, "Helvetica");
    for (content, y, scale) in [(&strings.title, 0.92, 0.037), (&strings.choose, 0.85, 0.021)] {
        let content = text(env, content.as_str());
        let label: id = msg_class![env; CCLabelTTF labelWithString:content fontName:font fontSize:(size.width * scale)];
        () = msg![env; label setPosition:(CGPoint { x: size.width * 0.5, y: size.height * y })];
        () = msg![env; scene addChild:label];
    }
    let buttons: id = msg_class![env; NSMutableArray array];
    let choose = env.objc.lookup_selector(SELECT).unwrap();
    let close = env.objc.lookup_selector(CLOSE).unwrap();
    for (index, name) in strings.teams.iter().chain([&strings.close]).enumerate() {
        let label = text(env, name.as_str());
        let action = if index == strings.teams.len() { close } else { choose };
        let button: id = msg_class![env; CCMenuItemFont itemWithString:label target:target selector:action];
        () = msg![env; button setFontSize:((size.height * 0.038).round() as u32)];
        () = msg![env; button setTag:(index as i32)];
        () = msg![env; buttons addObject:button];
    }
    let menu: id = msg_class![env; CCMenu menuWithArray:buttons];
    () = msg![env; menu alignItemsVerticallyWithPadding:(size.height * 0.019)];
    () = msg![env; menu setPosition:(CGPoint { x: size.width * 0.5, y: size.height * 0.435 })];
    () = msg![env; scene addChild:menu z:20i32 tag:MENU_TAG];
    if env.options.zalibas_expansion {
        let extras: id = msg_class![env; NSMutableArray array];
        expedition_reward_menu::add_open_button(env, target, extras, size, 0.86, 0.065);
        let rewards = expedition_reward_menu::locale(env);
        if let Some(round) = endurance_round(env) {
            let title = format!("{} · {}/{}", rewards.endurance, round + 1, ENDURANCE_TEAMS.len());
            add_arena_button(env, target, extras, ENDURANCE, &title, 0, size, 0.24, size.height * 0.065);
        }
        // One snapshot while building this scene. Recheck the live save on selection.
        let wins = expedition_reward_menu::first_wins(env);
        for (index, team) in data().teams.iter().enumerate() {
            if wins.contains(&team.id) {
                let item: id = msg![env; buttons objectAtIndex:(index as u32)];
                let pos: CGPoint = msg![env; item position];
                add_arena_button(env, target, extras, LINEUP, &strings.team, index as i32, size, 0.82,
                    pos.y + size.height * 0.435);
            }
        }
        let extras_menu: id = msg_class![env; CCMenu menuWithArray:extras];
        () = msg![env; extras_menu setPosition:(CGPoint { x: 0.0, y: 0.0 })];
        () = msg![env; scene addChild:extras_menu z:21i32 tag:MENU_TAG];
    }
    scene
}

fn add_arena_button(env: &mut Environment, target: id, items: id, action: &str,
                    caption: &str, tag: i32, size: CGSize, x: f32, y: f32) {
    let action = env.objc.lookup_selector(action).unwrap();
    let caption = text(env, caption);
    let button: id = msg_class![env; CCMenuItemFont itemWithString:caption target:target selector:action];
    () = msg![env; button setFontSize:((size.height * 0.029).round() as u32)];
    let bounds: CGSize = msg![env; button contentSize];
    if bounds.width > size.width * 0.4 {
        () = msg![env; button setScale:((size.width * 0.4) / bounds.width)];
    }
    () = msg![env; button setPosition:(CGPoint { x: size.width * x, y })];
    () = msg![env; button setTag:tag];
    () = msg![env; items addObject:button];
}

fn menu_action(env: &mut Environment, target: id, selector: SEL, sender: id) {
    let action = selector.as_str(&env.mem);
    match action {
        OPEN => {
            env.objc.hunter_additional_arena.pending_practice = None;
            let director: id = msg_class![env; CCDirector sharedDirector];
            let scene = opponents_scene(env, target);
            () = msg![env; director replaceScene:scene];
        }
        CLOSE => {
            env.objc.hunter_additional_arena.pending_practice = None;
            let director: id = msg_class![env; CCDirector sharedDirector];
            let scene: id = if tournament_completed(env) {
                let save: id = msg_class![env; UserSavedData sharedInstance];
                let key = get_static_str(env, "lastTown");
                let name: id = msg![env; save propertyValueForKey:key];
                let town: id = msg_class![env; Town townForName:name];
                if town == nil { return; }
                msg_class![env; TownNode sceneWithTown:town]
            } else {
                msg_class![env; TournamentNode scene]
            };
            () = msg![env; director replaceScene:scene];
        }
        LINEUP => {
            let index: u32 = msg![env; sender tag];
            if let Some(team) = data().teams.get(index as usize) {
                if expedition_reward_menu::first_wins(env).contains(&team.id) {
                    let names: Vec<_> = team.roster.iter()
                        .map(|name| expedition_reward_menu::monster_name(env, name)).collect();
                    let lines: Vec<_> = names.chunks(3).map(|row| row.join(" · ")).collect();
                    let rewards = expedition_reward_menu::locale(env);
                    expedition_reward_menu::popup(env, &rewards.lineup, &lines.join("\n"));
                }
            }
        }
        ENDURANCE => {
            env.objc.hunter_additional_arena.pending_practice = None;
            if let Some(round) = endurance_round(env) {
                let strings = locale(env);
                let team = &data().teams[ENDURANCE_TEAMS[round]];
                if let Err(body) = start_fight(env, team, strings, true) {
                    expedition_reward_menu::popup(env, &strings.title, body);
                }
            }
        }
        SELECT => {
            let index: i32 = msg![env; sender tag];
            if let Some(team) = data().teams.get(index as usize) {
                let strings = locale(env);
                if let Err(body) = start_fight(env, team, strings, false) {
                    let title = text(env, strings.title.as_str());
                    let message = text(env, body);
                    let close = text(env, strings.close.as_str());
                    let _: id = msg_class![env; MonsterHatchPopup showPopupWithTitle:title message:message closeButtonName:close];
                }
            }
        }
        _ => (),
    }
}

fn add_monster(env: &mut Environment, team: id, name: id, members: &mut HashSet<id>) -> Option<id> {
    if name == nil { return None; }
    let monster: id = msg_class![env; Monster monsterOfShortType:name level:LEVEL];
    if monster == nil { return None; }
    env.mem.write(Ptr::from_bits(monster.to_bits() + TIER_IVAR), RANK_S);
    members.insert(monster);
    () = msg![env; team addObject:monster];
    Some(monster)
}

fn ocarina_stat_samples(env: &mut Environment, friends: id, enemies: id) -> [[i32; 2]; 2] {
    [friends, enemies].map(|party| {
        let member: id = msg![env; party objectAtIndex:0u32];
        [0i32, 1i32].map(|stat| msg![env; member valueForCachedStat:stat])
    })
}

fn has_duplicates<'a>(roster: impl IntoIterator<Item = &'a str>) -> bool {
    let mut distinct = HashSet::new();
    roster.into_iter().any(|species| !distinct.insert(species))
}

fn confirm_practice(state: &mut State, confirmation: PracticeConfirmation) -> bool {
    if state.pending_practice.as_ref() == Some(&confirmation) {
        state.pending_practice = None;
        true
    } else {
        state.pending_practice = Some(confirmation);
        false
    }
}

fn start_fight(env: &mut Environment, opponent: &'static Team, strings: &'static Text,
               endurance: bool) -> Result<(), &'static str> {
    if active(env) { return Err(&strings.failed); }
    let player: id = msg_class![env; Player sharedInstance];
    let mut members = HashSet::new();
    let friends: id = msg_class![env; NSMutableArray array];
    let mut friend_ids = Vec::new();
    let mut pending_hp = Vec::new();
    let mut practice = false;
    let carried = env.objc.hunter_additional_arena.endurance.as_ref()
        .filter(|run| endurance && run.round > 0)
        .map(|run| (run.survivors.clone(), run.player_ocarina));
    if let Some((survivors, _)) = &carried {
        for (name, hp) in survivors {
            let name = text(env, name.as_str());
            let member = add_monster(env, friends, name, &mut members).ok_or(strings.failed.as_str())?;
            friend_ids.push(member);
            pending_hp.push((member, *hp));
        }
    } else {
        let roster: id = msg![env; player monstersFromBattingOrderWithAlive:false];
        let count: u32 = msg![env; roster count];
        let originals: Vec<id> = (0..count).map(|index| msg![env; roster objectAtIndex:index]).collect();
        let species: Option<Vec<_>> = originals.iter().map(|&member| {
            super::hunter_history::monster_species(env, member)
        }).collect();
        let species = species.ok_or(strings.failed.as_str())?;
        practice = has_duplicates(species.iter().map(String::as_str));
        if practice && endurance { return Err(&strings.endurance_duplicates); }
        if practice && !confirm_practice(&mut env.objc.hunter_additional_arena,
            PracticeConfirmation { opponent: &opponent.id, roster: species })
        {
            return Err(&strings.practice);
        }
        env.objc.hunter_additional_arena.pending_practice = None;
        for original in originals {
            let name: id = msg![env; original instanceName];
            friend_ids.push(add_monster(env, friends, name, &mut members).ok_or(strings.failed.as_str())?);
        }
    }
    let count = friend_ids.len();
    if count == 0 { return Err(&strings.empty); }
    let enemies: id = msg_class![env; NSMutableArray array];
    for name in &opponent.roster {
        let name = text(env, name.as_str());
        add_monster(env, enemies, name, &mut members).ok_or(strings.failed.as_str())?;
    }
    // Native itemSlotGetName maps slot 0 to License1, the Ocarina slot.
    let player_ocarina: id = if let Some((_, ocarina)) = carried {
        ocarina
    } else {
        msg![env; player gemInLicenseSlot:0u32]
    };
    // Reijin sells the neutral Gold Ocarina in the original campaign.
    let item_type = get_static_str(env, ENEMY_OCARINA);
    let source = get_static_str(env, "Items.plist");
    let item_arguments: id = msg_class![env; NSDictionary dictionary];
    let enemy_ocarina: id = msg_class![env; Renderable
        renderableWithType:item_type arguments:item_arguments sourceFile:source];
    if enemy_ocarina == nil { return Err(&strings.failed); }

    let before = env.options.capture_frames.then(|| ocarina_stat_samples(env, friends, enemies));
    if player_ocarina != nil {
        () = msg![env; player_ocarina applyBuffsToMonsters:friends];
    }
    () = msg![env; enemy_ocarina applyBuffsToMonsters:enemies];
    if let Some(before) = before {
        let after = ocarina_stat_samples(env, friends, enemies);
        let enemy_name: id = msg![env; enemy_ocarina name];
        let enemy_name = to_rust_string(env, enemy_name).into_owned();
        let player_name: id = msg![env; player_ocarina name];
        let player_name = if player_name == nil { "none".into() } else { to_rust_string(env, player_name).into_owned() };
        log!("Arena ocarinas: player {player_name}, enemy {enemy_name}; MaxHP/Attack {before:?} -> {after:?}");
    }

    let arguments: id = msg_class![env; NSMutableDictionary dictionary];
    put(env, arguments, "playerTeamOverride", friends);
    put(env, arguments, "enemyTeam", enemies);
    let background = get_static_str(env, "ArenaCombat.jpg");
    put(env, arguments, "combatBackground", background);
    let breeder: id = msg_class![env; NSMutableDictionary dictionary];
    let normal = get_static_str(env, "Normal");
    put(env, breeder, "type", normal);
    let rules: id = msg_class![env; NSMutableDictionary dictionary];
    let yes: id = msg_class![env; NSNumber numberWithBool:true];
    let no: id = msg_class![env; NSNumber numberWithBool:false];
    put(env, rules, "blocksRetreat", yes);
    put(env, rules, "allowCapture", no);
    put(env, breeder, "arguments", rules);
    put(env, arguments, "breeder", breeder);
    let encounter: id = msg_class![env; TownEncounter encounterWithArguments:arguments];
    if encounter == nil { return Err(&strings.failed); }
    () = msg![env; encounter setAllowRetreat:false];
    if env.options.capture_frames {
        let normalized = members.iter().all(|&member| {
            let level: u32 = msg![env; member level];
            let rank: u32 = msg![env; member tier];
            level == LEVEL && rank == RANK_S
        });
        log!("Additional Arena Fights level 75 and rank S verified by guest: {normalized}");
    }
    env.objc.hunter_additional_arena.encounter = Some(encounter);
    env.objc.hunter_additional_arena.opponent = Some(&opponent.id);
    env.objc.hunter_additional_arena.members = members;
    env.objc.hunter_additional_arena.practice = practice;
    if endurance {
        if env.objc.hunter_additional_arena.endurance.is_none() {
            let save: id = msg_class![env; UserSavedData sharedInstance];
            let player_ocarina: id = msg![env; player_ocarina retain];
            env.objc.hunter_additional_arena.endurance = Some(Endurance {
                round: 0, save, survivors: Vec::new(), player_ocarina,
            });
        }
        env.objc.hunter_additional_arena.friends = friend_ids;
        env.objc.hunter_additional_arena.pending_hp = pending_hp;
    } else {
        cancel_endurance(env);
    }
    env.objc.hunter_additional_arena.endurance_fight = endurance;
    let scene: id = msg_class![env; AwardingBattleNode sceneWithEncounter:encounter];
    let director: id = msg_class![env; CCDirector sharedDirector];
    () = msg![env; director replaceScene:scene];
    log!("Additional Arena Fights started: {} · {count} vs {} · practice={practice}", opponent.id, opponent.roster.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_localized_ranked_rosters() {
        let arena = data();
        assert_eq!(arena.teams.len(), 10);
        assert_eq!(arena.teams[0].id, "legendary-arkwin");
        assert_eq!(arena.teams.last().unwrap().id, "bjorhyn-leaderboard");
        for team in &arena.teams {
            assert_eq!(team.roster.iter().collect::<HashSet<_>>().len(), 15);
        }
        assert_eq!(arena.locales.len(), 6);
        for key in ["de", "en", "fr", "es", "it", "ja"] {
            let text = &arena.locales[key];
            assert_eq!(text.teams.iter().collect::<HashSet<_>>().len(), 10);
            assert!(text.teams.iter().all(|name| !name.trim().is_empty()));
            assert!([&text.title, &text.choose, &text.close, &text.empty, &text.failed]
                .iter().all(|label| !label.trim().is_empty()));
        }
    }

    #[test]
    fn duplicate_roster_requires_confirmation_for_the_same_opponent_and_species() {
        let mut state = State::default();
        assert!(has_duplicates(["Deer03", "Deer03"]));
        assert!(!has_duplicates(["Deer03", "Deer02"]));
        let make = |opponent, roster: &[&str]| PracticeConfirmation {
            opponent, roster: roster.iter().copied().map(str::to_owned).collect(),
        };
        assert!(!confirm_practice(&mut state, make("first", &["Deer03", "Deer03"])));
        assert!(!confirm_practice(&mut state, make("second", &["Deer03", "Deer03"])));
        assert!(!confirm_practice(&mut state, make("second", &["Crab01", "Crab01"])));
        assert!(confirm_practice(&mut state, make("second", &["Crab01", "Crab01"])));
        assert!(state.pending_practice.is_none());
    }
}
