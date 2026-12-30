//! 定義どうしの参照の索引と、循環探し。

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, VecDeque};

use super::ir::CatalogIR;

/// 名前・別名・`id` から定義の番号を引く。先に書いた種類ほど強い
pub(super) struct NameIndex<'a>(BTreeMap<&'a str, usize>);

impl<'a> NameIndex<'a> {
    pub fn new(catalog: &'a CatalogIR) -> Self {
        let entries = || catalog.entries.iter().enumerate();
        let mut index = BTreeMap::new();
        for (i, entry) in entries() {
            index.entry(entry.name()).or_insert(i);
        }
        for (i, entry) in entries() {
            for alias in entry.aliases() {
                index.entry(alias.as_str()).or_insert(i);
            }
        }
        for (i, entry) in entries() {
            index.entry(entry.id()).or_insert(i);
        }
        NameIndex(index)
    }

    pub fn get(&self, name: &str) -> Option<usize> {
        self.0.get(name).copied()
    }
}

/// 循環を 1 つずつ、辿った順の番号で返す。同じ循環は 1 度だけ
pub(super) fn cycles(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut found = Vec::new();
    let mut reported = vec![false; edges.len()];
    for start in 0..edges.len() {
        if reported[start] {
            continue;
        }
        if let Some(cycle) = shortest_cycle(edges, start) {
            for &node in &cycle {
                reported[node] = true;
            }
            found.push(cycle);
        }
    }
    found
}

/// `start` から `start` へ戻る最短の道
fn shortest_cycle(edges: &[Vec<usize>], start: usize) -> Option<Vec<usize>> {
    let mut previous: BTreeMap<usize, usize> = BTreeMap::new();
    let mut queue = VecDeque::from([start]);
    while let Some(node) = queue.pop_front() {
        for &next in &edges[node] {
            if next == start {
                let mut cycle = vec![node];
                let mut at = node;
                while at != start {
                    at = *previous.get(&at)?;
                    cycle.push(at);
                }
                cycle.reverse();
                return Some(cycle);
            }
            if let Entry::Vacant(slot) = previous.entry(next) {
                slot.insert(node);
                queue.push_back(next);
            }
        }
    }
    None
}
