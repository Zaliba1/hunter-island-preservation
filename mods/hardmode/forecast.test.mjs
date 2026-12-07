// SPDX-License-Identifier: MPL-2.0
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { forecastDamage, teamHit } from './browser-engine/engine/team-battle.mjs';
import { koProbability, SAMPLE_ROLLS } from './browser-engine/engine/team-ai.mjs';

const monsters = new Map([['a', { element: 'Water' }], ['b', { element: 'Fire' }]]);
const attacker = { id: 'a', monsterId: 'a', level: 35, hp: 650, side: 'enemy', Attack: 400, Magic: 310 };
const defender = { id: 'b', monsterId: 'b', level: 38, hp: 525, side: 'player', Defense: 110, Resist: 310 };
const attack = { kind: 'Attack', activation: 200, targetCount: 1 };
const rolls = [0, 1, ...SAMPLE_ROLLS, 0x7fffffff, 0x80000000, 0xfffffffe, 0xffffffff];

function compare(cache, a = {}, b = {}, plan = {}, extra = {}, legacy = false) {
  const source = { ...attacker, ...a }, target = { ...defender, ...b };
  const state = { combatants: [source, target], queue: { clock: 150, entries: [] }, ...extra };
  const options = { plan: { ...attack, ...plan }, legacy, statsFor: (_, member) => member };
  const forecast = forecastDamage(state, source, target, monsters, options, cache);
  const direct = randomUint32 => teamHit(state, source, target, monsters, { ...options, randomUint32 }).damage;
  assert.deepEqual(rolls.map(forecast), rolls.map(direct));
  assert.equal(koProbability(forecast, target.hp), koProbability(direct, target.hp));
}

test('forecasts reuse matching rolls and distinguish changes between branches', () => {
  const cache = new Map();
  compare(cache);
  compare(cache);
  assert.equal(cache.size, 1);
  compare(cache, { Attack: 220 });
  compare(cache, { level: 15 }, { level: 20 });
  compare(cache, {}, { hp: 25 });
  compare(cache, {}, { Defense: 450 });
  compare(cache, {}, {}, { kind: 'Magic' });
  compare(cache, {}, {}, { kind: 'Magic', abilityScale: 0.7, diceTargets: 2 });
  compare(cache, {}, {}, { activation: 80 });
  compare(cache, { kills: 2 }, {}, { magnification: { myKillsMultiplier: 0.3 } });
  compare(cache, {}, { Defense: 450 }, {}, {}, true);
  assert.equal(cache.size, 10);
});

test('default attacks, barriers, quests, force and ocarinas use the direct calculation', () => {
  const cache = new Map();
  compare(cache);
  compare(cache, {}, {}, { kind: undefined });
  compare(cache, { Attack: 160 }, {}, { kind: undefined });
  compare(cache, {}, { buffs: [{ allowedElements: ['Water'], flatReduction: 50, percentReduction: 0.5 }] });
  compare(cache, {}, {}, {}, { objective: { kind: 'charge', enemyTurns: 1 } });
  compare(cache, { force: 0.5 });
  compare(cache, {}, {}, {}, { ocarina: { elementBoosts: { Water: 0.3 } } });
  assert.equal(cache.size, 1);
});
