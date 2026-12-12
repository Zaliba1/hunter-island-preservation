// SPDX-License-Identifier: MPL-2.0
//! Victory accounting for Hunter Island 2.02. Keep the game's job updates,
//! evolution checks and popup rows on the same path for both groups.
use super::{hunter_battle_ai, id, msg, msg_class, nil, objects, progression, Rewards,
    AWARD_BATTLE_XP, AWARD_XP, XP_POPUP};
use crate::cpu::Cpu;
use crate::frameworks::foundation::ns_string::{get_static_str, to_rust_string};
use crate::Environment;

#[derive(Default)]
pub(super) struct BattleExperience {
    pub(super) enabled: bool,
    pub(super) opponents: Vec<(u32, u32)>,
    percent: u32,
    training: Option<u32>,
    classic_target: Option<u32>,
    budget: Option<u32>,
    adventure: bool,
    reference: Option<u32>,
    collecting: bool,
    active: usize,
    reserve_jobs: Vec<id>,
    pool: Option<u32>,
    awarded: u32,
}

fn expansion_rate(expedition: bool, vulcarex: bool, tiamat: bool) -> u32 {
    if !expedition || tiamat { 100 } else if vulcarex { 15 } else { 50 }
}


// Map the shared story markers to the lower, unscaled campaign levels.
// This lookup is read-only and never writes a Roguelike property to a classic save.
fn classic_target(milestone: u32) -> u32 {
    match milestone {
        76.. => 64, 66.. => 60, 55.. => 48, 53.. => 43, 50.. => 38,
        44.. => 35, 41.. => 32, 33.. => 26, 26.. => 22, 23.. => 20,
        19.. => 18, 13.. => 12, 6.. => 7, _ => 1,
    }
}

fn expedition_key(env: &mut Environment, battle: id) -> Option<String> {
    if !env.options.zalibas_expansion { return None; }
    let key: id = msg![env; battle questKey];
    if key == nil { return None; }
    let key = to_rust_string(env, key);
    key.starts_with("Expedition.Hi").then(|| key.to_string())
}

fn eligible(env: &mut Environment, monster: id) -> bool {
    if hunter_battle_ai::class_name(env, monster) != Some("Monster") { return false; }
    let summoned: bool = msg![env; monster summoned];
    let dead: bool = msg![env; monster dead];
    let hp: i32 = msg![env; monster hp];
    !summoned && !dead && hp > 0
}

fn initial(env: &mut Environment) -> BattleExperience {
    let save: id = msg_class![env; UserSavedData sharedInstance];
    let completed: id = msg![env; save completedQuests];
    let battle: id = msg_class![env; Battle sharedInstance];
    let key = expedition_key(env, battle);
    let expedition = key.is_some();
    let budget = key.as_deref().and_then(crate::expansion::balance::formation)
        .and_then(|f| f.budget(env.options.hunter_roguelike, env.options.hunter_hardmode_v6));
    let scale = get_static_str(env, "Aurandal.SearchForTheScale");
    let end = get_static_str(env, "Priory.DefeatTiamat");
    let vulcarex: bool = msg![env; completed containsObject:scale];
    let tiamat: bool = msg![env; completed containsObject:end];
    let training = env.objc.hunter_roguelike.rescue.training;
    let suppressed = (env.options.hunter_roguelike && env.objc.hunter_roguelike.rewards == Rewards::Wild && training.is_none())
        || super::hunter_additional_arena::practice_active(env);
    let percent = if suppressed { 0 } else if training.is_some() { 50 }
        else { expansion_rate(expedition, vulcarex, tiamat) };
    let classic_target = (!env.options.hunter_roguelike && matches!(percent, 15 | 50))
        .then(|| classic_target(progression::campaign_level(env, save, 0)));
    let adventure = env.options.hunter_roguelike && env.objc.hunter_roguelike.rewards == Rewards::Story;
    let reference = (adventure && !tiamat).then(|| progression::plot_level(env, save).max(1));
    if env.options.capture_frames {
        log!("Hunter XP victory: {percent}% adventure={adventure} plot={reference:?} expedition={expedition} target={classic_target:?} budget={budget:?}");
    }
    BattleExperience {
        enabled: env.options.hunter_roguelike || env.options.hunter_xp_share || percent != 100 || budget.is_some(),
        percent, training, classic_target, budget, adventure, reference, ..Default::default()
    }
}

// For small benches one reserve weighs half a participant. Larger benches
// share a fixed quarter. Apply individual level adjustments only afterwards.
fn share(active: usize, reserves: usize, reserve: bool) -> f64 {
    let a = active as f64;
    let r = reserves as f64;
    let bench = (r / (2.0 * a + r)).min(0.25);
    if reserve { bench / r } else { (1.0 - bench) / a }
}

fn native_factor(level: u32, opponents: &[(u32,u32)]) -> f64 {
    if opponents.is_empty() { return 1.0; }
    let mean = opponents.iter().map(|&(l,_)| l as f64).sum::<f64>() / opponents.len() as f64;
    ((mean + 5.0) / level.max(1) as f64).min(1.0)
}

fn adventure_factor(level: u32, reference: Option<u32>, opponents: &[(u32,u32)]) -> f64 {
    let mut total = 0.0_f64;
    let mut deficit = 0.0_f64;
    for &(enemy, xp) in opponents {
        total += xp as f64;
        deficit += xp as f64 * enemy.saturating_sub(level) as f64;
    }
    let (limit, rate, brake) = match reference {
        Some(plot) => (plot.saturating_sub(level).min(15) as f64, 0.10,
            (1.0 - level.saturating_sub(plot + 3) as f64 * 0.075).max(0.25)),
        // No story brake in the postgame. Keep the old 7.5% rate,
        // with the general ceiling for extreme boss gaps.
        None => (20.0, 0.075, 1.0),
    };
    let bonus = (deficit / total.max(1.0)).min(limit) * rate;
    (1.0 + bonus) * native_factor(level, opponents).min(brake)
}

impl BattleExperience {
    fn record_pool(&mut self, raw: u32) {
        // Never turn a battle without a reward into an XP source.
        self.pool = Some(if raw == 0 { 0 } else { self.budget.unwrap_or(raw) });
    }

    // Only the recipient can qualify for catch-up. Split the raw pool first
    // so an underlevelled reserve cannot change the party's base rate.
    fn recipient_percent(&self, level: u32) -> f64 {
        let base = f64::from(self.percent);
        let gap = self.classic_target.unwrap_or(0).saturating_sub(level).min(8);
        base + (100.0 - base) * f64::from(gap) / 8.0
    }

    fn points(&self, native: u32, level: u32, reserve: bool, rogue: bool) -> u32 {
        if self.percent == 0 || self.training.is_some_and(|cap| level >= cap) { return 0; }
        let factor = native_factor(level, &self.opponents);
        let redistribution = self.pool.filter(|_| self.active > 0 && (self.adventure || self.percent < 100 || self.budget.is_some() || !self.reserve_jobs.is_empty()));
        let base = match redistribution {
            Some(pool) => pool as f64 * share(self.active, self.reserve_jobs.len(), reserve),
            None => native as f64 / factor, // native already includes its own penalty
        };
        let percent = self.recipient_percent(level);
        let pool = base * percent / 100.0;
        if self.adventure {
            return (pool * adventure_factor(level, self.reference, &self.opponents) + 1e-8) as u32;
        }
        let scaled = if redistribution.is_some() {
            (pool * factor + 1e-8) as u32
        } else {
            (native as f64 * percent / 100.0 + 1e-8) as u32
        };
        if rogue && self.training.is_none() { progression::experience(scaled, 1, level, &self.opponents) } else { scaled }
    }
}

// Only replace the temporary array read by the victory routine. Never append
// to the actual fighting team. The guest has already copied deadMembers.
fn recipients(env: &mut Environment, team: id) -> id {
    let living: id = msg![env; team monsterMembers];
    let fallen: id = msg![env; team deadMembers];
    let bench: id = msg![env; team replacements];
    let mut seen = std::collections::HashSet::new();
    let mut active = 0;
    for monster in objects(env, living).into_iter().chain(objects(env, fallen)) {
        seen.insert(monster);
        let summoned: bool = msg![env; monster summoned];
        if !summoned { active += 1; }
    }
    env.objc.hunter_roguelike.experience.active = active;
    if active == 0 || !env.options.hunter_xp_share { return living; }
    let result: id = msg_class![env; NSMutableArray arrayWithArray:living];
    let mut reserve_jobs = Vec::new();
    for monster in objects(env, bench) {
        if !seen.insert(monster) || !eligible(env, monster) { continue; }
        let jobs: id = msg![env; monster jobs];
        let job: id = msg![env; jobs firstObject];
        if job == nil || reserve_jobs.contains(&job) { continue; }
        reserve_jobs.push(job);
        let _: () = msg![env; result addObject:monster];
    }
    if env.options.capture_frames {
        log!("Hunter XP sharing: {active} participants, {} reserves", reserve_jobs.len());
    }
    let state = &mut env.objc.hunter_roguelike.experience;
    state.reserve_jobs = reserve_jobs;
    result
}

pub(super) fn before(env: &mut Environment, receiver: id, address: u32) -> bool {
    if address != AWARD_BATTLE_XP && !env.objc.hunter_roguelike.experience.enabled { return false; }
    let lr = env.cpu.regs()[Cpu::LR];
    match (address,lr) {
        (AWARD_BATTLE_XP, _) if hunter_battle_ai::compatible(env) => {
            let regs = *env.cpu.regs();
            let flags = env.cpu.cpsr();
            env.objc.hunter_roguelike.experience = initial(env);
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
        }
        (0x86645, 0x16ed97) if env.objc.hunter_roguelike.experience.percent > 0 && (env.options.hunter_xp_share
            || env.objc.hunter_roguelike.experience.adventure || env.objc.hunter_roguelike.experience.percent < 100
            || env.objc.hunter_roguelike.experience.budget.is_some())
            && !env.objc.hunter_roguelike.experience.collecting => {
            let regs = *env.cpu.regs();
            let flags = env.cpu.cpsr();
            env.objc.hunter_roguelike.experience.collecting = true;
            let list = recipients(env, receiver);
            env.objc.hunter_roguelike.experience.collecting = false;
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
            env.cpu.regs_mut()[0] = list.to_bits();
            return true;
        }
        // At -[Battle rewardKeyToUse], r11 contains the total including
        // breeder bonuses. The game's own reward eligibility still runs.
        (_, 0x16ef19) => {
            env.objc.hunter_roguelike.experience.record_pool(env.cpu.regs()[11]);
        }
        (AWARD_XP, 0x16f1a7) => {
            let regs = *env.cpu.regs();
            let flags = env.cpu.cpsr();
            let level: u32 = msg![env; receiver level];
            // Use this job's own XP curve (including its penalty). Training
            // never grants more than the remaining XP to the next level.
            let room = if env.objc.hunter_roguelike.experience.training.is_some_and(|cap| level < cap) {
                let cost: u32 = msg![env; receiver xpCostOfNextLevel];
                let earned: u32 = msg![env; receiver xpThisLevel];
                cost.saturating_sub(earned)
            } else { u32::MAX };
            *env.cpu.regs_mut() = regs;
            env.cpu.set_cpsr(flags);
            let state = &mut env.objc.hunter_roguelike.experience;
            let reserve = state.reserve_jobs.contains(&receiver);
            let amount = state.points(regs[2], level, reserve, env.options.hunter_roguelike).min(room);
            state.awarded = state.awarded.saturating_add(amount);
            env.cpu.regs_mut()[2] = amount;
            if env.options.capture_frames {
                log!("Hunter XP: {} -> {amount} (level {level}, reserve={reserve}, pool={:?}, opponents {:?})",
                    regs[2], state.pool, state.opponents);
            }
        }
        (XP_POPUP, 0x16f429) => {
            env.cpu.regs_mut()[3] = env.objc.hunter_roguelike.experience.awarded.min(i32::MAX as u32);
        }
        _ => {}
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeat_field_training_respects_caps_share_and_empty_pools() {
        let mut state = BattleExperience { active: 3, reserve_jobs: vec![nil; 3], pool: Some(2400),
            training: Some(75), percent: 50, opponents: vec![(74, 2400)], ..Default::default() };
        assert_eq!(state.points(0, 74, false, true), 300);
        assert_eq!(state.points(0, 74, true, true), 100);
        assert_eq!(state.points(0, 75, false, true), 0);
        assert_eq!(state.points(0, 85, true, true), 0);
        state.reserve_jobs.clear();
        assert_eq!(state.points(0, 74, false, true), 400);
        state.record_pool(0);
        assert_eq!(state.points(10, 74, false, true), 0);
    }

    #[test]
    fn classic_catch_up_is_individual_and_smooth() {
        let mut state = BattleExperience { active: 3, reserve_jobs: vec![nil; 3], pool: Some(3168),
            percent: 15, classic_target: Some(43), opponents: vec![(46, 3168)], ..Default::default() };
        assert_eq!(state.points(0, 50, false, false), 118);
        assert_eq!(state.points(0, 35, true, false), 264);
        assert_eq!(state.points(0, 36, true, false), 235);
        assert_eq!(state.recipient_percent(39), 57.5);
        assert_eq!(state.recipient_percent(43), 15.0);
        state.reserve_jobs.clear();
        assert_eq!(state.points(0, 50, false, false), 158);
        state.percent = 50;
        assert_eq!(state.points(0, 39, false, false), 792);
        assert_eq!(state.points(0, 1, false, false), 1056);
        state.pool = None;
        assert_eq!(state.points(1056, 39, false, false), 792);
    }

    #[test]
    fn shortened_battle_keeps_its_pool_even_without_sharing() {
        let mut state = BattleExperience { active: 3, percent: 100, budget: Some(6480),
            opponents: vec![(60, 360); 8], ..Default::default() };
        state.record_pool(2880);
        assert_eq!(state.points(960, 60, false, false), 2160);
        state.percent = 15;
        assert_eq!(state.points(960, 60, false, false), 324);
        state.record_pool(0);
        assert_eq!(state.points(0, 60, false, false), 0);
    }

    #[test]
    fn boss_bonus_tracks_plot_in_all_adventures() {
        let factor = |level| adventure_factor(level,Some(66),&[(99, 900)]);
        assert_eq!(factor(60), 1.6);
        assert_eq!(factor(66), 1.0);
        assert_eq!(factor(69), 1.0);
        assert_eq!(factor(75), 0.55);
        assert_eq!(factor(80), 0.25);
        assert_eq!(factor(10), 2.5);
        assert_eq!(adventure_factor(10,None,&[(99,100)]),2.5);
        assert_eq!(adventure_factor(75,None,&[(99,100)]),2.5);
        assert_eq!(adventure_factor(80,Some(66),&[(3,100)]),0.1);
        assert_eq!(adventure_factor(50,Some(66),&[(48,300),(60,100),(99,0)]),1.25);
    }
    #[test]
    fn stages_and_party_budgets() {
        assert_eq!(classic_target(53),43);
        assert_eq!(classic_target(66),60);
        assert_eq!(expansion_rate(false,true,false),100);
        assert_eq!(expansion_rate(true,false,false),50);
        assert_eq!(expansion_rate(true,true,false),15);
        assert_eq!(expansion_rate(true,true,true),100);
        for a in 1..=12 {
            for r in 1..=12 {
                let x = share(a,r,false);
                let y = share(a,r,true);
                assert!((x*a as f64 + y*r as f64 - 1.0).abs()<1e-10);
                assert!(y*r as f64 <= 0.25000001 && y <= 0.5*x + 1e-10);
            }
        }
        let mut state = BattleExperience { active:3, reserve_jobs:vec![nil;3], pool:Some(1200),
            percent:100, opponents:vec![(99,1200)], ..Default::default() };
        assert_eq!(state.points(200,66,false,false),300);
        assert_eq!(state.points(200,66,true,false),100);
        state.adventure=true;
        state.reference=Some(66);
        state.percent=15;
        assert_eq!(state.points(200,60,false,true),72);
        assert_eq!(state.points(200,60,true,true),24);
        state.reserve_jobs.clear();
        assert_eq!(state.points(400,60,false,true),96);
        state.percent=0;
        assert_eq!(state.points(500,1,false,true),0);
        state.percent=100;
        state.pool=Some(0);
        assert_eq!(state.points(0,60,false,true),0);
    }
}

