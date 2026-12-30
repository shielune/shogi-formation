//! 囲いと戦法を 1 つにつないだ走査器 (docs/dsl-v2.md §6.3)。
//!
//! # 走査の順
//!
//! 定義を `requires` と `excludes` の依存の順に並べておき、1 手ごとに、照らし直すきっかけの
//! あった定義をその順で照らす。前提が同じ手で成立しても、照らすときにはもう見えている。
//! 前提は成立を記す前に見るので、形だけが先に揃った定義は記されず、前提が成立した手で
//! 形がまだ残っていればそこで成立する。
//!
//! 依存の無いものどうしでは、終局時の `role: fallback` の囲いを後に、残りはカタログの順に置く。
//! 「ほかの囲いが成立していれば出さない」を見るためで、終局時の囲いがその代替の囲いを
//! 待つ組は検証器が断る (E007) ので、代替の囲いはどの終局時の囲いよりも後になる。
//!
//! # 仕様に書かれていない所の取り決め
//!
//! - 0 手の棋譜 (最初の手から不正なものも) では何も成立しない
//! - `evaluate: game_end` の定義は、終局時に両方の陣営で照らす。手数の窓には合法手の数を、
//!   決め手には最後の手を使う。記す手数だけが戦端の手数になる
//! - 代替の囲いを抑えるのは終局時だけ。`evaluate: on_move` の代替の囲いは普通に成立し、
//!   代表の札を選ぶときに後ろへ回る

use std::collections::BinaryHeap;

use super::diagnostic::{Code, Diagnostic};
use super::graph::NameIndex;
use super::history::MAX_PLIES;
use super::ir::{CatalogIR, CatalogKind, Evaluate, FormationIR, SideScope};
use super::path_fsm::PathTable;
use super::plan::{SharedTriggers, State, Triggers, Variant};
use super::ranking::Ranking;
use super::validate::validate_linked;
use crate::board::{BISHOP, BLACK, HAND_TYPES, KING, Move, NO_PIECE, Position, WHITE, unpromoted};
use crate::plan::Flips;
use crate::scan::MOVE_BYTES;

/// 成立した定義 1 つ
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DetectionEvent {
    /// 囲いのカタログの項目に 0 から、続けて戦法のカタログの項目に振った番号
    /// (分類の節も番号を取る)
    pub def_id: u32,
    pub side: u8,
    pub ply: u16,
    /// 成り立った変化のうち最初のもの
    pub variant_index: u16,
}

/// 1 局の、片方のカタログの結果
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogScan {
    /// 成立したもの全部。並びは [`Ranking::sort_events`]
    pub events: Vec<DetectionEvent>,
    /// `[先手, 後手]` の代表の札
    pub main_tags: [Option<DetectionEvent>; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameScan {
    /// 合法な手の数。不正な手に当たればその手前まで
    pub legal_plies: u16,
    pub castles: CatalogScan,
    pub strategies: CatalogScan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanOptions {
    /// 指した側だけを照らす。偽なら毎手両方の陣営を照らす
    pub mover_only: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        ScanOptions { mover_only: true }
    }
}

/// 番号から引く、定義の素性
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub kind: CatalogKind,
    pub id: String,
    pub name: String,
}

/// 前提 1 つ
#[derive(Clone, Copy, Debug)]
pub(super) struct Gate {
    pub node: u16,
    pub scope: SideScope,
    /// `excludes:` か
    pub excluded: bool,
}

/// 照らす定義 1 つ。番号は依存の順
#[derive(Clone, Debug)]
pub(super) struct Node {
    pub def_id: u32,
    pub gates: Vec<Gate>,
    /// この定義の成立を `requires:` で待つ定義
    dependents: Vec<(u16, SideScope)>,
    pub variants: std::ops::Range<usize>,
    pub game_end: bool,
    castle: bool,
    fallback: bool,
}

#[derive(Clone, Debug)]
pub struct LinkedEngine {
    definitions: Vec<Definition>,
    pub(super) nodes: Vec<Node>,
    pub(super) variants: Vec<Variant>,
    pub(super) table: PathTable,
    triggers: [Triggers; 2],
    shared: SharedTriggers,
    flips: [Flips; 2],
    rankings: [Ranking; 2],
    warnings: Vec<Diagnostic>,
    hirate: Start,
}

/// 局の始まりの状態
#[derive(Clone, Debug)]
struct Start {
    state: State,
    sat: [Vec<u8>; 2],
}

fn limit_error(what: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::new(
        Code::E000,
        format!("too many {what} to compile into one engine"),
    )]
}

impl LinkedEngine {
    /// 2 つのカタログを合わせて検証し、走査できる形にする。誤りが 1 つでもあれば、
    /// 警告も含めた全部の指摘を返す
    pub fn compile(
        castles: &CatalogIR,
        strategies: &CatalogIR,
    ) -> Result<LinkedEngine, Vec<Diagnostic>> {
        let warnings = validate_linked(castles, strategies, None);
        if warnings.iter().any(Diagnostic::is_error) {
            return Err(warnings);
        }
        let catalogs = [castles, strategies].map(|catalog| {
            let mut catalog = catalog.clone();
            catalog.normalize();
            catalog
        });
        let offset = catalogs[0].entries.len();
        let entries = || catalogs.iter().flat_map(|catalog| &catalog.entries);
        let formations: Vec<Option<&FormationIR>> =
            entries().map(|entry| entry.formation()).collect();
        if formations.len() >= usize::from(u16::MAX) {
            return Err(limit_error("definitions"));
        }

        let order = {
            let indexes = catalogs.each_ref().map(NameIndex::new);
            Order::new(&formations, |kind, name| match kind {
                CatalogKind::Castle => indexes[0].get(name),
                CatalogKind::Strategy => indexes[1].get(name).map(|i| offset + i),
            })
        };
        let mut table = PathTable::default();
        let mut variants = Vec::new();
        let mut nodes: Vec<Node> = Vec::new();
        for (rank, (def, gates)) in order.nodes.into_iter().enumerate() {
            let Some(formation) = formations[def] else {
                continue;
            };
            let first = variants.len();
            for index in 0..formation.variants.len() {
                let variant = Variant::new(formation, rank as u16, index, &mut table)
                    .ok_or_else(|| limit_error("paths"))?;
                variants.push(variant);
            }
            for gate in gates.iter().filter(|gate| !gate.excluded) {
                nodes[usize::from(gate.node)]
                    .dependents
                    .push((rank as u16, gate.scope));
            }
            nodes.push(Node {
                def_id: def as u32,
                gates,
                dependents: Vec::new(),
                variants: first..variants.len(),
                game_end: formation.evaluate == Evaluate::GameEnd,
                castle: def < offset,
                fallback: formation.role.is_fallback(),
            });
        }
        if variants.len() >= usize::from(u16::MAX) {
            return Err(limit_error("variants"));
        }

        // 終局時にだけ照らす定義は、どのきっかけでも引かない
        let live: Vec<Variant> = variants
            .iter()
            .filter(|variant| !nodes[usize::from(variant.node)].game_end)
            .cloned()
            .collect();
        let tracks = table.len() * 2;
        let triggers = [BLACK, WHITE].map(|side| Triggers::build(&live, side, tracks));
        // 変化の番号はずらせないので、照合の無いものとして入れておく
        let flips = [0, 1].map(|side| {
            Flips::build(variants.iter().map(|variant| {
                if nodes[usize::from(variant.node)].game_end {
                    &[][..]
                } else {
                    &*variant.shapes[side].checks
                }
            }))
        });
        let hirate = Start::new(&Position::hirate(), &table, &variants);
        Ok(LinkedEngine {
            definitions: catalogs
                .iter()
                .flat_map(|catalog| {
                    catalog.entries.iter().map(|entry| Definition {
                        kind: catalog.kind,
                        id: entry.id().to_string(),
                        name: entry.name().to_string(),
                    })
                })
                .collect(),
            rankings: [
                Ranking::new(&catalogs[0], 0),
                Ranking::new(&catalogs[1], offset as u32),
            ],
            shared: SharedTriggers::build(&live),
            nodes,
            variants,
            table,
            triggers,
            flips,
            warnings,
            hirate,
        })
    }

    /// コンパイルのときに出た警告
    pub fn warnings(&self) -> &[Diagnostic] {
        &self.warnings
    }

    /// `def_id` の順の定義
    pub fn definitions(&self) -> &[Definition] {
        &self.definitions
    }

    /// 名前から `def_id` を引く (別名では引けない)
    pub fn def_id(&self, kind: CatalogKind, name: &str) -> Option<u32> {
        self.definitions
            .iter()
            .position(|def| def.kind == kind && def.name == name)
            .map(|i| i as u32)
    }

    pub fn ranking(&self, kind: CatalogKind) -> &Ranking {
        &self.rankings[usize::from(kind == CatalogKind::Strategy)]
    }

    /// 平手の 1 局を走査する。`usis` は lib.rs の「棋譜の符号」(1 手 5 バイト)
    pub fn scan_game(&self, usis: &[u8], options: ScanOptions) -> GameScan {
        self.finish(self.live(None), usis, options)
    }

    /// 平手でない局面から始まる 1 局を走査する
    pub fn scan_game_from(
        &self,
        initial: &Position,
        usis: &[u8],
        options: ScanOptions,
    ) -> GameScan {
        self.finish(self.live(Some(initial)), usis, options)
    }

    /// `initial` を省けば平手
    pub(super) fn live(&self, initial: Option<&Position>) -> Live<'_> {
        let start = match initial {
            None => self.hirate.clone(),
            Some(initial) => Start::new(initial, &self.table, &self.variants),
        };
        let words = self.nodes.len().div_ceil(64);
        Live {
            engine: self,
            state: start.state,
            sat: start.sat,
            established: vec![[None; 2]; self.nodes.len()],
            queued: [vec![0; words], vec![0; words]],
            windows: 0,
            ply: 0,
            last: None,
            castled: [false; 2],
            events: Vec::new(),
        }
    }

    fn finish(&self, mut live: Live<'_>, usis: &[u8], options: ScanOptions) -> GameScan {
        live.play_all(usis, options, MAX_PLIES);
        live.game_end();
        let castles = self.rankings[0].len() as u32;
        let (first, second): (Vec<_>, Vec<_>) = live
            .events
            .into_iter()
            .partition(|event| event.def_id < castles);
        let [castles, strategies] = [(0, first), (1, second)].map(|(i, mut events)| {
            let ranking = &self.rankings[i];
            ranking.sort_events(&mut events);
            CatalogScan {
                main_tags: [BLACK, WHITE].map(|side| ranking.select_main_tag(&events, side)),
                events,
            }
        });
        GameScan {
            legal_plies: live.ply,
            castles,
            strategies,
        }
    }
}

/// 照らす順
struct Order {
    /// `(定義の番号, 前提)`。前提の `node` は、この並びでの番号
    nodes: Vec<(usize, Vec<Gate>)>,
}

impl Order {
    /// 循環と居ない相手は検証器が断っている
    fn new(
        formations: &[Option<&FormationIR>],
        resolve: impl Fn(CatalogKind, &str) -> Option<usize>,
    ) -> Order {
        // 相手がまだ定義の番号のままの前提
        let targets: Vec<Vec<(usize, SideScope, bool)>> = formations
            .iter()
            .map(|formation| {
                let Some(formation) = formation else {
                    return Vec::new();
                };
                let requires = formation.requires.iter().map(|r| (r, false));
                let excludes = formation.excludes.iter().map(|r| (r, true));
                requires
                    .chain(excludes)
                    .filter_map(|(r, excluded)| {
                        Some((resolve(r.kind, &r.target)?, r.side, excluded))
                    })
                    .collect()
            })
            .collect();
        let mut waiting: Vec<usize> = targets.iter().map(Vec::len).collect();
        let mut waited_by = vec![Vec::new(); formations.len()];
        for (def, targets) in targets.iter().enumerate() {
            for &(target, ..) in targets {
                waited_by[target].push(def);
            }
        }
        // 小さいものから出す。終局時の代替の囲いは最後
        let key = |def: usize| {
            let fallback = formations[def]
                .is_some_and(|f| f.role.is_fallback() && f.evaluate == Evaluate::GameEnd);
            std::cmp::Reverse((fallback, def))
        };
        let mut ready: BinaryHeap<_> = (0..formations.len())
            .filter(|&def| formations[def].is_some() && waiting[def] == 0)
            .map(key)
            .collect();
        let mut rank_of = vec![0u16; formations.len()];
        let mut nodes = Vec::new();
        while let Some(std::cmp::Reverse((_, def))) = ready.pop() {
            rank_of[def] = nodes.len() as u16;
            let gates = targets[def]
                .iter()
                .map(|&(target, scope, excluded)| Gate {
                    node: rank_of[target],
                    scope,
                    excluded,
                })
                .collect();
            nodes.push((def, gates));
            for &next in &waited_by[def] {
                waiting[next] -= 1;
                if waiting[next] == 0 {
                    ready.push(key(next));
                }
            }
        }
        Order { nodes }
    }
}

impl Start {
    fn new(initial: &Position, table: &PathTable, variants: &[Variant]) -> Start {
        Start {
            state: State::new(initial, table),
            sat: [0, 1].map(|side| {
                let count = |variant: &Variant| {
                    let checks = variant.shapes[side].checks.iter();
                    checks
                        .filter(|&&(sq, bits)| bits & 1 << initial.cells[usize::from(sq)] != 0)
                        .count() as u8
                };
                variants.iter().map(count).collect()
            }),
        }
    }
}

/// 走査の途中の 1 局
#[derive(Clone, Debug)]
pub(super) struct Live<'e> {
    engine: &'e LinkedEngine,
    pub state: State,
    /// `[陣営][変化]` の、成り立っている升の照合の数
    sat: [Vec<u8>; 2],
    /// 定義の、陣営ごとの成立した手数
    pub established: Vec<[Option<u16>; 2]>,
    /// `[陣営]` の、次に照らす定義の bit。その陣営を照らすまで溜まる
    queued: [Vec<u64>; 2],
    /// 手数の窓に入った分の数
    windows: usize,
    pub ply: u16,
    pub last: Option<Move>,
    /// `[陣営]` に代替でない囲いが成立したか
    castled: [bool; 2],
    events: Vec<DetectionEvent>,
}

fn enqueue(queue: &mut [u64], nodes: &[u16]) {
    for &node in nodes {
        queue[usize::from(node) / 64] |= 1 << (node % 64);
    }
}

/// `scope` を `side` から見たとき、成立を見る陣営
pub(super) const fn scope_sides(scope: SideScope, side: u8) -> &'static [u8] {
    match (scope, side) {
        (SideScope::Any, _) => &[BLACK, WHITE],
        (SideScope::Own, BLACK) | (SideScope::Opponent, WHITE) => &[BLACK],
        _ => &[WHITE],
    }
}

impl Live<'_> {
    /// 不正な手か `limit` 手まで指し進めながら照らす
    pub fn play_all(&mut self, usis: &[u8], options: ScanOptions, limit: u16) {
        for usi in usis.as_chunks::<MOVE_BYTES>().0 {
            if self.ply >= limit {
                break;
            }
            match self.state.pos.move_from_usi(usi) {
                Some(m) if self.state.pos.is_valid_move(&m) => self.step(&m, options),
                _ => break,
            }
        }
    }

    fn step(&mut self, m: &Move, options: ScanOptions) {
        let engine = self.engine;
        let Live {
            state, sat, queued, ..
        } = self;
        self.ply += 1;
        let ply = self.ply;
        let old_to = state.pos.cells[usize::from(m.to)];
        let old_from = (!m.is_drop()).then(|| (m.from, state.pos.cells[usize::from(m.from)]));
        state.play(&engine.table, m, ply, |track| {
            let side = usize::from(track % 2);
            let nodes = engine.triggers[side].tracks.get(usize::from(track));
            enqueue(&mut queued[side], nodes);
        });
        let now = state.pos.cells[usize::from(m.to)];
        for side in 0..2 {
            let queue = &mut queued[side];
            let triggers = &engine.triggers[side];
            for (sq, old, new) in old_from
                .map(|(from, old)| (from, old, 0))
                .into_iter()
                .chain([(m.to, old_to, now)])
                .filter(|(_, old, new)| old != new)
            {
                let key = Flips::key(usize::from(sq), old, new);
                for &id in engine.flips[side].down(key) {
                    sat[side][usize::from(id)] -= 1;
                }
                for &id in engine.flips[side].up(key) {
                    let count = &mut sat[side][usize::from(id)];
                    *count += 1;
                    let variant = &engine.variants[usize::from(id)];
                    if usize::from(*count) == variant.shapes[side].checks.len() {
                        enqueue(queue, &[variant.node]);
                    }
                }
            }
            let arrival = usize::from(m.to) * 32 + usize::from(now);
            enqueue(queue, triggers.arrivals.get(arrival));
            if m.captured != NO_PIECE {
                let basic = unpromoted(m.captured);
                if usize::from(basic) < HAND_TYPES {
                    let hand = usize::from(m.color) * HAND_TYPES + usize::from(basic);
                    enqueue(queue, triggers.hands.get(hand));
                }
                if basic == BISHOP {
                    enqueue(queue, &engine.shared.bishop);
                }
            }
        }
        let mover = usize::from(m.color);
        if m.piece_type == KING {
            enqueue(&mut queued[mover], &engine.shared.king);
        }
        let finish = engine.triggers[mover].finish.get(usize::from(m.to));
        enqueue(&mut queued[mover], finish);
        while let Some(&(lo, node)) = engine.shared.windows.get(self.windows) {
            if lo > u32::from(ply) {
                break;
            }
            self.windows += 1;
            for queue in &mut *queued {
                enqueue(queue, &[node]);
            }
        }
        self.last = Some(*m);
        self.sweep(if options.mover_only {
            std::slice::from_ref(&m.color)
        } else {
            &[BLACK, WHITE]
        });
    }

    /// 溜まった定義を依存の順に照らす。途中で成立した定義を待つ定義は必ず後ろに居るので、
    /// 前から 1 度通るだけで済む
    fn sweep(&mut self, sides: &[u8]) {
        for word in 0..self.queued[0].len() {
            loop {
                let bits = sides
                    .iter()
                    .fold(0, |bits, &side| bits | self.queued[usize::from(side)][word]);
                if bits == 0 {
                    break;
                }
                let lowest = bits.isolate_lowest_one();
                let node = (word * 64) as u16 + bits.trailing_zeros() as u16;
                for &side in sides {
                    let queue = &mut self.queued[usize::from(side)][word];
                    if *queue & lowest != 0 {
                        *queue &= !lowest;
                        self.evaluate(node, side);
                    }
                }
            }
        }
    }

    fn evaluate(&mut self, node: u16, side: u8) {
        let engine = self.engine;
        let this = &engine.nodes[usize::from(node)];
        debug_assert!(!this.game_end);
        if self.established[usize::from(node)][usize::from(side)].is_some()
            || !this.gates.iter().all(|gate| self.gate_open(gate, side))
        {
            return;
        }
        let ply = u32::from(self.ply);
        let found = this.variants.clone().find(|&id| {
            let variant = &engine.variants[id];
            let whole = usize::from(self.sat[usize::from(side)][id])
                == variant.shapes[usize::from(side)].checks.len();
            debug_assert_eq!(whole, variant.cells_hold(&self.state, side));
            whole
                && variant.in_window(ply)
                && variant.finish_holds(side, self.last.as_ref())
                && variant.holds_beyond_cells(&self.state, side)
        });
        if let Some(id) = found {
            self.establish(node, side, self.ply, engine.variants[id].index);
        }
    }

    fn establish(&mut self, node: u16, side: u8, ply: u16, variant_index: u16) {
        let this = &self.engine.nodes[usize::from(node)];
        self.established[usize::from(node)][usize::from(side)] = Some(ply);
        self.castled[usize::from(side)] |= this.castle && !this.fallback;
        self.events.push(DetectionEvent {
            def_id: this.def_id,
            side,
            ply,
            variant_index,
        });
        for &(dependent, scope) in &this.dependents {
            debug_assert!(dependent > node);
            if self.engine.nodes[usize::from(dependent)].game_end {
                continue;
            }
            // 「相手の」は互いに逆から見ても同じ向きなので、待つ側もそのまま引ける
            for &waiter in scope_sides(scope, side) {
                enqueue(&mut self.queued[usize::from(waiter)], &[dependent]);
            }
        }
    }

    pub fn gate_open(&self, gate: &Gate, side: u8) -> bool {
        let sides = &self.established[usize::from(gate.node)];
        let hit = scope_sides(gate.scope, side)
            .iter()
            .any(|&side| sides[usize::from(side)].is_some());
        hit != gate.excluded
    }

    fn game_end(&mut self) {
        if self.ply == 0 {
            return;
        }
        let engine = self.engine;
        let recorded = self.state.history.outbreak_turn().unwrap_or(self.ply);
        for (node, this) in (0u16..).zip(&engine.nodes).filter(|(_, n)| n.game_end) {
            for side in [BLACK, WHITE] {
                if this.fallback && self.castled[usize::from(side)]
                    || !this.gates.iter().all(|gate| self.gate_open(gate, side))
                {
                    continue;
                }
                let found = engine.variants[this.variants.clone()]
                    .iter()
                    .find(|v| v.holds(&self.state, side, u32::from(self.ply), self.last.as_ref()));
                if let Some(variant) = found {
                    self.establish(node, side, recorded, variant.index);
                }
            }
        }
    }
}
