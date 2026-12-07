// SPDX-License-Identifier: MPL-2.0
import { buildBattleContent } from '@browser/import/battle-content.mjs';
import { createTeamBattle, teamStats } from '@browser/engine/team-battle.mjs';
import { rankHardmodeTeamActions, rankLastAttacks } from '@browser/engine/team-ai.mjs';
import { chooseSearchTeamAction } from '@browser/engine/team-search.mjs';
import { EVOLVED_HARDMODE_WEIGHTS, EVOLVED_HARDMODE_V2_SEARCH, EVOLVED_HARDMODE_V3, EVOLVED_HARDMODE_V6 } from '@browser/engine/evolved-hardmode.mjs';
import { combatSkillOptions } from '@browser/engine/combat-skills.mjs';

let model;
const profiles = {
  V2: { weights: EVOLVED_HARDMODE_WEIGHTS, search: EVOLVED_HARDMODE_V2_SEARCH },
  V3: EVOLVED_HARDMODE_V3,
  V6: EVOLVED_HARDMODE_V6,
};
globalThis.hunterAiLoad = text => {
  const content = buildBattleContent(JSON.parse(text));
  const monsters = new Map(content.monsters.map(monster => [monster.id, monster]));
  // Most of the catalog never takes the field in a session. Compile each
  // monster's plans on first use, including replacements and summons.
  const plans = new Map();
  const skillPlans = {
    get(id) {
      if (!plans.has(id)) plans.set(id, combatSkillOptions(monsters.get(id), content.catalog, { statuses: true }));
      return plans.get(id);
    },
  };
  model = { monsters, skillPlans, catalog: content.catalog, legacy: content.legacy };
  return 'ok';
};

function assemble(snapshot) {
  const { monsters } = model;
  const [player, enemy] = snapshot.teams;
  const reserve = team => [...team.active.slice(3), ...team.reserve];
  const state = createTeamBattle({ player: player.active.slice(0, 3), enemy: enemy.active.slice(0, 3),
    playerReserve: reserve(player), enemyReserve: reserve(enemy), initialRolls: Array(player.active.slice(0, 3).length +
      enemy.active.slice(0, 3).length).fill(0x80000000), eventLimit: 16, catalog: model.catalog }, monsters);
  const live = new Map(snapshot.teams.flatMap(team => [...team.active, ...team.reserve]).map(member => [member.id, member]));
  const split = name => Object.fromEntries(snapshot.teams.map((team, index) => [index === 0 ? 'player' : 'enemy', team[name].map(m => m.id)]));
  state.activeIds = split('active');
  state.reserveIds = split('reserve');
  state.deadIds = { player: Array(player.dead).fill(null), enemy: Array(enemy.dead).fill(null) };
  state.actorId = snapshot.actorId;
  state.queue = { clock: 0, entries: snapshot.order.map(id => ({ id, time: live.get(id).wait })) };
  state.events = [];
  state.eventSequence = 0;
  state.allowRetreat = snapshot.allowRetreat;
  state.allowDelay = snapshot.version === 'V6';
  state.nativeIdleWaits = snapshot.idleWaits;
  for (const member of state.combatants) {
    const current = live.get(member.id);
    const { hp, stats, enteredAt, kills, hasteEffects, sleepEffects, guardEffects, poisonEffects, buffs, stunGifts, venomGifts,
      blockDeathUntil, nativeSlots } = current;
    Object.assign(member, { hp, maxHP: Math.max(hp, stats.MaxHP), enteredAt, kills, targetPriority: current.targetPriority ?? member.targetPriority,
      hasteEffects, sleepEffects, guardEffects, poisonEffects, buffs, stunGifts, venomGifts, blockDeathUntil, nativeSlots });
  }
  for (const member of state.combatants) {
    const current = live.get(member.id);
    const computed = teamStats(state, member, monsters);
    member.nativeStatDelta = Object.fromEntries(Object.entries(current.stats).map(([key, value]) => [key, value - computed[key]]));
  }
  return state;
}

function nativeMoves(actions, slots, lastAttack = false) {
  const moves = [], seen = new Set();
  for (const action of actions) {
    if (!action) continue;
    const { plan, targetIds } = action;
    if (plan.effect === 'delay') {
      moves.push({ kind: 'delay' });
      continue;
    }
    if (!/^usable[1-9]\d*$/.test(plan.slot)) continue;
    const slot = Number(plan.slot.slice(6));
    if (!slots.includes(slot)) continue;
    const key = JSON.stringify([slot, targetIds]);
    if (seen.has(key)) continue;
    seen.add(key);
    moves.push({ kind: 'ability', slot, targetIds, ...(lastAttack ? { lastAttack: true } : {}) });
  }
  return moves;
}

function decide(text, phase) {
  if (!model) throw new Error('AI catalog not initialized');
  const snapshot = JSON.parse(text);
  const state = assemble(snapshot);
  const { monsters, skillPlans, catalog, legacy } = model;
  const profile = profiles[snapshot.version];
  const rules = { catalog, legacy, statuses: true, weights: profile.weights, skillPlans, explain: false };

  if (phase === 'fallback') {
    const ranked = rankHardmodeTeamActions(state, monsters, rules);
    return JSON.stringify(nativeMoves(ranked.map(row => row.action), snapshot.slots));
  }
  // The host checks these attacks against the original game's targeting rules.
  // Only run the full search if there is no usable last attack.
  if (phase === 'preferred' && snapshot.roguelike && snapshot.version === 'V6') {
    const moves = nativeMoves(rankLastAttacks(state, monsters, rules), snapshot.slots, true);
    if (moves.length) return JSON.stringify(moves);
  }
  try {
    const selected = chooseSearchTeamAction(state, monsters, rules, profile.search);
    return JSON.stringify(nativeMoves([selected], snapshot.slots));
  } catch (error) {
    if (!snapshot.roguelike) throw error;
    return '[]';
  }
}

globalThis.hunterAiChoose = text => decide(text, 'preferred');
globalThis.hunterAiSearch = text => decide(text, 'search');
globalThis.hunterAiFallback = text => decide(text, 'fallback');
