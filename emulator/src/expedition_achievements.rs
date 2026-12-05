// SPDX-License-Identifier: MPL-2.0
//! Progress for the Expansion's exploration and repeatable challenges.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};

pub(crate) const PROPERTY: &str = "HunterIsland.ExpansionAchievements.V1";
pub(crate) const MAP_WIDTH: i32 = 150;
pub(crate) const MAP_HEIGHT: i32 = 140;
pub(crate) const MAP_CELLS: usize = (MAP_WIDTH * MAP_HEIGHT) as usize;
pub(crate) const MAP_BADGE: u32 = 1 << 7;
pub(crate) const ARENA_STREAK: usize = 3;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Progress {
    pub tiles: BTreeSet<u16>,
    pub tile_goal: u16,
    pub map_complete: bool,
    pub clean_win: bool,
    pub arena_best: usize,
    arena_streak: VecDeque<String>,
    pub convoy: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub announced_endgame: u32,
    #[serde(skip)]
    pub endgame: crate::expedition_endgame::Endgame,
}

fn is_zero(value: &u32) -> bool { *value == 0 }

impl Progress {
    pub(crate) fn recent_arena_wins(&self) -> impl Iterator<Item = &str> {
        self.arena_streak.iter().map(String::as_str)
    }
    pub(crate) fn decode(raw: &str) -> Option<Self> {
        if raw.len() > 256 * 1024 {
            return None;
        }
        let progress: Self = serde_json::from_str(raw).ok()?;
        (usize::from(progress.tile_goal) <= MAP_CELLS
            && progress.tiles.iter().all(|tile| usize::from(*tile) < MAP_CELLS)
            && progress.arena_streak.len() <= ARENA_STREAK
            && progress.arena_best <= ARENA_STREAK
            && progress.arena_streak.iter().all(|id| id.len() <= 80))
            .then_some(progress)
    }

    pub(crate) fn arena_result(&mut self, team: &str, victory: bool, clean: bool) -> bool {
        if !victory {
            let changed = !self.arena_streak.is_empty();
            self.arena_streak.clear();
            return changed;
        }
        if let Some(repeated) = self.arena_streak.iter().position(|won| won == team) {
            self.arena_streak.drain(..=repeated);
        }
        self.arena_streak.push_back(team.to_owned());
        if self.arena_streak.len() > ARENA_STREAK {
            self.arena_streak.pop_front();
        }
        self.arena_best = self.arena_best.max(self.arena_streak.len());
        self.clean_win |= clean;
        true
    }

    pub(crate) fn discover(&mut self, map: &Overworld, visited: impl IntoIterator<Item = u16>) -> bool {
        let goal = map.cells.len() as u16;
        let old_count = self.tiles.len();
        let previous_goal = self.tile_goal;
        self.tile_goal = goal;
        self.tiles.retain(|tile| map.cells.contains(tile));
        let removed = old_count != self.tiles.len();
        let mut added = false;
        for tile in visited.into_iter().filter(|tile| map.cells.contains(tile)) {
            added |= self.tiles.insert(tile);
        }
        let was_complete = self.map_complete;
        self.map_complete |= goal != 0 && self.tiles.len() == usize::from(goal);
        removed || added || previous_goal != goal || self.map_complete != was_complete
    }

    pub(crate) fn rows(&self) -> [(u64, u64, bool); 4] {
        [
            (self.tiles.len() as u64, u64::from(self.tile_goal), self.map_complete),
            (u64::from(self.clean_win), 1, self.clean_win),
            (self.arena_best as u64, ARENA_STREAK as u64, self.arena_best == ARENA_STREAK),
            (u64::from(self.convoy), 1, self.convoy),
        ]
    }
}

#[derive(Default)]
pub(crate) struct Overworld {
    cells: BTreeSet<u16>,
}

pub(crate) fn cell(x: i32, y: i32) -> Option<u16> {
    ((0..MAP_WIDTH).contains(&x) && (0..MAP_HEIGHT).contains(&y))
        .then(|| (y * MAP_WIDTH + x) as u16)
}

pub(crate) fn coordinates(cell: u16) -> (i32, i32) {
    (i32::from(cell) % MAP_WIDTH, i32::from(cell) / MAP_WIDTH)
}

impl Overworld {
    pub(crate) fn reachable(mask: &BTreeSet<u16>, stops: &BTreeSet<u16>) -> Self {
        // The mainland starts at Orlen. Reijin Crescent is connected by the
        // island portal. The retail A* path search disables diagonal steps.
        let mut frontier: VecDeque<_> = [(26, 111), (42, 47)].into_iter()
            .filter_map(|(x, y)| cell(x, y)).filter(|tile| mask.contains(tile)).collect();
        let mut cells: BTreeSet<_> = frontier.iter().copied().collect();
        while let Some(tile) = frontier.pop_front() {
            for next in neighbors(tile) {
                if mask.contains(&next) && cells.insert(next) {
                    frontier.push_back(next);
                }
            }
        }

        // The player selects a POI and the guest walks a shortest path to it.
        // Road spurs without a POI cannot be endpoints or lie along that path.
        let is_spur = |tile, cells: &BTreeSet<_>| {
            !stops.contains(&tile) && neighbors(tile).filter(|next| cells.contains(next)).count() < 2
        };
        frontier.extend(cells.iter().copied().filter(|&tile| is_spur(tile, &cells)));
        while let Some(tile) = frontier.pop_front() {
            if cells.remove(&tile) {
                frontier.extend(neighbors(tile).filter(|&next| cells.contains(&next) && is_spur(next, &cells)));
            }
        }
        Self { cells }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

fn neighbors(tile: u16) -> impl Iterator<Item = u16> {
    let (x, y) = coordinates(tile);
    [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
        .into_iter()
        .filter_map(|(x, y)| cell(x, y))
}

/// One native move action follows a straight segment. A frame gap can span
/// more than one cell; jumps made outside a walking action count the arrival only.
pub(crate) fn movement_cells(previous: Option<u16>, current: u16) -> Vec<u16> {
    let Some(previous) = previous else { return vec![current] };
    let (x, y) = coordinates(previous);
    let (tx, ty) = coordinates(current);
    if x == tx {
        return (y.min(ty)..=y.max(ty)).filter_map(|step| cell(x, step)).collect();
    }
    if y == ty {
        return (x.min(tx)..=x.max(tx)).filter_map(|step| cell(step, y)).collect();
    }
    vec![current]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_includes_both_islands_and_stops_at_unreachable_cells() {
        let nodes: BTreeSet<_> = [(26,111), (26,110), (26,109), (27,110), (28,110), (42,47), (96,34)].into_iter()
            .filter_map(|(x,y)| cell(x,y)).collect();
        let stops = [(26,111), (26,109), (42,47), (96,34)].into_iter()
            .filter_map(|(x,y)| cell(x,y)).collect();
        let map = Overworld::reachable(&nodes, &stops);
        let start = cell(26,111).unwrap();
        let end = cell(26,109).unwrap();
        let mut progress = Progress::default();
        assert!(progress.discover(&map, movement_cells(Some(start), end)));
        assert_eq!(progress.rows()[0], (3, 4, false));
        assert!(!progress.discover(&map, [end, cell(27,110).unwrap(), cell(96,34).unwrap()]));
        assert!(progress.discover(&map, [cell(42,47).unwrap()]));
        assert_eq!(progress.rows()[0], (4, 4, true));
    }

    #[test]
    fn arena_series_uses_a_distinct_suffix_and_remembers_best() {
        let mut p = Progress::default();
        for id in ["a", "b", "a"] { p.arena_result(id, true, false); }
        assert_eq!(p.arena_best, 2);
        p.arena_result("c", true, true);
        p.arena_result("b", false, false);
        assert_eq!(p.rows()[1], (1, 1, true));
        assert_eq!(p.rows()[2], (3, 3, true));
        assert!(p.arena_streak.is_empty());
    }
}
