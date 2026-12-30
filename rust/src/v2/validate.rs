//! 意味の検証 (docs/dsl-v2.md §5)。
//!
//! 1 定義で閉じる検査はここと validate_board.rs、定義どうしの検査 (E006 E007 E008 E016 と
//! 名前の重複) は [`validate_catalog`] と [`validate_linked`] が持つ。
//! 誤りの無い IR は必ず本文に書ける (`format_v2_*` が失敗しない)。

use std::collections::BTreeMap;

use super::cells::hirate;
use super::diagnostic::{Code, Diagnostic, EntrySpans, Field, SourceMap};
use super::format::format_v2_entry;
use super::graph::{NameIndex, cycles};
use super::ir::{
    CatalogIR, CatalogKind, ConstraintSetIR, EntryIR, Evaluate, FormationIR, PlyWindowIR, conflicts,
};
use super::validate_board::check_boards;

/// 1 定義の指摘の宛先
pub(super) struct Report<'a> {
    kind: CatalogKind,
    entry: &'a EntryIR,
    spans: Option<&'a EntrySpans>,
    found: Vec<Diagnostic>,
}

impl Report<'_> {
    /// `variant` は変化の番号 (共通の条件なら None)、`index` は同じヘッダの中の順
    pub fn add(
        &mut self,
        code: Code,
        variant: Option<usize>,
        field: Field,
        index: usize,
        message: String,
    ) {
        let label = variant.and_then(|variant| {
            let formation = self.entry.formation()?;
            formation.variants.get(variant)?.label.clone()
        });
        // 名札の無い変化は、定義の頭と同じ範囲に書かれている
        let scope = variant.filter(|_| label.is_some());
        self.found.push(Diagnostic {
            catalog: Some(self.kind),
            definition: Some(self.entry.name().to_string()),
            variant: label,
            span: self.spans.and_then(|spans| spans.find(field, scope, index)),
            ..Diagnostic::new(code, message)
        });
    }
}

/// 条件の書いてある範囲。共通の条件が先頭で、変化が続く
pub(super) fn scopes(
    formation: &FormationIR,
) -> impl Iterator<Item = (Option<usize>, &ConstraintSetIR)> {
    let variants = formation.variants.iter().enumerate();
    std::iter::once((None, &formation.shared))
        .chain(variants.map(|(i, variant)| (Some(i), &variant.constraints)))
}

/// 共通の条件を足した、その変化の条件。食い違い (E012) は共通のほうを採る
pub(super) fn effective(formation: &FormationIR, variant: usize) -> ConstraintSetIR {
    let mut own = formation.variants[variant].constraints.clone();
    if formation.shared.bishop_exchange.is_some() {
        own.bishop_exchange = None;
    }
    if formation.shared.igyoku.is_some() {
        own.igyoku = None;
    }
    let mut set = formation.shared.clone();
    let merged = set.merge(&own);
    debug_assert!(merged);
    set
}

/// 1 定義で閉じる検査だけをする
pub fn validate_entry(
    entry: &EntryIR,
    kind: CatalogKind,
    spans: Option<&EntrySpans>,
) -> Vec<Diagnostic> {
    let mut normal = entry.clone();
    normal.normalize();
    let mut report = Report {
        kind,
        entry: &normal,
        spans,
        found: Vec::new(),
    };
    if let Some(formation) = entry.formation()
        && let [only] = formation.variants.as_slice()
        && only.label.is_some()
    {
        report.add(
            Code::W003,
            None,
            Field::Variant,
            0,
            "a single \"--- variant:\" can be written without the block".to_string(),
        );
    }
    if let Some(formation) = normal.formation() {
        check_formation(formation, &mut report);
    }
    if !report.found.iter().any(Diagnostic::is_error)
        && let Err(error) = format_v2_entry(&normal, kind)
    {
        report.add(Code::E000, None, Field::Name, 0, error.to_string());
    }
    report.found
}

fn check_formation(formation: &FormationIR, report: &mut Report<'_>) {
    if formation.role.kind() != report.kind {
        let message = format!(
            "role \"{}\" is not allowed in a {} catalog",
            formation.role.as_str(),
            report.kind.as_str()
        );
        report.add(Code::E015, None, Field::Role, 0, message);
    }
    for (variant, set) in scopes(formation) {
        check_scope(variant, set, report);
        if variant.is_none() {
            continue;
        }
        let shared = &formation.shared;
        for (field, name, clash) in [
            (
                Field::BishopExchange,
                "bishop_exchange",
                conflicts(&shared.bishop_exchange, &set.bishop_exchange),
            ),
            (
                Field::Igyoku,
                "igyoku",
                conflicts(&shared.igyoku, &set.igyoku),
            ),
        ] {
            if clash {
                let message = format!("\"{name}\" differs from the definition-level \"{name}\"");
                report.add(Code::E012, variant, field, 0, message);
            }
        }
        if let (Some(a), Some(b)) = (shared.ply, set.ply)
            && !a.is_empty()
            && !b.is_empty()
            && a.intersect(b).is_empty()
        {
            report.add(
                Code::E004,
                variant,
                Field::Ply,
                0,
                "ply window does not overlap the definition-level window".to_string(),
            );
        }
    }
    check_boards(formation, report);

    let gated = !formation.requires.is_empty() || !formation.excludes.is_empty();
    for (i, variant) in formation.variants.iter().enumerate() {
        // 手数と打ちの縛りだけでは形を何も言わない
        let set = ConstraintSetIR {
            ply: None,
            no_drop: false,
            ..effective(formation, i)
        };
        if !gated && !variant.has_grid() && set.is_empty() {
            report.add(
                Code::W005,
                Some(i),
                Field::Name,
                0,
                "no constraint at all: this matches every game".to_string(),
            );
        }
    }
}

/// 1 つの範囲の条件だけで言えること
fn check_scope(variant: Option<usize>, set: &ConstraintSetIR, report: &mut Report<'_>) {
    if set.ply.is_some_and(PlyWindowIR::is_empty) {
        report.add(
            Code::E004,
            variant,
            Field::Ply,
            0,
            "empty ply window: min must be at least 1 and at most max".to_string(),
        );
    }
    for (i, hand) in set.hands.iter().enumerate() {
        let piece = hand.piece.as_str();
        let message = if !hand.is_holdable() {
            format!("\"{piece}\" can never be in hand")
        } else if hand.min_count < 1 {
            format!("hand count of \"{piece}\" must be at least 1")
        } else if hand.min_count > hand.piece.supply() {
            format!(
                "hand asks for {} \"{piece}\" but only {} exist",
                hand.min_count,
                hand.piece.supply()
            )
        } else {
            continue;
        };
        report.add(Code::E005, variant, Field::Hand, i, message);
    }
    for (i, unmoved) in set.unmoved.iter().enumerate() {
        if hirate(unmoved.square) != Some((unmoved.owner, unmoved.piece)) {
            let message = format!(
                "\"{}\" of {} does not start on {} in an even game",
                unmoved.piece.as_str(),
                unmoved.owner.as_str(),
                unmoved.square
            );
            report.add(Code::W002, variant, Field::Unmoved, i, message);
        }
    }
    for (i, path) in set.paths.iter().enumerate() {
        let stuck = path.pieces.iter().find(|piece| !piece.can_promote());
        if let Some(piece) = stuck
            && path.steps.iter().any(|step| step.promoted)
        {
            let message = format!("\"{}\" cannot promote on a \"+\" step", piece.as_str());
            report.add(Code::E015, variant, Field::Path, i, message);
        }
        if let [step] = path.steps.as_slice()
            && !step.promoted
            && let Some((owner, piece)) = hirate(step.square)
            && owner == path.owner
            && path.pieces.contains(piece)
        {
            let message = format!(
                "\"{}\" already stands on {} in the initial position: the path always holds",
                piece.as_str(),
                step.square
            );
            report.add(Code::W001, variant, Field::Path, i, message);
        }
    }
}

/// 1 つのカタログを検証する。もう一方のカタログへの参照は、居るかどうかを見ない
pub fn validate_catalog(catalog: &CatalogIR, spans: Option<&SourceMap>) -> Vec<Diagnostic> {
    validate_set(&[(catalog, spans)])
}

/// 両方のカタログを合わせて検証する。カタログをまたぐ参照と循環もここで見る。
/// 1 つずつの検証の指摘もすべて含む
pub fn validate_linked(
    castles: &CatalogIR,
    strategies: &CatalogIR,
    spans: Option<(&SourceMap, &SourceMap)>,
) -> Vec<Diagnostic> {
    if (castles.kind, strategies.kind) != (CatalogKind::Castle, CatalogKind::Strategy) {
        return vec![Diagnostic::new(
            Code::E000,
            "expected a castle catalog and a strategy catalog, in this order",
        )];
    }
    validate_set(&[
        (castles, spans.map(|spans| spans.0)),
        (strategies, spans.map(|spans| spans.1)),
    ])
}

/// 定義から他の定義への参照 1 つ
struct Reference<'a> {
    field: Field,
    index: usize,
    kind: CatalogKind,
    target: &'a str,
}

const fn field_name(field: Field) -> &'static str {
    match field {
        Field::BelongsTo => "belongs_to",
        Field::Refines => "refines",
        Field::Requires => "requires",
        _ => "excludes",
    }
}

fn references(entry: &EntryIR, kind: CatalogKind) -> Vec<Reference<'_>> {
    let mut out = Vec::new();
    let mut add = |field, index, kind, target| {
        out.push(Reference {
            field,
            index,
            kind,
            target,
        });
    };
    for (i, target) in entry.belongs_to().iter().enumerate() {
        add(Field::BelongsTo, i, kind, target);
    }
    if let Some(formation) = entry.formation() {
        for (i, target) in formation.refines.iter().enumerate() {
            add(Field::Refines, i, kind, target);
        }
        for (field, refs) in [
            (Field::Requires, &formation.requires),
            (Field::Excludes, &formation.excludes),
        ] {
            for (i, reference) in refs.iter().enumerate() {
                add(field, i, reference.kind, &reference.target);
            }
        }
    }
    out
}

fn validate_set(catalogs: &[(&CatalogIR, Option<&SourceMap>)]) -> Vec<Diagnostic> {
    let mut nodes: Vec<Report<'_>> = Vec::new();
    // カタログごとの、名前の索引と、先頭の定義の通し番号
    let mut indexes = Vec::new();
    for &(catalog, spans) in catalogs {
        indexes.push((catalog.kind, nodes.len(), NameIndex::new(catalog)));
        for (i, entry) in catalog.entries.iter().enumerate() {
            let spans = spans.and_then(|spans| spans.entries.get(i));
            nodes.push(Report {
                kind: catalog.kind,
                entry,
                spans,
                found: validate_entry(entry, catalog.kind, spans),
            });
        }
        let start = nodes.len() - catalog.entries.len();
        check_unique(&mut nodes[start..]);
    }
    // None は読んでいないカタログへの参照、Some(None) は居ない相手
    let resolve = |kind: CatalogKind, name: &str| {
        let (_, start, index) = indexes.iter().find(|(known, ..)| *known == kind)?;
        Some(index.get(name).map(|i| start + i))
    };

    let mut taxonomy = vec![Vec::new(); nodes.len()];
    let mut refinement = vec![Vec::new(); nodes.len()];
    let mut gating = vec![Vec::new(); nodes.len()];
    // 前提だけの辺。値は `requires:` の中の順と相手
    let mut required = vec![Vec::new(); nodes.len()];
    let groups: Vec<bool> = nodes
        .iter()
        .map(|node| node.entry.formation().is_none())
        .collect();
    for (from, node) in nodes.iter_mut().enumerate() {
        let entry = node.entry;
        let mut missing: BTreeMap<(CatalogKind, &str), Vec<Reference<'_>>> = BTreeMap::new();
        for reference in references(entry, node.kind) {
            let to = match resolve(reference.kind, reference.target) {
                None => continue,
                Some(None) => {
                    let key = (reference.kind, reference.target);
                    missing.entry(key).or_default().push(reference);
                    continue;
                }
                Some(Some(to)) => to,
            };
            if groups[to] && reference.field != Field::BelongsTo {
                let message = format!(
                    "{} target \"{}\" is a group, which never establishes",
                    field_name(reference.field),
                    reference.target
                );
                node.add(Code::E008, None, reference.field, reference.index, message);
                continue;
            }
            match reference.field {
                Field::BelongsTo => taxonomy[from].push(to),
                Field::Refines => refinement[from].push(to),
                Field::Requires => {
                    gating[from].push(to);
                    required[from].push((reference.index, to));
                }
                _ => gating[from].push(to),
            }
        }
        for ((kind, target), references) in missing {
            let fields: Vec<&str> = references.iter().map(|r| field_name(r.field)).collect();
            let message = format!(
                "\"{target}\" ({}) is not in the {} catalog",
                fields.join(", "),
                kind.as_str()
            );
            node.add(
                Code::E006,
                None,
                references[0].field,
                references[0].index,
                message,
            );
        }
    }

    for (field, name, edges) in [
        (Field::BelongsTo, "belongs_to", &taxonomy),
        (Field::Refines, "refines", &refinement),
        (Field::Requires, "requires/excludes", &gating),
    ] {
        for cycle in cycles(edges) {
            let mut names: Vec<&str> = cycle.iter().map(|&i| nodes[i].entry.name()).collect();
            names.push(names[0]);
            let message = format!("cycle in {name}: {}", names.join(" -> "));
            nodes[cycle[0]].add(Code::E007, None, field, 0, message);
        }
    }
    check_fallback_order(&mut nodes, &gating);
    check_reachable(&mut nodes, &required);
    nodes.into_iter().flat_map(|node| node.found).collect()
}

/// 名前と別名は合わせて、`id` は `id` どうしで重ならない
fn check_unique(nodes: &mut [Report<'_>]) {
    let mut names = BTreeMap::new();
    let mut ids = BTreeMap::new();
    for node in nodes {
        let entry = node.entry;
        let all = std::iter::once((Field::Name, 0, entry.name())).chain(
            entry
                .aliases()
                .iter()
                .enumerate()
                .map(|(i, alias)| (Field::Aliases, i, alias.as_str())),
        );
        for (field, index, name) in all {
            if let Some(other) = names.insert(name, entry.name()) {
                let message = format!("name \"{name}\" is already used by \"{other}\"");
                node.add(Code::E000, None, field, index, message);
            }
        }
        if let Some(other) = ids.insert(entry.id(), entry.name())
            && other != entry.name()
        {
            let message = format!("id \"{}\" is already used by \"{other}\"", entry.id());
            node.add(Code::E000, None, Field::Id, 0, message);
        }
    }
}

/// 終局時の代替の囲いは、ほかの囲いがどれも成立していないことを見てから成立する。
/// 終局時の囲いがそれを (間に何を挟んでも) 待つと、互いに相手を待つ循環になる (E007)
fn check_fallback_order(nodes: &mut [Report<'_>], gating: &[Vec<usize>]) {
    // 代替かどうか。終局時の囲いでなければ None
    let closing: Vec<Option<bool>> = nodes
        .iter()
        .map(|node| {
            let formation = node.entry.formation()?;
            (node.kind == CatalogKind::Castle && formation.evaluate == Evaluate::GameEnd)
                .then(|| formation.role.is_fallback())
        })
        .collect();
    for from in 0..nodes.len() {
        if closing[from] != Some(false) {
            continue;
        }
        let mut seen = vec![false; nodes.len()];
        let mut stack = gating[from].clone();
        let mut found = None;
        while let Some(at) = stack.pop() {
            if std::mem::replace(&mut seen[at], true) {
                continue;
            }
            if closing[at] == Some(true) {
                found = Some(at);
                break;
            }
            stack.extend(&gating[at]);
        }
        let Some(fallback) = found else {
            continue;
        };
        let ungated = nodes[from]
            .entry
            .formation()
            .is_some_and(|formation| formation.requires.is_empty());
        let field = if ungated {
            Field::Excludes
        } else {
            Field::Requires
        };
        let message = format!(
            "cycle in requires/excludes: \"{}\" waits for the fallback castle \"{}\", which \
             waits for every other game_end castle",
            nodes[from].entry.name(),
            nodes[fallback].entry.name()
        );
        nodes[from].add(Code::E007, None, field, 0, message);
    }
}

/// 前提が成立しうる最初の手数が、自分の窓の終わりより後なら成立しない (E016)
fn check_reachable(nodes: &mut [Report<'_>], required: &[Vec<(usize, usize)>]) {
    let windows: Vec<Vec<PlyWindowIR>> = nodes
        .iter()
        .map(|node| {
            let Some(formation) = node.entry.formation() else {
                return Vec::new();
            };
            let open = PlyWindowIR {
                min: None,
                max: None,
            };
            (0..formation.variants.len())
                .map(|i| effective(formation, i).ply.unwrap_or(open))
                .collect()
        })
        .collect();
    // 前提の前提も待つ。値は増えるだけで上限があるので、循環があっても止まる
    let mut earliest: Vec<u32> = windows
        .iter()
        .map(|windows| {
            windows
                .iter()
                .map(|w| w.min.unwrap_or(1))
                .min()
                .unwrap_or(1)
        })
        .collect();
    loop {
        let mut changed = false;
        for (node, edges) in required.iter().enumerate() {
            for &(_, to) in edges {
                if earliest[node] < earliest[to] {
                    earliest[node] = earliest[to];
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (from, edges) in required.iter().enumerate() {
        for &(index, to) in edges {
            let ready = earliest[to];
            let target = nodes[to].entry.name().to_string();
            for (i, window) in windows[from].iter().enumerate() {
                let Some(max) = window.max.filter(|_| !window.is_empty()) else {
                    continue;
                };
                if ready > max {
                    let message = format!(
                        "must establish by ply {max}, but required \"{target}\" cannot establish \
                         before ply {ready}"
                    );
                    nodes[from].add(Code::E016, Some(i), Field::Requires, index, message);
                }
            }
        }
    }
}
