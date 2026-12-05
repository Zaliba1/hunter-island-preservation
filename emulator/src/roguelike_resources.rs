// SPDX-License-Identifier: MPL-2.0
//! Roguelike changes to the original item's catalog and outdoor spawn pools.

use plist::Value;
use std::collections::{BTreeMap, BTreeSet};

const ELEMENT_BOOST_LIMIT: i64 = 20;
const POOL_WEIGHT: u64 = 10_000;
const MINIMUM_WEIGHT: u64 = POOL_WEIGHT / 20;

pub(crate) fn limit_ocarinas(items: &mut Value) {
    let Some(uniques) = items.as_dictionary_mut()
        .and_then(|items| items.get_mut("Gems")).and_then(Value::as_dictionary_mut)
        .and_then(|gems| gems.get_mut("Uniques")).and_then(Value::as_dictionary_mut)
    else { return };
    for (name, gem) in uniques {
        if !name.contains("Ocarina") { continue; }
        let Some(stats) = gem.as_dictionary_mut().and_then(|gem| gem.get_mut("stats"))
            .and_then(Value::as_dictionary_mut) else { continue };
        for element in ["Life", "Death", "Water", "Fire", "Earth", "Air", "Arcane"] {
            let Some(value) = stats.get_mut(&format!("{element}Boost")) else { continue };
            if value.as_signed_integer().is_some_and(|boost| boost > ELEMENT_BOOST_LIMIT) {
                *value = ELEMENT_BOOST_LIMIT.into();
            }
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Field {
    pub area: u32,
    pub x: i32,
    pub y: i32,
}

pub(crate) fn encounter_table(point: &Value) -> Option<&plist::Dictionary> {
    dict(point, "arguments").and_then(|d| d.get("encounters"))?
        .as_dictionary()?.get("table")?.as_dictionary()
}

pub(crate) fn replace_populator(point: &mut Value, stage: &str, populator: Value) -> Option<()> {
    point.as_dictionary_mut()?.get_mut("arguments")?.as_dictionary_mut()?
        .get_mut("encounters")?.as_dictionary_mut()?.get_mut("table")?.as_dictionary_mut()?
        .get_mut(stage)?.as_dictionary_mut()?.insert("monsterPopulator".into(), populator);
    Some(())
}

pub(crate) fn reference(stage: &Value) -> Option<&Value> {
    stage.as_dictionary()?.get("monsterPopulator")
}

fn dict<'a>(value: &'a Value, key: &str) -> Option<&'a plist::Dictionary> {
    value.as_dictionary()?.get(key)?.as_dictionary()
}

fn entries(populator: &Value) -> Option<&Vec<Value>> {
    let root = populator.as_dictionary()?;
    if root.get("class")?.as_string()? != "DefaultMonsterPopulator" { return None; }
    dict(populator, "arguments")?.get("types")?.as_array()
}

fn weights(populator: &Value) -> Option<Vec<(&str, u64)>> {
    entries(populator)?.iter().map(|entry| {
        let entry = entry.as_dictionary()?;
        Some((entry.get("type")?.as_string()?, entry.get("chance")?.as_unsigned_integer()?))
    }).collect()
}

pub(crate) fn remember_first_field(populator: &Value, field: &Field, first: &mut BTreeMap<String, Field>) {
    let Some(rows) = weights(populator) else { return };
    for (species, _) in rows.into_iter().filter(|(_, weight)| *weight > 0) {
        match first.get_mut(species) {
            Some(known) if field < known => *known = field.clone(),
            None => { first.insert(species.into(), field.clone()); }
            _ => {}
        }
    }
}

/// Keep other types in their previous proportions, with exactly 5% for
/// each first-field type that would otherwise fall below the floor.
fn capped_distribution(rows: &[(&str, u64)], eligible: &BTreeSet<&str>) -> Option<Vec<u64>> {
    let mut group = BTreeMap::<&str, u64>::new();
    for &(species, weight) in rows.iter().filter(|(_, weight)| *weight > 0) {
        *group.entry(species).or_default() += weight;
    }
    let mut weight_sum: u64 = group.values().sum();
    if weight_sum == 0 { return None; }
    let mut points = POOL_WEIGHT;
    let mut raised = BTreeSet::new();
    let mut fixed = BTreeMap::new();
    loop {
        let additional: Vec<_> = eligible.iter().copied().filter(|species| {
            !raised.contains(species) && group.get(species).is_some_and(|weight| {
                weight * points < MINIMUM_WEIGHT * weight_sum
            })
        }).collect();
        if additional.is_empty() { break; }
        for species in additional {
            raised.insert(species);
            fixed.insert(species, MINIMUM_WEIGHT);
            points = points.checked_sub(MINIMUM_WEIGHT)?;
            weight_sum -= group[species];
        }
    }
    if raised.is_empty() || weight_sum == 0 { return None; }

    // Round with largest remainders so the total stays exactly 10,000.
    let mut remainders = Vec::new();
    let mut allocated = 0;
    for (&species, &weight) in &group {
        if raised.contains(species) { continue; }
        let share = weight * points;
        fixed.insert(species, share / weight_sum);
        remainders.push((std::cmp::Reverse(share % weight_sum), species));
        allocated += share / weight_sum;
    }
    remainders.sort_unstable();
    for (_, species) in remainders.into_iter().take((points - allocated) as usize) {
        *fixed.get_mut(species).unwrap() += 1;
    }

    let mut accumulated = BTreeMap::<&str, u64>::new();
    Some(rows.iter().map(|&(species, weight)| {
        if weight == 0 { return 0; }
        let prior = accumulated.entry(species).or_default();
        let portion = (*prior + weight) * fixed[species] / group[species]
            - *prior * fixed[species] / group[species];
        *prior += weight;
        portion
    }).collect())
}

pub(crate) fn raised_pool(
    populator: &Value, field: &Field, first: &BTreeMap<String, Field>,
) -> Option<Value> {
    let rows = weights(populator)?;
    let eligible = rows.iter().filter_map(|&(species, _)| {
        (first.get(species) == Some(field)).then_some(species)
    }).collect();
    let new_weights = capped_distribution(&rows, &eligible)?;
    let mut adjusted = populator.clone();
    let types = adjusted.as_dictionary_mut()?.get_mut("arguments")?.as_dictionary_mut()?
        .get_mut("types")?.as_array_mut()?;
    for (entry, weight) in types.iter_mut().zip(new_weights) {
        entry.as_dictionary_mut()?.insert("chance".into(), weight.into());
    }
    Some(adjusted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_floor_handles_two_rare_types_and_combines_duplicate_rows() {
        let result = capped_distribution(
            &[("Ashie", 1), ("Crab", 600), ("Twig", 2), ("Crab", 300), ("Bird", 900)],
            &BTreeSet::from(["Ashie", "Twig"]),
        ).unwrap();
        assert_eq!(result, [500, 3000, 500, 1500, 4500]);
        assert_eq!(capped_distribution(&[("Ashie", 1), ("Crab", 900)], &BTreeSet::new()), None);
    }

    #[test]
    fn flooring_one_type_does_not_push_another_eligible_type_below_five_percent() {
        let result = capped_distribution(
            &[("Ashie", 1), ("Twig", 50), ("Crab", 949)],
            &BTreeSet::from(["Ashie", "Twig"]),
        ).unwrap();
        assert_eq!(result, [500, 500, 9000]);
    }
}
