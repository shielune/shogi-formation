//! 検出の並びと、代表の札の選び方 (docs/dsl-v2.md §6.4)。

use std::cmp::Reverse;

use super::engine::DetectionEvent;
use super::graph::NameIndex;
use super::ir::{CastleRole, CatalogIR, FormationRole, StrategyRole};

/// 1 つのカタログの、並べ方に効く部分
#[derive(Clone, Debug)]
pub struct Ranking {
    /// カタログの先頭の項目の `def_id`
    first: u32,
    items: Vec<Item>,
}

#[derive(Clone, Debug)]
struct Item {
    id: String,
    role: u8,
    /// `refines:` を辿って根に着くまでのいちばん長い道
    depth: u32,
    /// `refines:` を 1 回以上辿って着く定義 (昇順)
    refined: Vec<usize>,
}

const fn role_rank(role: FormationRole) -> u8 {
    match role {
        FormationRole::Strategy(StrategyRole::Opening) => 2,
        FormationRole::Strategy(StrategyRole::Motif) => 1,
        FormationRole::Castle(CastleRole::Complete) => 3,
        FormationRole::Castle(CastleRole::Transitional) => 2,
        FormationRole::Castle(CastleRole::Fallback) => 1,
    }
}

impl Ranking {
    /// `refines:` に循環の無いことは、呼ぶ側が検証器 (E007) で確かめておく
    pub(super) fn new(catalog: &CatalogIR, first: u32) -> Ranking {
        let index = NameIndex::new(catalog);
        let targets: Vec<Vec<usize>> = catalog
            .entries
            .iter()
            .map(|entry| {
                let refines = entry.formation().map_or(&[][..], |f| &f.refines);
                refines.iter().filter_map(|name| index.get(name)).collect()
            })
            .collect();
        let mut known = vec![None; targets.len()];
        for node in 0..targets.len() {
            climb(node, &targets, &mut known);
        }
        let items = catalog
            .entries
            .iter()
            .zip(known)
            .map(|(entry, known)| {
                let (depth, refined) = known.unwrap_or_default();
                Item {
                    id: entry.id().to_string(),
                    role: entry.formation().map_or(0, |f| role_rank(f.role)),
                    depth,
                    refined,
                }
            })
            .collect();
        Ranking { first, items }
    }

    /// カタログの項目の数 (分類の節も含む)
    pub(super) fn len(&self) -> usize {
        self.items.len()
    }

    fn position(&self, event: &DetectionEvent) -> usize {
        (event.def_id - self.first) as usize
    }

    /// 検出の列を `(手数, 役割, 詳しさ, id)` の順にする。同じ定義が同じ手数に両方の陣営で
    /// 成立したときは先手が先
    pub fn sort_events(&self, events: &mut [DetectionEvent]) {
        events.sort_by_key(|event| {
            let item = &self.items[self.position(event)];
            (
                event.ply,
                Reverse(item.role),
                Reverse(item.depth),
                item.id.as_str(),
                event.side,
            )
        });
    }

    /// `side` の検出から、より詳しい定義に取って代わられたものを除き、代表にふさわしい順に
    /// 並べる。`events` にはこのカタログの検出だけを渡す
    pub fn rank_main_tags(&self, events: &[DetectionEvent], side: u8) -> Vec<DetectionEvent> {
        let own = || events.iter().filter(|event| event.side == side);
        let mut active: Vec<DetectionEvent> = own()
            .filter(|event| {
                let position = self.position(event);
                !own().any(|other| {
                    let refined = &self.items[self.position(other)].refined;
                    refined.binary_search(&position).is_ok()
                })
            })
            .copied()
            .collect();
        active.sort_by_key(|event| {
            let item = &self.items[self.position(event)];
            (
                Reverse(item.role),
                Reverse(item.depth),
                event.ply,
                item.id.as_str(),
            )
        });
        active
    }

    /// `side` の代表の札。検出が無ければ None
    pub fn select_main_tag(&self, events: &[DetectionEvent], side: u8) -> Option<DetectionEvent> {
        self.rank_main_tags(events, side).first().copied()
    }
}

/// `node` の深さと、辿って着く定義を求める。もう分かっていれば何もしない。
/// 深い鎖でもスタックを使い切らないよう、再帰しない
fn climb(node: usize, targets: &[Vec<usize>], known: &mut [Option<(u32, Vec<usize>)>]) {
    let mut stack = vec![node];
    while let Some(&node) = stack.last() {
        if known[node].is_some() {
            stack.pop();
            continue;
        }
        let waiting = stack.len();
        stack.extend(targets[node].iter().filter(|&&to| known[to].is_none()));
        if stack.len() > waiting {
            continue;
        }
        let mut depth = 0;
        let mut refined = Vec::new();
        for &to in &targets[node] {
            refined.push(to);
            if let Some((below, further)) = &known[to] {
                depth = depth.max(below + 1);
                refined.extend_from_slice(further);
            }
        }
        refined.sort_unstable();
        refined.dedup();
        known[node] = Some((depth, refined));
        stack.pop();
    }
}
