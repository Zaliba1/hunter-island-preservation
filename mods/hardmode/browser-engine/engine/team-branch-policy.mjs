import { livingOnField } from './reserves.mjs';

export const BRANCH_CONTEXT = Object.freeze({ guardedBait: 7, sleepingAllies: 9, sleepCounterAvailable: 14 });
const actionKey = ({ plan, targetIds }) => `${plan.slot ?? plan.effect}/${targetIds.join('/')}`;
const has = (value) => Number(Boolean(value));

function actionKinds(plan) {
  return [plan.effect === 'delay', plan.rotation, plan.cleanse, plan.guardian, plan.effect === 'heal',
    plan.sleep, plan.stun, plan.poison, plan.scramble, plan.sacrificeChance, plan.magnification?.statusMultipliers?.Sleep].map(has);
}

function actionFeatures(row, selected, preview, members, side, clock) {
  const { plan, targetIds } = row.action;
  const targets = row.summary.targets;
  const hostile = targets.filter(target => members.get(target.id).side !== side);
  const targeted = targetIds.map(id => members.get(id)).filter(Boolean);
  const baseKinds = actionKinds(selected.action.plan);
  return [
    (row.score - selected.score) / 100,
    (preview.get(row) ?? row.score) / 100, has(preview.has(row)),
    (preview.get(selected) ?? selected.score) / 100,
    (row.summary.impact - selected.summary.impact) / 100,
    (row.summary.statusValue ?? 0) / 100, row.summary.cost / 100,
    hostile.reduce((n, target) => n + (target.hp ?? 0) / members.get(target.id).maxHP, 0),
    hostile.reduce((n, target) => n + (target.ko ?? 0), 0),
    hostile.reduce((n, target) => n + (target.ko ?? 0) * has(members.get(target.id).revenge?.some(effect => effect.stun)), 0),
    targeted.filter(member => member.side !== side && member.guardEffects?.some(effect => effect.scapegoat && effect.until > clock)).length,
    targeted.filter(member => member.sleepEffects?.some(effect => effect.until > clock)).length,
    targeted.length, ...actionKinds(plan), ...baseKinds,
    ...Array.from({ length: 10 }, (_, i) => ((row.features?.[i] ?? 0) - (selected.features?.[i] ?? 0)) / 100),
  ];
}

// Keep the same candidate generator in data collection and in the deployed decision.
export function branchChoices(state, actor, ranked, selected, preview, width) {
  const rows = [selected], seen = new Set([actionKey(selected.action)]);
  function add(row) {
    if (!row || rows.length >= width) return;
    const key = actionKey(row.action);
    if (seen.has(key)) return;
    seen.add(key);
    rows.push(row);
  }
  const byPreview = [...preview].sort((a, b) => b[1] - a[1]).map(([row]) => row);
  add(byPreview.find(row => row !== selected));
  add(ranked.find(row => row !== selected));
  const guard = ranked.find(row => (row.features?.[7] ?? 0) > 0);
  const sleep = ranked.find(row => (row.features?.[4] ?? 0) > 0 || (row.features?.[8] ?? 0) > 0);
  add(guard ?? sleep);
  add(ranked.find(row => row.action.plan.slot !== selected.action.plan.slot && row.action.plan.effect !== 'delay'));
  add(ranked.find(row => row.action.plan.effect === 'delay'));
  for (const row of ranked) {
    if (rows.length >= width) break;
    add(row);
  }

  const field = livingOnField(state), clock = state.queue.clock, other = actor.side === 'player' ? 'enemy' : 'player';
  const ours = field.filter(member => member.side === actor.side), theirs = field.filter(member => member.side === other);
  const hp = members => members.reduce((n, member) => n + member.hp / member.maxHP, 0);
  const sleeping = members => members.filter(member => member.sleepEffects?.some(effect => effect.until > clock)).length;
  const bait = theirs.filter(member => member.revenge?.some(effect => effect.stun));
  const guarding = bait.filter(member => member.guardEffects?.some(effect => effect.scapegoat && effect.until > clock)).length;
  const enemyNext = state.queue.entries.find(entry => theirs.some(member => member.id === entry.id));
  const context = [state.turn / 100, ours.length - theirs.length, hp(ours) - hp(theirs), actor.hp / actor.maxHP,
    state.reserveIds?.[actor.side]?.length ?? 0, state.reserveIds?.[other]?.length ?? 0,
    (enemyNext ? enemyNext.time - clock : 0) / 100, guarding, bait.length, sleeping(ours), sleeping(theirs),
    state.delayStreaks?.[actor.side] ?? 0, state.delayStreaks?.[other] ?? 0, has(state.allowDelay !== false),
    has(ranked.some(row => (row.features?.[4] ?? 0) > 0 || (row.features?.[8] ?? 0) > 0)),
  ];
  const members = new Map(field.map(member => [member.id, member]));
  return rows.map(row => ({ row, features: [...context, ...actionFeatures(row, selected, preview, members, actor.side, clock)] }));
}

export function branchGain(features, trees) {
  return trees.reduce((sum, tree) => {
    let node = tree;
    while (Array.isArray(node)) node = node[features[node[0]] <= node[1] ? 2 : 3];
    return sum + node;
  }, 0);
}

export function branchOverride(choices, policy) {
  const context = choices[0].features;
  const guarded = context[BRANCH_CONTEXT.guardedBait];
  const sleep = context[BRANCH_CONTEXT.sleepCounterAvailable] || context[BRANCH_CONTEXT.sleepingAllies];
  if (policy.scope === 'scapegoat' && !guarded) return 0;
  if (policy.scope === 'tactics' && !guarded && !sleep) return 0;
  let best = 0, score = policy.threshold;
  for (let i = 1; i < choices.length; i++) {
    const gain = branchGain(choices[i].features, policy.trees);
    if (gain > score) { best = i; score = gain; }
  }
  return best;
}
