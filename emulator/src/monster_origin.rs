// SPDX-License-Identifier: MPL-2.0
//! Per-monster identity independent of the bounded diagnostic journal.
use crate::preservation::{Lineage, MONSTER_FIELD};
use plist::{Dictionary, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub(crate) const FIELD: &str = "_hiMonsterOrigin";
pub(crate) const REWARD_MARKER: &str = "hiExpeditionReward";
pub(crate) const EGG_MARKER: &str = "hiExpansionEggPool";
pub(crate) type Sources = u16;
pub(crate) const UNKNOWN: Sources = 1 << 0;
pub(crate) const BASE: Sources = 1 << 1;
pub(crate) const RARE_DRAGON: Sources = 1 << 2;
pub(crate) const GRAVESTONE: Sources = 1 << 3;
pub(crate) const EXPANSION_TRACK: Sources = 1 << 4;
pub(crate) const EXPANSION_AREA: Sources = 1 << 5;
pub(crate) const EXPANSION_REWARD: Sources = 1 << 6;
pub(crate) const EXPANSION_RECIPE: Sources = 1 << 7;
pub(crate) const EXPANSION_EGG: Sources = 1 << 8;
pub(crate) const ROGUELIKE_EGG: Sources = 1 << 9;
pub(crate) const ROGUELIKE_RECIPE: Sources = 1 << 10;
pub(crate) const TEST_COLLECTION: Sources = 1 << 11;
pub(crate) const ARENA_EGG: Sources = 1 << 12;

#[derive(Deserialize)]
pub(crate) struct Catalog {
    pub areas: Vec<String>,
    pub expansion_recipes: Vec<String>,
    pub hidden_recipes: Vec<String>,
}

pub(crate) fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(include_str!("monster_origin_catalog.json"))
        .expect("validated origin catalog"))
}

const LABELS: &[(Sources, &str)] = &[
    (UNKNOWN, "unknown"), (BASE, "base_game"), (RARE_DRAGON, "starter_dragon_mod"),
    (GRAVESTONE, "gravestone_code"), (EXPANSION_TRACK, "expansion_track"),
    (EXPANSION_AREA, "expansion_area"), (EXPANSION_REWARD, "expansion_reward"),
    (EXPANSION_RECIPE, "expansion_recipe"), (EXPANSION_EGG, "expansion_egg_pool"),
    (ROGUELIKE_EGG, "roguelike_egg"), (ROGUELIKE_RECIPE, "roguelike_recipe"),
    (TEST_COLLECTION, "test_collection"), (ARENA_EGG, "arena_reward_egg"),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Ingredient {
    pub id: Option<String>,
    pub species: String,
    pub sources: Sources,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Origin {
    version: u8,
    pub species: String,
    pub acquired: Sources,
    pub ingredients: Vec<Ingredient>,
}

fn legacy_sources(line: &Lineage) -> Sources {
    (if line.flags & 2 != 0 { RARE_DRAGON } else { 0 })
        | if line.flags & 4 != 0 { GRAVESTONE } else { 0 }
}

impl Origin {
    pub(crate) fn new(species: &str, acquired: Sources) -> Self {
        Self { version: 1, species: species.into(), acquired, ingredients: Vec::new() }
    }

    pub(crate) fn fusion(species: &str, acquired: Sources, ingredients: Vec<Ingredient>) -> Self {
        Self { ingredients, ..Self::new(species, acquired) }
    }

    pub(crate) fn from_history(id: &str, species: &str, lineages: &BTreeMap<String, Lineage>) -> Self {
        let Some(line) = lineages.get(id) else { return Self::new(species, UNKNOWN) };
        let sources = legacy_sources(line);
        if line.fused_at_event == 0 {
            return Self::new(&line.origin_species, if sources == 0 { UNKNOWN } else { sources });
        }
        let ingredients = line.ingredients.iter().map(|(species, id)| {
            let sources = id.as_ref().and_then(|id| lineages.get(id)).map(legacy_sources).unwrap_or(0);
            Ingredient {
                id: id.clone().filter(|id| valid_id(id)),
                species: species.clone(),
                sources: if sources == 0 { UNKNOWN } else { sources },
            }
        }).collect();
        Self::fusion(&line.origin_species, UNKNOWN | sources, ingredients)
    }

    pub(crate) fn sources(&self) -> Sources {
        self.ingredients.iter().fold(self.acquired, |sources, ingredient| sources | ingredient.sources)
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("serializable monster origin")
    }

    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 32_768 { return None; }
        let origin: Self = serde_json::from_slice(bytes).ok()?;
        let recognized = LABELS.iter().fold(0, |mask, (source, _)| mask | source);
        (origin.version == 1 && origin.acquired != 0 && origin.sources() & !recognized == 0
            && !origin.species.is_empty() && origin.species.len() <= 128 && origin.ingredients.len() <= 64
            && origin.ingredients.iter().all(|i| !i.species.is_empty() && i.species.len() <= 128
                && i.sources != 0 && i.id.as_deref().is_none_or(valid_id))).then_some(origin)
    }
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn spirit_id(record: &crate::preservation::Record, species: &str) -> String {
    let mut identity = b"Hunter Island spirit\0".to_vec();
    identity.extend_from_slice(&record.id);
    identity.extend_from_slice(species.as_bytes());
    crate::preservation::hex(&crate::preservation::hash(&identity)[..16])
}

pub(crate) fn write(monster: &mut Dictionary, id: &str, origin: &Origin) {
    monster.insert(MONSTER_FIELD.into(), Value::Data(id.as_bytes().to_vec()));
    monster.insert(FIELD.into(), Value::Data(origin.encode()));
}

pub(crate) fn id_of(monster: &Dictionary) -> Option<&str> {
    let id = std::str::from_utf8(monster.get(MONSTER_FIELD)?.as_data()?).ok()?;
    valid_id(id).then_some(id)
}

pub(crate) fn stamp_snapshot(save: &mut Value, record: &crate::preservation::Record) {
    let Some(save) = save.as_dictionary_mut() else { return };
    if let Some(monsters) = save.get_mut("playerData").and_then(Value::as_dictionary_mut)
        .and_then(|d| d.get_mut("savedMonsters")).and_then(Value::as_array_mut)
    {
        for row in monsters.iter_mut().filter_map(Value::as_dictionary_mut) {
            if id_of(row).is_some() && row.get(FIELD).and_then(Value::as_data).and_then(Origin::decode).is_some() { continue; }
            let Some(name) = row.get("name").and_then(Value::as_string) else { continue };
            let species = name.rsplit('.').next().unwrap_or(name);
            let id = id_of(row).map(str::to_owned).unwrap_or_else(new_id);
            let origin = Origin::from_history(&id, species, &record.lineages);
            write(row, &id, &origin);
        }
    }
    if let Some(spirits) = save.get_mut("props").and_then(Value::as_dictionary_mut)
        .and_then(|props| props.get_mut("spiritsData")).and_then(Value::as_dictionary_mut)
    {
        for (species, entry) in spirits {
            let Some(row) = entry.as_dictionary_mut() else { continue };
            let code = record.code_spirits.get(species);
            let id = code.cloned().or_else(|| id_of(row).map(str::to_owned))
                .unwrap_or_else(|| spirit_id(record, species));
            let mut origin = row.get(FIELD).and_then(Value::as_data).and_then(Origin::decode)
                .unwrap_or_else(|| Origin::from_history(&id, species, &record.lineages));
            if code.is_some() { origin.acquired |= GRAVESTONE; }
            write(row, &id, &origin);
        }
    }
}

fn names(sources: Sources) -> Vec<&'static str> {
    LABELS.iter().filter_map(|(source, label)| (sources & source != 0).then_some(*label)).collect()
}

pub(crate) fn inspect(save: &Value, history: Option<&BTreeMap<String, Lineage>>) -> Vec<serde_json::Value> {
    let mut result = Vec::new();
    let mut add = |row: &Dictionary, species: &str, kind: &str, slot: usize| {
        let id = id_of(row);
        let origin = id.and_then(|_| row.get(FIELD)).and_then(Value::as_data).and_then(Origin::decode)
            .or_else(|| id.zip(history).map(|(id, history)| Origin::from_history(id, species, history)))
            .unwrap_or_else(|| Origin::new(species, UNKNOWN));
        let sources = origin.sources();
        let classification = if sources & !(UNKNOWN | BASE) != 0 { "mod" }
            else if sources & UNKNOWN != 0 { "unknown" } else { "base_game" };
        result.push(serde_json::json!({
            "id": id, "slot": slot, "kind": kind, "species": species, "original_species": origin.species,
            "classification": classification, "sources": names(sources), "acquired_by": names(origin.acquired),
            "ingredients": origin.ingredients.iter().map(|item| serde_json::json!({
                "id": item.id, "species": item.species, "sources": names(item.sources)
            })).collect::<Vec<_>>(),
        }));
    };
    if let Some(monsters) = save.as_dictionary().and_then(|d| d.get("playerData")).and_then(Value::as_dictionary)
        .and_then(|d| d.get("savedMonsters")).and_then(Value::as_array)
    {
        for (index, row) in monsters.iter().filter_map(Value::as_dictionary).enumerate() {
            let species = row.get("name").and_then(Value::as_string)
                .and_then(|name| name.rsplit('.').next()).unwrap_or("?");
            add(row, species, "monster", index + 1);
        }
    }
    if let Some(spirits) = save.as_dictionary().and_then(|d| d.get("props")).and_then(Value::as_dictionary)
        .and_then(|d| d.get("spiritsData")).and_then(Value::as_dictionary)
    {
        for (index, (species, data)) in spirits.iter().enumerate() {
            if let Some(row) = data.as_dictionary() { add(row, species, "spirit", index + 1); }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spirit_identity_is_stable_when_the_guest_rebuilds_its_properties() {
        let record = crate::preservation::Record::new([1; 16], 1);
        let other_profile = crate::preservation::Record::new([2; 16], 1);
        fn raw_spirit() -> Value {
            let mut spirit = Dictionary::new();
            spirit.insert("xp".into(), 1.into());
            let mut spirits = Dictionary::new();
            spirits.insert("Tiamat".into(), spirit.into());
            let mut props = Dictionary::new();
            props.insert("spiritsData".into(), spirits.into());
            let mut save = Dictionary::new();
            save.insert("props".into(), props.into());
            save.into()
        }
        let mut first = raw_spirit();
        let mut second = raw_spirit();
        let mut other = raw_spirit();
        stamp_snapshot(&mut first, &record);
        stamp_snapshot(&mut second, &record);
        stamp_snapshot(&mut other, &other_profile);
        assert_eq!(inspect(&first, None)[0]["id"], inspect(&second, None)[0]["id"]);
        assert_ne!(inspect(&first, None)[0]["id"], inspect(&other, None)[0]["id"]);
    }

    #[test]
    fn per_instance_data_keeps_mixed_ancestry_after_journal_removal() {
        let parents = [("Ordinary", BASE), ("Track", EXPANSION_TRACK), ("Old", UNKNOWN)]
            .map(|(species, sources)| Ingredient { id: Some(new_id()), species: species.into(), sources });
        let origin = Origin::fusion("FirstFusion", BASE, parents.to_vec());
        let next = Origin::fusion("SecondFusion", ROGUELIKE_RECIPE, vec![Ingredient {
            id: Some(new_id()), species: "EvolvedFusion".into(), sources: origin.sources(),
        }]);
        let id = new_id();
        let mut row = Dictionary::new();
        row.insert("name".into(), "Monsters.EvolvedSecondFusion".into());
        write(&mut row, &id, &next);
        let mut player = Dictionary::new();
        player.insert("savedMonsters".into(), Value::Array(vec![row.into()]));
        let mut save = Dictionary::new();
        save.insert("playerData".into(), player.into());
        let report = inspect(&save.into(), None);
        assert_eq!(report[0]["id"], id);
        assert_eq!(report[0]["original_species"], "SecondFusion");
        assert_eq!(report[0]["classification"], "mod");
        assert_eq!(report[0]["sources"], serde_json::json!(["unknown", "base_game", "expansion_track", "roguelike_recipe"]));
        assert_eq!(report[0]["ingredients"][0]["id"], next.ingredients[0].id.as_deref().unwrap());
    }
}
