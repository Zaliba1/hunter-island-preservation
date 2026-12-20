// SPDX-License-Identifier: MPL-2.0
//! Local records reached through the Expansion's in-game menu.

use super::{autorelease, expedition_challenges, expedition_milestones, expedition_progress, hunter_battle_ai, hunter_defeats,
    hunter_silver_exchange, id, msg, msg_class, nil, ObjC, SEL};
use crate::abi::GuestFunction;
use crate::frameworks::core_graphics::{CGPoint, CGSize};
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::expedition_achievements::Progress;
use crate::hunter_statistics::{ACHIEVEMENT_COUNT, DEFEAT_KEYS, HIGHEST_HIT_KEY, MOST_KNOCKOUTS_KEY};
use crate::Environment;
use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[path = "expedition_text.rs"]
mod locale;
use locale::{english, supported_text_for, Text};

const WORLD_SCENE: u32 = 0x138fc5;
pub(super) const TOWN_SCENE: u32 = 0x1416a9;
const MENU_TAG: i32 = 0x4849_5354;
const OPEN: &str = "touchHLEHunterOpenExpansionStatistics:";
const OPEN_ACHIEVEMENTS: &str = "touchHLEHunterOpenExpansionAchievements:";
const SHOW_ACHIEVEMENT: &str = "touchHLEHunterShowExpansionAchievement:";
const CLOSE_ACHIEVEMENTS: &str = "touchHLEHunterCloseExpansionAchievements:";
const CHANGE_PAGE: &str = "touchHLEHunterAchievementPage:";
const PAGE_SIZE: usize = 11;
const NOTICE_TAG: i32 = 0x4849_4e54;
const DISPLAY_TIME: Duration = Duration::from_secs(3);
const POPUP_RECHECK: Duration = Duration::from_millis(120);

#[derive(Clone, Copy)]
enum Notice {
    Achievement(usize),
    LastStand,
    CollectorEgg,
    Endurance,
}

struct VisibleNotice {
    notice: Notice,
    scene: id,
    until: Instant,
}

#[derive(Default)]
pub(super) struct Notices {
    queued: VecDeque<(Notice, Duration)>,
    showing: Option<VisibleNotice>,
    ready_at: Option<Instant>,
}

pub(super) fn queue_unlocks(env: &mut Environment, unlocked: u32) {
    for index in 0..ACHIEVEMENT_COUNT {
        if unlocked & (1 << index) != 0 {
            queue(env, Notice::Achievement(index));
        }
    }
}

pub(super) fn queue_last_stand(env: &mut Environment) {
    queue(env, Notice::LastStand);
}

pub(super) fn queue_collector_egg(env: &mut Environment) {
    queue(env, Notice::CollectorEgg);
}

pub(super) fn queue_endurance(env: &mut Environment) {
    queue(env, Notice::Endurance);
}

fn queue(env: &mut Environment, notice: Notice) {
    let state = &mut env.objc.expedition_notices;
    state.queued.push_back((notice, DISPLAY_TIME));
    state.ready_at = Some(Instant::now() + Duration::from_millis(650));
}

impl Notices {
    fn wait_for_popup(&mut self, now: Instant) {
        // Avoid traversing the notification layer every frame while the player
        // is reading a conversation or collecting loot.
        let next = now + POPUP_RECHECK;
        self.ready_at = Some(self.ready_at.map_or(next, |ready| ready.max(next)));
    }

    fn resume_after_transition(&mut self, visible: VisibleNotice, now: Instant) {
        // Moving the same card from the overworld to a battle scene must not
        // restart all three seconds or delay the next achievement indefinitely.
        let remaining = visible.until.saturating_duration_since(now);
        if !remaining.is_zero() {
            self.queued.push_front((visible.notice, remaining));
        }
    }
}

#[test]
fn repeated_scene_changes_preserve_remaining_notice_time_and_order() {
    let start = Instant::now();
    let mut notices = Notices::default();
    notices.queued.push_back((Notice::CollectorEgg, DISPLAY_TIME));
    let mut remaining = DISPLAY_TIME;
    for i in 0..3 {
        let begin = start + Duration::from_secs(i * 5);
        let card = VisibleNotice { notice: Notice::LastStand, scene: nil, until: begin + remaining };
        notices.resume_after_transition(card, begin + Duration::from_secs(1));
        if i < 2 {
            let (Notice::LastStand, left) = notices.queued.pop_front().unwrap() else { panic!() };
            assert_eq!(left, Duration::from_secs(2 - i));
            remaining = left;
        }
    }
    assert!(matches!(notices.queued.pop_front(), Some((Notice::CollectorEgg, DISPLAY_TIME))));
    assert!(notices.queued.is_empty());
}

pub(super) fn before_draw(env: &mut Environment, director: id, imp: GuestFunction) {
    if !matches!(imp.addr_with_thumb_bit(), 0x65b0d | 0x300a9) {
        return;
    }
    // The challenge board queries each row twice in the same update. Only
    // immutable Rust catalog data may outlive that update.
    env.objc.expedition_templates = None;
    let state = &env.objc.expedition_notices;
    if state.showing.is_none()
        && (state.queued.is_empty() || state.ready_at.is_some_and(|ready| ready > Instant::now()))
    {
        return;
    }
    let regs = *env.cpu.regs();
    let flags = env.cpu.cpsr();
    draw_notice(env, director);
    *env.cpu.regs_mut() = regs;
    env.cpu.set_cpsr(flags);
}

fn covers_notice(class: &str) -> bool {
    matches!(class, "ChainedTextLabel" | "PagedNodeDisplay" | "Scale9Popup"
        | "PopupMenu" | "ItemListPopup" | "MultiItemLootNode" | "MonsterHatchPopup"
        | "HIMonsterXpGainNode" | "MonsterJoinNode")
}

// The director visits its notification node *after* the running scene, even
// above children with a very high z order. In 2.02, dialogue and loot are
// either directly on this layer or inside its single CCNode container.
fn blocking_overlay(env: &mut Environment, node: id, root: bool) -> bool {
    if node == nil { return false; }
    let visible: bool = msg![env; node visible];
    if !visible { return false; }
    let nodes: id = msg![env; node children];
    if nodes == nil { return false; }
    let count: u32 = msg![env; nodes count];
    for i in 0..count {
        let child: id = msg![env; nodes objectAtIndex:i];
        match hunter_battle_ai::class_name(env, child) {
            Some("CCNode") if root => {
                if blocking_overlay(env, child, false) { return true; }
            }
            Some(name) if covers_notice(name) => {
                let shown: bool = msg![env; child visible];
                if shown { return true; }
            }
            _ => {}
        }
    }
    false
}

#[test]
fn dialogue_and_loot_hold_the_current_notice_without_skipping_the_next() {
    let start = Instant::now();
    let mut notices = Notices::default();
    let card = VisibleNotice { notice: Notice::LastStand, scene: nil, until: start + DISPLAY_TIME };
    notices.queued.push_back((Notice::CollectorEgg, DISPLAY_TIME));
    notices.resume_after_transition(card, start + Duration::from_millis(350));
    for (n, class) in ["ChainedTextLabel", "PagedNodeDisplay", "Scale9Popup"].iter().enumerate() {
        let now = start + Duration::from_secs(2 + 5 * n as u64);
        assert!(covers_notice(class));
        notices.wait_for_popup(now);
        assert_eq!(notices.ready_at, Some(now + POPUP_RECHECK));
        assert_eq!(notices.queued.len(), 2);
    }
    assert!(!covers_notice("CCNode"));
    assert!(!covers_notice("CCSprite"));
    let Some((Notice::LastStand, time)) = notices.queued.pop_front() else { panic!() };
    assert_eq!(time, Duration::from_millis(2650));
    assert!(matches!(notices.queued.pop_front(), Some((Notice::CollectorEgg, DISPLAY_TIME))));
}

fn draw_notice(env: &mut Environment, director: id) {
    let scene: id = msg![env; director runningScene];
    let now = Instant::now();
    let overlay: id = msg![env; director notificationNode];
    let blocked = blocking_overlay(env, overlay, true);
    if let Some(visible) = env.objc.expedition_notices.showing.take() {
        if !blocked && visible.scene == scene && visible.until > now {
            env.objc.expedition_notices.showing = Some(visible);
            return;
        }
        let previous_scene = visible.scene;
        () = msg![env; previous_scene removeChildByTag:NOTICE_TAG cleanup:true];
        () = msg![env; previous_scene release];
        env.objc.expedition_notices.resume_after_transition(visible, now);
    }
    if blocked {
        env.objc.expedition_notices.wait_for_popup(now);
        return;
    }
    if scene == nil || hunter_battle_ai::class_name(env, scene).is_some_and(|name| name.starts_with("CCTransition"))
        || env.objc.expedition_notices.ready_at.is_some_and(|ready| ready > now)
    {
        return;
    }
    let Some((notice, remaining)) = env.objc.expedition_notices.queued.pop_front() else { return };
    show_notice(env, director, scene, notice, remaining < DISPLAY_TIME);
    let retained: id = msg![env; scene retain];
    env.objc.expedition_notices.showing = Some(VisibleNotice {
        notice, scene: retained, until: now + remaining,
    });
}

fn show_notice(env: &mut Environment, director: id, scene: id, notice: Notice, resuming: bool) {
    let text = preferred_text(env);
    let size: CGSize = msg![env; director winSize];
    let font = get_static_str(env, "Helvetica");
    let title_size = (size.width * 0.021).clamp(11.0, 25.0);
    let (heading, title) = match notice {
        Notice::Achievement(index) => (Some(text.unlocked.as_str()), text.achievement(index).0),
        Notice::LastStand => (None, text.last_stand.as_str()),
        Notice::CollectorEgg => (None, super::expedition_reward_menu::locale(env).earned.as_str()),
        Notice::Endurance => (None, super::expedition_reward_menu::locale(env).endurance_won.as_str()),
    };
    let name = get_static_str(env, title);
    let title: id = msg_class![env; CCLabelTTF labelWithString:name fontName:font fontSize:title_size];
    let heading: id = heading.map_or(nil, |heading| {
        let name = get_static_str(env, heading);
        msg_class![env; CCLabelTTF labelWithString:name fontName:font fontSize:(title_size * 0.72)]
    });
    let title_bounds: CGSize = msg![env; title contentSize];
    let heading_bounds: CGSize = if heading == nil {
        CGSize { width: 0.0, height: 0.0 }
    } else {
        msg![env; heading contentSize]
    };
    let padding = title_size * 0.6;
    let icon_size = title_size * 1.15;
    let width = title_bounds.width.max(heading_bounds.width) + icon_size + padding * 3.0;
    let height = (title_bounds.height + heading_bounds.height).max(icon_size) + padding * 2.0;
    let color = u32::from_le_bytes([35, 29, 22, 242]);
    let card: id = msg_class![env; CCLayerColor layerWithColor:color width:width height:height];
    let left = padding * 2.0 + icon_size;
    () = msg![env; title setPosition:(CGPoint { x: left + title_bounds.width * 0.5,
        y: padding + title_bounds.height * 0.5 })];
    () = msg![env; card addChild:title];
    if heading != nil {
        () = msg![env; heading setPosition:(CGPoint { x: left + heading_bounds.width * 0.5,
            y: height - padding - heading_bounds.height * 0.5 })];
        () = msg![env; card addChild:heading];
    }
    let asset = get_static_str(env, "largeRarityStar-hd.png");
    let icon: id = msg_class![env; CCSprite spriteWithFile:asset];
    if icon != nil {
        let bounds: CGSize = msg![env; icon contentSize];
        if bounds.width.max(bounds.height) > 0.0 {
            () = msg![env; icon setScale:(icon_size / bounds.width.max(bounds.height))];
        }
        () = msg![env; icon setPosition:(CGPoint { x: padding + icon_size * 0.5, y: height * 0.5 })];
        () = msg![env; card addChild:icon];
    }
    () = msg![env; card setPosition:(CGPoint { x: size.width - width - padding, y: size.height * 0.89 - height })];
    () = msg![env; scene addChild:card z:2000i32 tag:NOTICE_TAG];
    if env.options.capture_frames && !resuming {
        log!("Expansion statistics: showing notice {}", to_rust_string(env, name));
    }
}

fn preferred_text(env: &mut Environment) -> &'static Text {
    let languages: id = msg_class![env; NSLocale preferredLanguages];
    let count: u32 = msg![env; languages count];
    for index in 0..count {
        let language: id = msg![env; languages objectAtIndex:index];
        if let Some(text) = supported_text_for(&to_rust_string(env, language)) {
            return text;
        }
    }
    english()
}

pub(super) fn register_menu_touch(env: &mut Environment, menu: id, imp: GuestFunction) -> bool {
    hunter_silver_exchange::register_tagged_menu_touch(env, menu, imp, MENU_TAG)
}

pub(super) fn creates_map_scene(imp: GuestFunction) -> bool {
    matches!(imp.addr_with_thumb_bit(), WORLD_SCENE | TOWN_SCENE)
}

pub(super) fn install_button(env: &mut Environment, scene: id, town: id) {
    if scene == nil || !hunter_battle_ai::compatible(env) {
        return;
    }
    let existing: id = msg![env; scene getChildByTag:MENU_TAG];
    if existing != nil {
        return;
    }
    let class = ObjC::read_isa(scene, &env.mem);
    let metaclass = ObjC::read_isa(class, &env.mem);
    let open = hunter_silver_exchange::register_action(
        env, metaclass, OPEN, b"v12@0:4@8",
        &(show_statistics as fn(&mut Environment, id, SEL, id)),
    );
    let open_achievements = hunter_silver_exchange::register_action(
        env, metaclass, OPEN_ACHIEVEMENTS, b"v12@0:4@8",
        &(show_achievements as fn(&mut Environment, id, SEL, id)),
    );
    hunter_silver_exchange::register_action(env, metaclass, SHOW_ACHIEVEMENT, b"v12@0:4@8",
        &(show_achievement as fn(&mut Environment, id, SEL, id)));
    hunter_silver_exchange::register_action(env, metaclass, CLOSE_ACHIEVEMENTS, b"v12@0:4@8",
        &(close_achievements as fn(&mut Environment, id, SEL, id)));
    hunter_silver_exchange::register_action(env, metaclass, CHANGE_PAGE, b"v12@0:4@8",
        &(change_page as fn(&mut Environment, id, SEL, id)));
    let director: id = msg_class![env; CCDirector sharedDirector];
    let size: CGSize = msg![env; director winSize];
    let text = preferred_text(env);
    let button = menu_button(env, class, open, text.stats.as_str(), size);
    let items: id = msg_class![env; NSMutableArray arrayWithObject:button];
    let achievements = menu_button(env, class, open_achievements, text.heading.as_str(), size);
    () = msg![env; achievements setPosition:(CGPoint { x: -size.width * 0.175, y: 0.0 })];
    () = msg![env; items addObject:achievements];
    super::expedition_reward_menu::add_orlen_button(env, town, class, items, size);
    if town != nil && expedition_challenges::available(env, town) {
        let replay = hunter_silver_exchange::register_action(
            env, metaclass, expedition_challenges::REPLAY, b"v12@0:4@8",
            &(expedition_challenges::replay as fn(&mut Environment, id, SEL, id)),
        );
        let item = menu_button(env, class, replay, text.convoy_replay.as_str(), size);
        () = msg![env; item setPosition:(CGPoint { x: -size.width * 0.365, y: 0.0 })];
        () = msg![env; items addObject:item];
    }
    let menu: id = msg_class![env; CCMenu menuWithArray:items];
    () = msg![env; menu setPosition:(CGPoint { x: size.width * 0.48, y: size.height * 0.955 })];
    () = msg![env; scene addChild:menu z:20i32 tag:MENU_TAG];
}

fn menu_button(env: &mut Environment, class: id, action: SEL, title: &'static str, size: CGSize) -> id {
    let name = get_static_str(env, title);
    let button: id = msg_class![env; CCMenuItemFont itemWithString:name target:class selector:action];
    () = msg![env; button setFontSize:((size.width * 0.022).round() as u32)];
    let bounds: CGSize = msg![env; button contentSize];
    let padding = size.height * 0.012;
    let color = u32::from_le_bytes([55, 33, 18, 245]);
    let background: id = msg_class![env; CCLayerColor layerWithColor:color
        width:(bounds.width + 2.0 * padding) height:(bounds.height + padding)];
    () = msg![env; background setPosition:(CGPoint { x: -padding, y: -padding * 0.5 })];
    () = msg![env; button addChild:background z:(-1i32)];
    button
}

fn records(env: &mut Environment, save: id) -> Progress {
    let mut progress = expedition_progress::read(env, save).unwrap_or_default();
    if progress.tile_goal == 0 {
        if let Some(map) = expedition_progress::map(env) {
            progress.discover(&map, []);
        }
    }
    progress
}

fn show_statistics(env: &mut Environment, _class: id, _selector: SEL, _item: id) {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let text = preferred_text(env);
    let defeats = DEFEAT_KEYS.into_iter()
        .map(|key| u64::from(hunter_defeats::read_counter(env, save, key)))
        .sum();
    let highest_hit = hunter_defeats::read_counter(env, save, HIGHEST_HIT_KEY);
    let progress = records(env, save);
    let stats = hunter_defeats::read_statistics(env, save)
        .map(|stats| stats.report(Some(highest_hit), 0, &progress));
    popup(env, text.stats.as_str(), popup_body(text, defeats, highest_hit, &progress, stats.as_ref()), text.close.as_str());
    if env.options.capture_frames {
        log!("Expansion statistics popup opened");
    }
}

fn popup_body(text: &Text, defeats: u64, highest_hit: u32, progress: &Progress, stats: Option<&Value>) -> String {
    let hit_value = if highest_hit == 0 { "–".to_owned() } else { highest_hit.to_string() };
    let (visited, goal, _) = progress.rows()[0];
    let coverage = fraction(visited, (goal != 0).then_some(goal));
    let mut body = format!("{}  {defeats}\n{}  {hit_value}\n{}  {coverage}",
        text.defeats, text.hit, text.visited);
    let Some(stats) = stats else {
        return format!("{body}\n{}", text.unavailable);
    };
    let tile = &stats["most_farmed_tile"];
    let farmed_value = if tile.is_null() {
        "–".to_owned()
    } else {
        format!("{} / {}  ({}×)", tile["x"], tile["y"], tile["encounters"])
    };
    body.push_str(&format!(
        "\n{}  {}  ·  {}  {}\n{}  {}  ·  {}  {}\n{}  {farmed_value}",
        text.encounters, stats["encounters"], text.battle_tiles, stats["unique_tiles"],
        text.wins, stats["wins"], text.retreats, stats["retreats"], text.farmed,
    ));
    body
}

fn fraction(progress: u64, goal: Option<u64>) -> String {
    let goal = goal.map_or_else(|| "–".to_owned(), |goal| goal.to_string());
    format!("{progress}/{goal}")
}

fn popup(env: &mut Environment, title: &'static str, message: String, close: &'static str) {
    let message = from_rust_string(env, message);
    let message = autorelease(env, message);
    let title = get_static_str(env, title);
    let close = get_static_str(env, close);
    let _: id = msg_class![env; MonsterHatchPopup showPopupWithTitle:title message:message closeButtonName:close];
}

fn label(env: &mut Environment, scene: id, value: &str, position: CGPoint, font_size: f32, color: [u8; 3]) {
    let value = from_rust_string(env, value.to_owned());
    let value = autorelease(env, value);
    let font = get_static_str(env, "Helvetica");
    let label: id = msg_class![env; CCLabelTTF labelWithString:value fontName:font fontSize:font_size];
    let color = u32::from_le_bytes([color[0], color[1], color[2], 0]);
    () = msg![env; label setColor:color];
    () = msg![env; label setPosition:position];
    () = msg![env; scene addChild:label z:1i32];
}

fn show_achievements(env: &mut Environment, class: id, _selector: SEL, _item: id) {
    present_achievements(env, class, 0, true);
}

fn change_page(env: &mut Environment, class: id, _selector: SEL, item: id) {
    let page: u32 = msg![env; item tag];
    present_achievements(env, class, page as usize, false);
}

fn present_achievements(env: &mut Environment, class: id, page: usize, open: bool) {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let highest_hit = hunter_defeats::read_counter(env, save, HIGHEST_HIT_KEY);
    let knockouts = hunter_defeats::read_counter(env, save, MOST_KNOCKOUTS_KEY);
    let mut progress = records(env, save);
    progress.endgame = expedition_milestones::campaign(env, save);
    let report = hunter_defeats::read_statistics(env, save).unwrap_or_default()
        .report(Some(highest_hit), knockouts, &progress);
    let rows = report["achievements"].as_array().unwrap();
    let page_count = rows.len().div_ceil(PAGE_SIZE);
    if page >= page_count { return; }
    let unlocked = rows.iter().filter(|entry| entry["unlocked"] == true).count();
    let text = preferred_text(env);
    let director: id = msg_class![env; CCDirector sharedDirector];
    let size: CGSize = msg![env; director winSize];
    let scene: id = msg_class![env; CCScene node];
    let shade = u32::from_le_bytes([26, 22, 18, 255]);
    let backdrop: id = msg_class![env; CCLayerColor layerWithColor:shade width:(size.width) height:(size.height)];
    () = msg![env; scene addChild:backdrop];
    let cream = [255, 242, 217];
    let soft = [212, 194, 170];
    let middle = size.width * 0.5;
    label(env, scene, &format!("{}  {unlocked}/{}", text.heading, rows.len()),
        CGPoint { x: middle, y: size.height * 0.917 }, size.height * 0.057, cream);
    label(env, scene, text.help.as_str(), CGPoint { x: middle, y: size.height * 0.845 },
        size.height * 0.029, soft);
    let items: id = msg_class![env; NSMutableArray array];
    let detail = env.objc.lookup_selector(SHOW_ACHIEVEMENT).unwrap();
    let close = env.objc.lookup_selector(CLOSE_ACHIEVEMENTS).unwrap();
    let skip = page * PAGE_SIZE;
    for (position, row) in rows.iter().skip(skip).take(PAGE_SIZE).enumerate() {
        let index = skip + position;
        let x = size.width * if position % 2 == 0 { 0.265 } else { 0.735 };
        let y = size.height * (0.735 - (position / 2) as f32 * 0.114);
        let plate = u32::from_le_bytes([59, 45, 34, 255]);
        let plate_width = size.width * 0.432;
        let plate_height = size.height * 0.099;
        let panel: id = msg_class![env; CCLayerColor layerWithColor:plate width:plate_width height:plate_height];
        () = msg![env; panel setPosition:(CGPoint { x: x - plate_width * 0.5, y: y - plate_height * 0.5 })];
        () = msg![env; scene addChild:panel];
        let title = get_static_str(env, text.achievement(index).0);
        let item: id = msg_class![env; CCMenuItemFont itemWithString:title target:class selector:detail];
        () = msg![env; item setFontSize:((size.height * 0.037).round() as u32)];
        let bounds: CGSize = msg![env; item contentSize];
        if bounds.width > plate_width * 0.91 {
            () = msg![env; item setScale:(plate_width * 0.91 / bounds.width)];
        }
        () = msg![env; item setTag:(index as i32)];
        () = msg![env; item setPosition:(CGPoint { x, y: y + size.height * 0.018 })];
        () = msg![env; items addObject:item];
        let value = fraction(row["progress"].as_u64().unwrap_or(0), row["goal"].as_u64());
        let earned = row["unlocked"] == true;
        let color = if earned { [255, 202, 103] } else { soft };
        label(env, scene, &value, CGPoint { x, y: y - size.height * 0.024 }, size.height * 0.026, color);
    }
    let back = menu_button(env, class, close, text.close.as_str(), size);
    () = msg![env; back setPosition:(CGPoint { x: middle, y: size.height * 0.065 })];
    () = msg![env; items addObject:back];
    super::expedition_reward_menu::add_open_button(env, class, items, size, 0.88, 0.065);
    let page_action = env.objc.lookup_selector(CHANGE_PAGE).unwrap();
    let options = [
        (page.checked_sub(1), "‹", 0.29),
        (Some(page + 1).filter(|&next| next < page_count), "›", 0.71),
    ];
    for (target_page, caption, x) in options {
        let Some(target_page) = target_page else { continue; };
        let item = menu_button(env, class, page_action, caption, size);
        () = msg![env; item setTag:(target_page as i32)];
        () = msg![env; item setPosition:(CGPoint { x: size.width * x, y: size.height * 0.065 })];
        () = msg![env; items addObject:item];
    }
    label(env, scene, &format!("{}/{}", page + 1, page_count),
        CGPoint { x: middle, y: size.height * 0.111 }, size.height * 0.022, soft);
    let menu: id = msg_class![env; CCMenu menuWithArray:items];
    () = msg![env; menu setPosition:(CGPoint { x: 0.0, y: 0.0 })];
    () = msg![env; scene addChild:menu z:20i32 tag:MENU_TAG];
    if open {
        () = msg![env; director pushScene:scene];
    } else {
        () = msg![env; director replaceScene:scene];
    }
    if env.options.capture_frames {
        log!("Expansion achievements screen opened, page {}/{}", page + 1, page_count);
    }
}

fn show_achievement(env: &mut Environment, _class: id, _selector: SEL, item: id) {
    let index: u32 = msg![env; item tag];
    if index as usize >= ACHIEVEMENT_COUNT { return; }
    let text = preferred_text(env);
    let (name, condition) = text.achievement(index as usize);
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let mut progress = records(env, save);
    progress.endgame = expedition_milestones::campaign(env, save);
    let unlocked = expedition_milestones::unlocked(env, save, &progress);
    let has_badge = unlocked & (1 << index) != 0;
    let status = if has_badge { &text.unlocked } else { &text.in_progress };
    let achievement = crate::hunter_statistics::achievement_id(index as usize);
    let mut message = if achievement == "completionist" {
        let (owned, species, casper, challenges) = progress.endgame.collection_counts();
        let other_awards = (unlocked & ((1 << index) - 1)).count_ones();
        format!("{condition}\n\n{} {other_awards}/{index}\n{} {owned}/{species}\n{} {casper}/{challenges}\n\n{status}",
            text.other_awards, text.collection, text.casper)
    } else {
        format!("{condition}\n\n{status}")
    };
    if let Some(prize) = super::expedition_reward_menu::achievement_prize(env, achievement) {
        message.push_str("\n\n");
        message.push_str(&prize);
    }
    popup(env, name, message, text.close.as_str());
    if env.options.capture_frames {
        log!("Expansion achievement details opened: {achievement}");
    }
}

fn close_achievements(env: &mut Environment, _class: id, _selector: SEL, _item: id) {
    let director: id = msg_class![env; CCDirector sharedDirector];
    () = msg![env; director popScene];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hunter_statistics::Statistics;

    #[test]
    fn statistics_reports_current_save_and_exploration_separately() {
        let mut stats = Statistics::default();
        assert!(stats.start("over-26x109"));
        let progress = crate::expedition_achievements::Progress::default();
        let body = popup_body(supported_text_for("de-DE").unwrap(), 3, 505, &progress, Some(&stats.report(Some(505), 3, &progress)));
        assert!(body.contains("Teamniederlagen  3"));
        assert!(body.contains("Stärkster Treffer (HP)  505"));
        assert!(body.contains("Feld mit den meisten Kämpfen"));
        assert!(body.contains("26 / 109  (1×)"));
        assert!(body.contains("Besuchte Oberweltfelder  0/–"));
        assert!(!body.contains("Erfolge"));
    }
}
