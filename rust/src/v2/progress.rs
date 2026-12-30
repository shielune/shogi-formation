//! 成立まで何が足りないかと、あと 1 手で成立するか (docs/dsl-v2.md §6.5)。
//!
//! 走査と同じ盤・履歴・前提の成立 (`Live`) をその手数まで進めて照らすので、走査の答えと
//! 食い違わない。
//!
//! # あと 1 手 (`one_away`)
//!
//! 近似はせず、`side` の合法手を 1 つずつ指してみて、走査ならその手で成立と言うかを見る。
//! 打った駒で埋めてよいか (`no_drop`)、飛車の筋を崩さないか、前提が済んでいるか (その手で
//! 同時に成立するものを含む)、`excludes:` の相手がその手で成立してしまわないか、まで入る。
//!
//! - もう全部揃っている変化と、終局時に照らす定義は、1 手で「成立する」とは言わない
//! - 相手の番なら、相手が何もしなかったとして `side` が続けて指すときを見る。手数は 2 つ進める

use super::engine::{LinkedEngine, Live, ScanOptions, scope_sides};
use super::history::MAX_PLIES;
use super::ir::{CellMatcher, PieceOwner, SideScope};
use super::plan::{State, Variant, accept_cell, wants_own_piece};
use crate::board::{HAND_TYPES, KING, Move, NO_PIECE, NO_SQUARE, Position, cell_color, cell_type};
use crate::defs::rotate;

/// `MissingCondition::Prerequisite` の `side` で、どちらの陣営でもよいこと
pub const ANY_SIDE: u8 = 2;

/// 変化 1 つの進み具合。升・領域・持駒・前提・履歴の条件を、それぞれ 1 件と数える
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressReport {
    pub def_id: u32,
    pub variant_index: u16,
    pub matched_count: u16,
    pub total_count: u16,
    pub one_away: bool,
    pub missing: Vec<MissingCondition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingCondition {
    /// `square` は盤の上の升 (後手から見るときも回したあと) の添字
    Cell {
        square: u8,
        expected: CellExpectation,
    },
    /// `where:` (共通・変化の順)、続けて OR 群 (番号の順) を通した番号
    Region {
        region_index: u16,
    },
    /// `owner` は 0 が自分、1 が相手
    Hand {
        owner: u8,
        piece: u8,
        need: u8,
        have: u8,
    },
    /// 成立を待っている定義。`side` は盤の上の陣営か [`ANY_SIDE`]
    Prerequisite {
        target_def_id: u32,
        side: u8,
    },
    History {
        kind: HistoryMissingKind,
    },
}

/// 升に求めるもの。持ち主は `side` から見る
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellExpectation {
    pub matcher: CellMatcher,
    /// 打ったままの駒では埋まらない (`no_drop`)
    pub not_dropped: bool,
}

/// 盤面と持駒のほかの条件。番号は、共通・変化の順に並べた同じ種類の条件の中の順
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryMissingKind {
    /// 今の手数が窓の外
    Ply {
        min: Option<u32>,
        max: Option<u32>,
    },
    /// 最後の手が `finish:` のどれでもない
    Finish,
    Unmoved {
        index: u16,
    },
    Path {
        index: u16,
    },
    Igyoku {
        expected: bool,
    },
    BishopExchange,
    /// `excludes:` の相手がもう成立している。この先も戻らない
    Excluded {
        target_def_id: u32,
        side: u8,
    },
}

/// 尋ねた手数まで、合法な手が続いていない
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlyOutOfRange {
    pub legal_plies: u16,
}

impl std::fmt::Display for PlyOutOfRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the game has only {} legal plies", self.legal_plies)
    }
}

impl LinkedEngine {
    /// `ply` 手目を指したあとの局面で、`side` から見た全部の変化の進み具合を `def_id` と
    /// 変化の順に返す。`exclude` の定義は飛ばす (もう成立したものを除きたいとき)
    pub fn inspect_progress(
        &self,
        usis: &[u8],
        ply: u16,
        side: u8,
        exclude: &[u32],
        options: ScanOptions,
    ) -> Result<Vec<ProgressReport>, PlyOutOfRange> {
        self.progress_of(self.live(None), usis, ply, side, exclude, options)
    }

    /// [`LinkedEngine::inspect_progress`] の、平手でない局面から始まるもの
    pub fn inspect_progress_from(
        &self,
        initial: &Position,
        usis: &[u8],
        ply: u16,
        side: u8,
        exclude: &[u32],
        options: ScanOptions,
    ) -> Result<Vec<ProgressReport>, PlyOutOfRange> {
        self.progress_of(self.live(Some(initial)), usis, ply, side, exclude, options)
    }

    fn progress_of(
        &self,
        mut live: Live<'_>,
        usis: &[u8],
        ply: u16,
        side: u8,
        exclude: &[u32],
        options: ScanOptions,
    ) -> Result<Vec<ProgressReport>, PlyOutOfRange> {
        live.play_all(usis, options, ply.min(MAX_PLIES));
        if live.ply < ply {
            return Err(PlyOutOfRange {
                legal_plies: live.ply,
            });
        }
        let futures = Futures::new(self, &live, side, options);
        let mut reports = Vec::new();
        for (rank, node) in (0u16..).zip(&self.nodes) {
            if exclude.contains(&node.def_id) {
                continue;
            }
            for variant in &self.variants[node.variants.clone()] {
                let (total, missing) = self.missing(&live, rank, variant, side);
                reports.push(ProgressReport {
                    def_id: node.def_id,
                    variant_index: variant.index,
                    matched_count: total - missing.len() as u16,
                    total_count: total,
                    one_away: !missing.is_empty()
                        && !node.game_end
                        && futures.any_match(rank, variant, &missing),
                    missing,
                });
            }
        }
        reports.sort_by_key(|report| (report.def_id, report.variant_index));
        Ok(reports)
    }

    /// 条件の数と、そのうち成り立っていないもの
    fn missing(
        &self,
        live: &Live<'_>,
        rank: u16,
        variant: &Variant,
        side: u8,
    ) -> (u16, Vec<MissingCondition>) {
        let mut found = Checklist::default();
        let state = &live.state;
        let shape = &variant.shapes[usize::from(side)];
        for cell in &variant.cells {
            let square = rotate(cell.square.index() as u8, side);
            let not_dropped = variant.no_drop && wants_own_piece(cell.matcher);
            let accept = accept_cell(cell.matcher, side);
            let holds = accept & 1 << state.pos.cells[usize::from(square)] != 0
                && !(not_dropped && state.history.dropped(side) & 1 << square != 0);
            found.check(holds, || MissingCondition::Cell {
                square,
                expected: CellExpectation {
                    matcher: cell.matcher,
                    not_dropped,
                },
            });
        }
        for (region_index, region) in (0..).zip(&shape.regions) {
            found.check(state.region_holds(region, side), || {
                MissingCondition::Region { region_index }
            });
        }
        for hand in &variant.hands {
            let have = state.hand_count(hand, side);
            found.check(have >= hand.min_count, || MissingCondition::Hand {
                owner: u8::from(hand.owner == PieceOwner::Opponent),
                piece: hand.piece as u8,
                need: hand.min_count as u8,
                have: have as u8,
            });
        }
        for gate in &self.nodes[usize::from(rank)].gates {
            let target_def_id = self.nodes[usize::from(gate.node)].def_id;
            let holds = live.gate_open(gate, side);
            let side = match gate.scope {
                SideScope::Any => ANY_SIDE,
                scope => scope_sides(scope, side)[0],
            };
            found.check(holds, || {
                if gate.excluded {
                    MissingCondition::History {
                        kind: HistoryMissingKind::Excluded {
                            target_def_id,
                            side,
                        },
                    }
                } else {
                    MissingCondition::Prerequisite {
                        target_def_id,
                        side,
                    }
                }
            });
        }

        let mut history = |holds: bool, kind: HistoryMissingKind| {
            found.check(holds, || MissingCondition::History { kind });
        };
        if let Some(ply) = variant.ply {
            history(
                variant.in_window(live.ply.into()),
                HistoryMissingKind::Ply {
                    min: ply.min,
                    max: ply.max,
                },
            );
        }
        if !variant.finish.is_empty() {
            history(
                variant.finish_holds(side, live.last.as_ref()),
                HistoryMissingKind::Finish,
            );
        }
        for (index, unmoved) in (0..).zip(&variant.unmoved) {
            history(
                state.unmoved_holds(unmoved, side),
                HistoryMissingKind::Unmoved { index },
            );
        }
        for (index, &track) in (0..).zip(&shape.tracks) {
            history(
                state.paths.is_completed(track),
                HistoryMissingKind::Path { index },
            );
        }
        if let Some(expected) = variant.igyoku {
            history(
                state.history.igyoku(side) == expected,
                HistoryMissingKind::Igyoku { expected },
            );
        }
        if let Some(rule) = variant.bishop {
            history(
                state.history.bishop_exchange_holds(&rule, side),
                HistoryMissingKind::BishopExchange,
            );
        }
        (found.total, found.missing)
    }
}

#[derive(Default)]
struct Checklist {
    total: u16,
    missing: Vec<MissingCondition>,
}

impl Checklist {
    fn check(&mut self, holds: bool, missing: impl FnOnce() -> MissingCondition) {
        self.total += 1;
        if !holds {
            self.missing.push(missing());
        }
    }
}

/// `side` の合法手を 1 つずつ指した後の姿
struct Futures<'a> {
    engine: &'a LinkedEngine,
    live: &'a Live<'a>,
    side: u8,
    /// その 1 手の手数
    ply: u32,
    options: ScanOptions,
    after: Vec<(Move, State)>,
}

impl<'a> Futures<'a> {
    fn new(
        engine: &'a LinkedEngine,
        live: &'a Live<'a>,
        side: u8,
        options: ScanOptions,
    ) -> Futures<'a> {
        let mut before = live.state.clone();
        // 相手の番なら、相手が何もせずに手番が回ってきたことにする
        let passed = u16::from(before.pos.turn != side);
        before.pos.turn = side;
        let ply = live.ply + 1 + passed;
        let after = legal_moves(&before.pos)
            .into_iter()
            .map(|m| {
                let mut state = before.clone();
                state.play(&engine.table, &m, ply, |_| {});
                (m, state)
            })
            .collect();
        Futures {
            engine,
            live,
            side,
            ply: ply.into(),
            options,
            after,
        }
    }

    /// どれかの手で、この変化が前提も含めて成り立つか
    fn any_match(&self, rank: u16, variant: &Variant, missing: &[MissingCondition]) -> bool {
        // 1 手で中身の変わる升は 2 つまで
        let cells = missing
            .iter()
            .filter(|m| matches!(m, MissingCondition::Cell { .. }))
            .count();
        if cells > 2 || !variant.in_window(self.ply) {
            return false;
        }
        self.after.iter().any(|(m, state)| {
            variant.holds(state, self.side, self.ply, Some(m)) && {
                let mut future = Future {
                    all: self,
                    m,
                    state,
                    known: vec![[None; 2]; self.engine.nodes.len()],
                };
                future.gates_open(rank, self.side)
            }
        })
    }
}

/// 1 手指した後の、前提の成立
struct Future<'a> {
    all: &'a Futures<'a>,
    m: &'a Move,
    state: &'a State,
    known: Vec<[Option<bool>; 2]>,
}

impl Future<'_> {
    fn gates_open(&mut self, rank: u16, side: u8) -> bool {
        let engine = self.all.engine;
        engine.nodes[usize::from(rank)].gates.iter().all(|gate| {
            let hit = scope_sides(gate.scope, side)
                .iter()
                .any(|&side| self.established(gate.node, side));
            hit != gate.excluded
        })
    }

    /// その手を指し終えたとき、もう成立しているか
    fn established(&mut self, rank: u16, side: u8) -> bool {
        let (node, slot) = (usize::from(rank), usize::from(side));
        if self.all.live.established[node][slot].is_some() {
            return true;
        }
        let this = &self.all.engine.nodes[node];
        if this.game_end || self.all.options.mover_only && side != self.m.color {
            return false;
        }
        if let Some(known) = self.known[node][slot] {
            return known;
        }
        let holds = self.all.engine.variants[this.variants.clone()]
            .iter()
            .any(|v| v.holds(self.state, side, self.all.ply, Some(self.m)))
            && self.gates_open(rank, side);
        self.known[node][slot] = Some(holds);
        holds
    }
}

/// 手番の側の合法手。tsshogi が通してしまう「玉を打つ手」は入れない
pub(super) fn legal_moves(pos: &Position) -> Vec<Move> {
    let mut moves = Vec::new();
    let mut push = |from: u8, to: u8, piece_type: u8, promote: bool| {
        let captured = match pos.cells[usize::from(to)] {
            0 => NO_PIECE,
            c => cell_type(c),
        };
        let m = Move {
            from,
            to,
            piece_type,
            color: pos.turn,
            promote,
            captured,
        };
        if captured != KING && pos.is_valid_move(&m) {
            moves.push(m);
        }
    };
    for (from, &c) in (0u8..).zip(&pos.cells) {
        if c == 0 || cell_color(c) != pos.turn {
            continue;
        }
        for to in 0..81 {
            push(from, to, cell_type(c), false);
            push(from, to, cell_type(c), true);
        }
    }
    for piece_type in 0..HAND_TYPES as u8 {
        if pos.hand_count(pos.turn, piece_type) == Some(0) {
            continue;
        }
        for to in (0..81).filter(|&to| pos.cells[usize::from(to)] == 0) {
            push(NO_SQUARE, to, piece_type, false);
        }
    }
    moves
}
