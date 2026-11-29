import { commandTeamBattle, mayDelay } from './team-battle.mjs';
import { chooseHardmodeTeamAction, chooseStandardTeamAction, rankHardmodeTeamActions, teamActionCommand } from './team-ai.mjs';
import { EntryRandomRequired, livingOnField } from './reserves.mjs';
import { PassiveRandomRequired } from './passive-skills.mjs';
import { hasteAt, poisonPressure } from './status-skills.mjs';
import { bonusActionProbability } from './bonus-actions.mjs';
import { branchChoices, branchOverride } from './team-branch-policy.mjs';

export const SEARCH_DEFAULTS = Object.freeze({ weight: .65, width: 3, margin: 42, replies: 2, samples: 2,
  material: 48, health: 85, initiative: 24, status: 0, variety: 0, independentRolls: 0 });
const ROLE_OFFSET = { hit: 0, status: 0x517cc1b7, sacrifice: 0x98cfd053, redirect: 0xb38f761d,
  poison: 0x75bc5931, venomGift: 0xeef21ce7, target: 0x245ad319, scramble: 0x60489d71,
  friendlyHit: 0xadea620b, summon: 0xc837625d };

function forecastCommand(state, action, roll, monsters, options, independentRolls, bonusRoll) {
  const command = teamActionCommand(state, action, (role, index) =>
    (roll + Math.imul(index, 0x9e3779b9) + (independentRolls ? ROLE_OFFSET[role] ?? 0 : 0)) >>> 0);
  command.entryRolls = {};
  command.passiveRolls = {};
  if (bonusRoll !== undefined) command.bonusRandomUint32 = bonusRoll;
  for (;;) {
    try { return commandTeamBattle(state, command, monsters, options); }
    catch (error) {
      if (error instanceof EntryRandomRequired && !Object.hasOwn(command.entryRolls, error.combatantId)) {
        command.entryRolls[error.combatantId] = 0x80000000;
      } else if (error instanceof PassiveRandomRequired && !Object.hasOwn(command.passiveRolls, error.key)) {
        command.passiveRolls[error.key] = roll;
      } else throw error;
    }
  }
}

export function searchValueFeatures(state, side) {
  const field = new Map(state.queue.entries.map(entry => [entry.id, entry.time]));
  const features = Array(8).fill(0);
  const clock = state.queue.clock;
  for (const member of state.combatants) {
    if (!member.hp) continue;
    const sign = member.side === side ? 1 : -1;
    const hp = member.hp / member.maxHP;
    const time = field.get(member.id);
    features[0] += sign;
    if (time === undefined) {
      features[2] += sign * hp;
      continue;
    }
    const sleep = member.sleepEffects?.some(effect => effect.until > time) ? 100 : 0;
    features[1] += sign * hp;
    features[3] += sign * 100 / (100 + time - clock + sleep);
    features[4] -= sign * poisonPressure(member, clock) / 35;
    features[5] += sign * (-hasteAt(member, time) + .4 * (member.buffs?.length ?? 0) + .33 * (member.stunGifts?.length ?? 0));
    features[6] -= sign * Math.max(0, .35 - hp) / .35;
    features[7] += sign;
  }
  return features;
}

export function policyBucket(state, side) {
  let fieldHealth = 0, reserves = 0;
  for (const member of livingOnField(state)) fieldHealth += (member.side === side ? 1 : -1) * member.hp / member.maxHP;
  for (const ids of Object.values(state.reserveIds ?? {})) reserves += ids.length;
  const stage = reserves >= 14 ? 0 : reserves >= 6 ? 1 : 2;
  const pressure = fieldHealth < -.48 ? 0 : fieldHealth > .48 ? 2 : 1;
  return 3 * stage + pressure;
}

const drawPositionValue = model => 1400 * (2 * (model.drawReward ?? .5) - 1);

function positionValue(state, side, model) {
  if (state.phase === 'finished') return state.winner === side ? 1400
    : state.winner === 'draw' ? drawPositionValue(model) : -1400;
  let value = 0;
  const reserves = model.reserveRelative === undefined ? null : new Set(Object.values(state.reserveIds ?? {}).flat());
  for (const member of state.combatants) {
    if (member.hp) {
      const hpWeight = reserves?.has(member.id) ? model.reserveRelative : 1;
      const health = model.healthExponent ? hpWeight * model.health * (member.hp / member.maxHP) ** model.healthExponent :
        hpWeight * model.health * member.hp / member.maxHP;
      value += (member.side === side ? 1 : -1) * (model.material + health);
    }
  }
  for (const member of livingOnField(state)) {
    const now = state.queue.clock;
    const time = state.queue.entries.find(entry => entry.id === member.id).time;
    const wait = time - now + (member.sleepEffects?.some(effect => effect.until > time) ? 100 : 0);
    const direction = member.side === side ? 1 : -1;
    value += direction * model.initiative * 100 / (100 + wait);
    if (model.status) {
      value += direction * model.status * (-18 * hasteAt(member, time) - .35 * poisonPressure(member, now) +
        7 * (member.buffs?.length ?? 0) + 6 * (member.stunGifts?.length ?? 0));
    }
  }
  if (!model.learnedValue || !model.learnedMix) return value;
  const learned = searchValueFeatures(state, side).reduce((sum, feature, i) => sum + feature * model.learnedValue[i], 0);
  return (1 - model.learnedMix) * value + model.learnedMix * learned;
}

const isDonPenguini = member => member.monsterId === 'Mafiapenguin02';
const focusedAttack = ranked => ranked.reduce((best, row) => row.focusScore > (best?.focusScore ?? 0) ? row : best, undefined);

function quietWaitingField(field, clock) {
  return field.every(member =>
    !member.poisonEffects?.length && !member.sentenceEffects?.length &&
    ![member.hasteEffects, member.sleepEffects, member.statEffects, member.guardEffects, member.buffs]
      .some(effects => effects?.some(effect => effect.until > clock && effect.until <= clock + 48)));
}

function waitingEndgame(state) {
  if ((state.delayStreaks?.player ?? 0) < 2 || (state.delayStreaks?.enemy ?? 0) < 2 ||
      state.objective || Object.values(state.reserveIds ?? {}).some(ids => ids.length)) return false;
  const field = livingOnField(state);
  return field.length === 2 && quietWaitingField(field, state.queue.clock);
}

function rolloutPosition(next, side, monsters, options, model, focusSide) {
  let inspectReply = Boolean(model.replyWeight);
  for (let ply = 0; ply < model.replies && next.phase !== 'finished'; ply++) {
    const replying = next.combatants.find(member => member.id === next.actorId);
    const target = replying.side === focusSide ? livingOnField(next)
      .find(member => member.side !== focusSide && isDonPenguini(member)) : undefined;
    let response;
    if (replying.berserk) {
      response = chooseStandardTeamAction(next, monsters, options.catalog);
    } else if (target) {
      const ranked = rankHardmodeTeamActions(next, monsters, { ...options, focusTargetId: target.id });
      response = (focusedAttack(ranked) ?? ranked[0]).action;
    } else if (inspectReply && replying.side !== side) {
      inspectReply = false;
      const ranked = rankHardmodeTeamActions(next, monsters, options);
      let strongest, strongestScore = -Infinity;
      for (const row of ranked.slice(0, 3)) {
        if (row.score < ranked[0].score - 38) break;
        const forecast = forecastCommand(next, row.action, 0x80000000, monsters, options, model.independentRolls);
        const score = row.score - model.replyWeight * positionValue(forecast, side, model);
        if (score > strongestScore) { strongest = forecast; strongestScore = score; }
      }
      next = strongest;
      continue;
    } else {
      response = chooseHardmodeTeamAction(next, monsters, options);
    }
    next = forecastCommand(next, response, 0x80000000, monsters, options, model.independentRolls);
  }
  return positionValue(next, side, model);
}

export function idleWaitChain(state) {
  const sides = new Set();
  let count = 0;
  for (let i = state.events.length - 1; i >= 0; i--) {
    const event = state.events[i];
    if (['time', 'ready', 'aiDecision'].includes(event.kind) || (event.kind === 'poisonDamage' && event.damage === 0)) continue;
    if (event.kind !== 'cost' || !event.delay) break;
    count++;
    sides.add(state.combatants.find(member => member.id === event.actorId)?.side);
  }
  return sides.has('player') && sides.has('enemy') ? count : 0;
}

export function chooseSearchTeamAction(state, monsters, options, search = SEARCH_DEFAULTS.weight) {
  const model = typeof search === 'number' ? { ...SEARCH_DEFAULTS, weight: search } : search;
  const actor = state.combatants.find(member => member.id === state.actorId);
  if (model.policyGate && !model.policyGate.buckets.includes(policyBucket(state, actor.side))) {
    const base = model.policyGate.base;
    return chooseSearchTeamAction(state, monsters, { ...options, weights: base.weights }, base.search);
  }
  const otherSide = actor.side === 'player' ? 'enemy' : 'player';
  const target = model.penguiniFocus ? livingOnField(state)
    .find(member => member.side === otherSide && isDonPenguini(member)) : undefined;
  let delayPenalty = model.delayPenalty;
  if (model.repeatDelayPenalty && mayDelay(state, actor.side)) {
    const repeats = state.delayStreaks?.[actor.side] ?? 0;
    delayPenalty = (delayPenalty ?? 0) + model.repeatDelayPenalty * Math.min(4, repeats);
  }
  if (state.allowDelay !== false && model.idleWaitPenalty) {
    const waits = state.nativeIdleWaits ?? idleWaitChain(state);
    const after = model.idleWaitAfter ?? 4;
    if (waits >= after) delayPenalty = (delayPenalty ?? 0) + model.idleWaitPenalty * Math.min(1, (waits - after + 2) / 4);
  }
  if (state.allowDelay !== false && model.waitCyclePenalty) {
    const recent = state.events.filter(event => event.kind === 'cost' || event.kind === 'guard').slice(-3);
    if (recent.length === 3 && recent.every(event => event.delay) &&
        recent.some(event => state.combatants.find(member => member.id === event.actorId)?.side === otherSide) &&
        recent.some(event => state.combatants.find(member => member.id === event.actorId)?.side === actor.side)) {
      delayPenalty = (delayPenalty ?? 0) + model.waitCyclePenalty;
    }
  }
  const tactics = { tacticWeights: model.tacticWeights, counterWeights: model.counterWeights, requireCombo: model.requireCombo };
  const branchLearning = Boolean(model.branchPolicy || options.captureActions);
  const ranked = rankHardmodeTeamActions(state, monsters, { ...options, ...tactics, delayPenalty, focusTargetId: target?.id,
    ...(branchLearning ? { explain: true, inspectCounters: true } : {}) });
  const best = ranked[0];
  const contenders = [], slots = new Set();
  for (const row of ranked) {
    if (contenders.length >= model.width || row.score < best.score - model.margin) break;
    if (model.variety && slots.has(row.action.plan.slot)) continue;
    contenders.push(row);
    slots.add(row.action.plan.slot);
  }
  // Give waiting and a direct attack on Don a forecast even when their immediate scores miss the shortlist.
  for (const alternative of [model.delayPenalty === undefined ? undefined : ranked.find(row => row.action.plan.effect === 'delay'),
    target ? focusedAttack(ranked) : undefined]) {
    if (alternative && !contenders.includes(alternative)) contenders.push(alternative);
  }
  const initial = { ...state, events: [], eventLimit: 16, eventSequence: 0 };
  const startValue = positionValue(initial, actor.side, model);
  const continuationOptions = { ...options, ...tactics, explain: false,
    ...(model.baselineTacticRollout ? { tacticWeights: undefined, counterWeights: undefined } : {}) };
  const includeBonus = model.forecastBonus && state.bonusActionRank;
  const stalled = model.valueWaitCycle && waitingEndgame(state);
  const repeatedWaits = state.delayStreaks?.[otherSide] ?? 0;
  const formationStall = model.formationWaitAfter && !state.objective && repeatedWaits >= 3 &&
    (state.delayStreaks?.[actor.side] ?? 0) >= 3 && idleWaitChain(state) >= model.formationWaitAfter &&
    quietWaitingField(livingOnField(state), state.queue.clock);
  const replyForecast = model.reciprocalForecast && repeatedWaits >= 2 ?
    { ...model, replies: Math.min(3, model.replies) } : null;
  const bonusChance = includeBonus ? Math.min(1, bonusActionProbability(state.bonusActionRank, actor.bonusActionChain,
    state.ocarina?.tierBonus)) : 0;
  const preview = branchLearning ? new Map() : null;
  let selected = best, bestScore = -Infinity;
  for (const contender of contenders) {
    let forecast = 0, worst = Infinity;
    const plan = contender.action.plan;
    const chance = plan.effect !== 'delay' && plan.sacrificeChance !== 1 ? bonusChance : 0;
    if (contenders.length > 1) for (let sample = 0; sample < model.samples + Number(chance > 0); sample++) {
      const extra = sample === model.samples;
      const roll = extra ? 0x80000000 : Math.floor(2 ** 32 * (sample + .5) / model.samples);
      const bonusRoll = includeBonus ? (extra ? 0 : 0xffffffff) : undefined;
      const next = forecastCommand(initial, contender.action, roll, monsters, options, model.independentRolls, bonusRoll);
      const immediate = model.immediate ? positionValue(next, actor.side, model) : 0;
      const normal = rolloutPosition(next, actor.side, monsters, continuationOptions, model);
      let value = normal;
      if (model.penguiniFocus && next.phase !== 'finished') {
        const active = livingOnField(next);
        if (active.some(member => member.side === actor.side && isDonPenguini(member))) {
          const counter = rolloutPosition(next, actor.side, monsters, continuationOptions, model, otherSide);
          value += model.penguiniFocus * Math.min(0, counter - normal);
        }
        if (active.some(member => member.side === otherSide && isDonPenguini(member))) {
          const attack = rolloutPosition(next, actor.side, monsters, continuationOptions, model, actor.side);
          value += model.penguiniFocus * Math.max(0, attack - normal);
        }
      }
      const considerWait = replyForecast || (plan.effect === 'delay' && (model.waitReplyDiscount || stalled || formationStall));
      if (considerWait && repeatedWaits > 0 && next.phase !== 'finished' && mayDelay(next, otherSide)) {
        const replying = next.combatants.find(member => member.id === next.actorId);
        if (replying.side === otherSide && !replying.berserk) {
          const afterReply = forecastCommand(next, { plan: { effect: 'delay' }, targetIds: [] },
            0x80000000, monsters, options, model.independentRolls);
          if (replyForecast) {
            const alternate = rolloutPosition(afterReply, actor.side, monsters, continuationOptions, replyForecast);
            value += model.reciprocalForecast * Math.min(1, repeatedWaits / 3) * (alternate - normal);
          }
          if (plan.effect === 'delay' && model.waitReplyDiscount) {
            value -= model.waitReplyDiscount * Math.max(0, value - positionValue(afterReply, actor.side, model));
          }
          if (plan.effect === 'delay' && (stalled || formationStall) && afterReply.phase !== 'finished' &&
              afterReply.queue.clock <= state.queue.clock + (stalled ? 4 : 6)) {
            value = Math.min(value, drawPositionValue(model));
          }
        }
      }
      const outcome = (model.immediate ? value + model.immediate * (immediate - value) : value) - startValue;
      forecast += extra ? outcome * chance : outcome / model.samples * (1 - chance);
      worst = Math.min(worst, outcome);
    }
    if (model.risk && worst !== Infinity) forecast += model.risk * (worst - forecast);
    const score = contender.score + model.weight * Math.max(-300, Math.min(300, forecast));
    preview?.set(contender, score);
    if (score > bestScore) { selected = contender; bestScore = score; }
  }
  if (branchLearning && !state.objective) {
    const choices = branchChoices(state, actor, ranked, selected, preview, model.branchPolicy?.width ?? 6);
    options.captureActions?.(choices.map(({ row, features }) => ({ action: row.action, features })));
    if (model.branchPolicy) {
      const override = branchOverride(choices, model.branchPolicy);
      if (override) {
        options.onBranchOverride?.();
        selected = choices[override].row;
        bestScore = preview.get(selected) ?? selected.score;
      }
    }
  }
  if (options.explain === false) return selected.action;
  return { ...selected.action, explanation: { ...selected.summary,
    searchScore: Math.round(bestScore * 10) / 10, alternatives: ranked.filter(row => row !== selected).slice(0, 2).map(row => row.summary) } };
}
