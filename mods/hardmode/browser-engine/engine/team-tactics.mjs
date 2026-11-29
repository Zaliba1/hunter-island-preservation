import { combatSkillOptions } from './combat-skills.mjs';
import { statusProbability } from './status-skills.mjs';

const gas = plan => plan.type === 'Offensive.Sleep.SleepAllTeams' && plan.sacrificeChance === 1;
const hunter = plan => plan.magnification?.statusMultipliers?.Sleep > 0;
const purge = plan => plan.cleanse?.includes('Sleep');
const revenge = member => member.revenge?.find(effect => effect.stun && effect.mode === 'allEnemy');

// Keep the features independent of the fitted weights. Only current field,
// queue, legal skills and the visible reserve order influence them.
export function teamTacticFeatures(state, monsters, catalog, skillPlans, field, actions, times, actor, counterEvaluation, requireCombo) {
  const allies = field.filter(member => member.side === actor.side);
  const enemies = field.filter(member => member.side !== actor.side);
  const now = state.queue.clock;
  const wait = member => times.get(member.id) - now;
  const sleep = member => Math.max(0, ...(member.sleepEffects ?? []).map(effect => effect.until - now));
  const gasSleep = (member, side) => Math.max(0, ...(member.sleepEffects ?? [])
    .filter(effect => effect.gasSide === side).map(effect => effect.until - now));
  const scapegoatActive = member => member.guardEffects?.some(effect => effect.scapegoat && effect.until > now);
  const plans = member => actions.has(member.id) ? actions.get(member.id).map(action => action.plan) :
    (skillPlans?.get(member.monsterId) ?? combatSkillOptions(monsters.get(member.monsterId), catalog, { statuses: true }))
      .filter(plan => plan.supported);
  const ownHunter = allies.find(member => plans(member).some(hunter));
  const enemyHunter = enemies.find(member => plans(member).some(hunter));
  const hasBait = field.some(member => revenge(member));
  if (!hasBait && !ownHunter && !enemyHunter) return null;

  const reserves = side => (state.reserveIds?.[side] ?? []).slice(0, 2)
    .map(id => state.combatants.find(member => member.id === id));
  const next = ownHunter || enemyHunter ? reserves(actor.side) : [];
  const theirNext = enemyHunter ? reserves(enemies[0].side) : [];
  const theirGas = enemyHunter && enemies.find(member => plans(member).some(gas));
  const theirPurge = enemyHunter && enemies.find(member => plans(member).some(purge));
  const queuedGas = enemyHunter && theirNext[0] && plans(theirNext[0]).some(gas) &&
    theirNext[1] && plans(theirNext[1]).some(purge);
  const incomingGas = counterEvaluation && queuedGas;
  const gasWithoutCleanser = counterEvaluation && theirGas && theirNext[0] && plans(theirNext[0]).some(purge);
  const firstEnemy = Math.min(...enemies.map(member => Math.max(wait(member), sleep(member))));
  const dreamSleep = member => requireCombo ? gasSleep(member, actor.side) : sleep(member);
  const dreamWindow = Math.max(...enemies.map(dreamSleep));
  const allyWait = ownHunter ? wait(ownHunter) : Infinity;
  const hostileGasInProgress = requireCombo && enemyHunter && enemies.some(member => gasSleep(member, enemyHunter.side) > 0) &&
    allies.some(member => gasSleep(member, enemyHunter.side) > wait(member));
  const interruptionTarget = member => enemyHunter && (
    member === theirGas && theirNext[0] && plans(theirNext[0]).some(purge) ||
    member === theirPurge && (requireCombo ? hostileGasInProgress : enemies.some(friend => sleep(friend) > wait(friend))) ||
    member === enemyHunter && (requireCombo ? queuedGas || gasWithoutCleanser || hostileGasInProgress :
      theirGas || allies.some(friend => sleep(friend) > wait(friend)) || theirNext[0] && plans(theirNext[0]).some(gas))
  );
  const theirInterruptionTargets = new Set(enemies.filter(interruptionTarget).map(member => member.id));
  const baitTargets = new Map(enemies.filter(member => revenge(member)).map(member => [member.id, revenge(member)]));

  return (plan, targetIds, targets) => {
    let bait = 0, release = 0, restore = 0, hunt = 0, disrupt = 0, avoidBait = 0;
    let scramble = 0, removeGuard = 0, wake = 0, denyEntry = 0;
    if (plan.type === 'Defensive.ScapegoatFriend' && firstEnemy < plan.guardian.duration &&
        !allies.some(member => member.guardEffects?.some(effect => effect.until > now + firstEnemy))) {
      const target = allies.find(member => member.id === targetIds[0]), recoil = revenge(target);
      if (recoil) {
        const vulnerable = 1 - .45 * target.hp / target.maxHP;
        const ready = allies.some(member => member !== target && wait(member) < firstEnemy + recoil.stun);
        if (ready) bait = Math.min(70, recoil.stun * .32) * vulnerable * statusProbability(recoil.chance) * 110 / (110 + firstEnemy);
      }
    }
    if (gas(plan) && ownHunter && ownHunter !== actor && next[0] && plans(next[0]).some(purge)) {
      const newTargets = enemies.filter(member => sleep(member) < wait(member) && wait(member) < plan.sleep.duration &&
        !member.poisonEffects?.length).length;
      if (allyWait < plan.sleep.duration) release = newTargets * 28 + (newTargets ? 30 : 0);
    }
    if (purge(plan) && ownHunter && dreamSleep(ownHunter) > allyWait && dreamWindow > allyWait) restore = 85;
    if (counterEvaluation && purge(plan) && enemyHunter && (!requireCombo || hostileGasInProgress) && sleep(enemyHunter) <= wait(enemyHunter)) {
      wake = allies.reduce((sum, member) => sum +
        (sleep(member) > wait(member) ? Math.min(42, (sleep(member) - wait(member)) * .38) : 0), 0);
    }
    if (plan.scramble && (incomingGas || gasWithoutCleanser)) {
      const reserveCount = state.reserveIds[enemies[0].side].length;
      scramble = 95 * (1 - 2 / reserveCount) * 160 / (160 + firstEnemy);
    }
    if (hunter(plan)) {
      hunt = targets.reduce((sum, target) => {
        const prey = enemies.find(member => member.id === target.id);
        return sum + (target.hp > 0 && dreamSleep(prey) > 0 ? 40 * (target.inclusion ?? 1) + 35 * target.ko : 0);
      }, 0);
    }
    for (const target of targets) {
      const enemy = enemies.find(member => member.id === target.id);
      if (!enemy) continue;
      const probability = target.ko ?? 0, inclusion = target.inclusion ?? 1;
      if (theirInterruptionTargets.has(enemy.id)) {
        const block = plan.rotation ? inclusion : probability + (1 - probability) * (target.stunChance ?? 0) * .7;
        disrupt += 88 * block * 155 / (155 + wait(enemy));
      }
      const retaliation = baitTargets.get(enemy.id);
      if (retaliation && probability && (!requireCombo || scapegoatActive(enemy)) &&
          (enemies.length > 1 || theirNext.length || state.reserveIds?.[enemy.side]?.length)) {
        const momentum = enemies.some(member => member !== enemy && wait(member) < Math.max(0, wait(actor)) + retaliation.stun);
        if (momentum) avoidBait -= probability * Math.min(70, retaliation.stun * .33) * statusProbability(retaliation.chance);
      }
      if (counterEvaluation) {
        const guardedBait = retaliation && (requireCombo ? scapegoatActive(enemy) : enemy.guardEffects?.some(effect => effect.until > now));
        if (plan.rotation && guardedBait) removeGuard += inclusion * 65;
        if (incomingGas && enemy !== enemyHunter && probability) {
          denyEntry -= 100 * probability * (guardedBait ? 1 : .65);
        }
      }
    }
    return counterEvaluation ?
      [bait, release, restore, hunt, disrupt, avoidBait, scramble, removeGuard, wake, denyEntry] :
      [bait, release, restore, hunt, disrupt, avoidBait];
  };
}
