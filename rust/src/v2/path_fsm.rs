//! `path:` の順序付きの追跡 (docs/dsl-v2.md §6.2)。
//!
//! 同じ 1 枚の駒 (`GameHistory` の駒の番号) が、書かれた升を順に踏んだかを見る。間に
//! 他の升を挟んでもよい。踏むのは、初期配置で居るか、動くか打つかして着いたとき。
//!
//! 升に着いた駒の種類は次のように照らす。
//!
//! - `+` の無い升: 着く前か着いた後の姿が駒指定に入る。成りながら着いた手は、成る前の駒が
//!   その升に着いたとも数える (v1 の `visited:` と同じ)。成ったあとの駒が動いて着いただけ
//!   では、駒指定に成駒を書かない限り数えない
//! - `+` の付いた升: 着いた後の姿が、駒指定の駒を成らせたもの
//!
//! 1 度着くごとに進むのは 1 段だけ。段の条件は互いに独立なので、早く踏めた段から進めて
//! よく、駒ごとに段の番号 1 つを持てば足りる。

use std::collections::HashMap;

use super::ir::{PathIR, PieceOwner};
use crate::board::{Move, cell_color, cell_type, promoted};
use crate::defs::rotate;

#[derive(Clone, Copy, Debug)]
struct Step {
    /// 盤の上の升 (回したあと)
    sq: u8,
    /// 駒種 t を bit t に立てたもの。`+` の升では成った姿
    types: u16,
    /// 着いた後の姿だけを見る
    promoted: bool,
}

/// 1 つの `path:` を片方の陣営から見たもの
#[derive(Clone, Debug)]
struct Track {
    color: u8,
    steps: Box<[Step]>,
}

/// 駒が升に着いたこと。初期配置では `before` と `after` が同じ
#[derive(Clone, Copy, Debug)]
struct Arrival {
    sq: u8,
    color: u8,
    before: u8,
    after: u8,
    piece_id: u16,
}

/// 両方のカタログの `path:` を、同じものは 1 つにして持つ表。
/// 番号は `path:` の番号 * 2 + 見る側 ([`PathTable::track`])
#[derive(Clone, Debug)]
pub struct PathTable {
    ids: HashMap<PathIR, u16>,
    tracks: Vec<Track>,
    /// 升 → その升を段に持つ番号
    at: Vec<Vec<u16>>,
}

impl Default for PathTable {
    fn default() -> Self {
        PathTable {
            ids: HashMap::new(),
            tracks: Vec::new(),
            at: vec![Vec::new(); 81],
        }
    }
}

impl PathTable {
    /// 表に足して `path:` の番号を返す。番号が尽きれば None
    pub fn intern(&mut self, path: &PathIR) -> Option<u16> {
        if let Some(&id) = self.ids.get(path) {
            return Some(id);
        }
        let id = u16::try_from(self.ids.len())
            .ok()
            .filter(|id| *id < u16::MAX / 2)?;
        for side in [0, 1] {
            let track = u16::try_from(self.tracks.len()).ok()?;
            let steps: Box<[Step]> = path
                .steps
                .iter()
                .map(|step| Step {
                    sq: rotate(step.square.index() as u8, side),
                    types: path.pieces.iter().fold(0, |types, piece| {
                        let piece = piece as u8;
                        types
                            | 1 << if step.promoted {
                                promoted(piece)
                            } else {
                                piece
                            }
                    }),
                    promoted: step.promoted,
                })
                .collect();
            for step in &steps {
                let list = &mut self.at[usize::from(step.sq)];
                if list.last() != Some(&track) {
                    list.push(track);
                }
            }
            self.tracks.push(Track {
                color: side ^ u8::from(path.owner == PieceOwner::Opponent),
                steps,
            });
        }
        self.ids.insert(path.clone(), id);
        Some(id)
    }

    /// 重なりを除いた `path:` の数
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub const fn track(path: u16, side: u8) -> u16 {
        path * 2 + side as u16
    }
}

/// 1 局ぶんの進み具合
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathProgress {
    /// 番号ごとの、踏み終えた駒が居たか。一度立てば下りない
    completed: Vec<bool>,
    /// 途中まで踏んだ駒 `(番号, 駒の番号, 踏んだ段の数)`
    active: Vec<(u16, u16, u16)>,
}

impl PathProgress {
    /// 初期配置で立っている升を踏んだことにして始める
    pub fn new(table: &PathTable, cells: &[u8; 81], piece_id: impl Fn(u8) -> u16) -> Self {
        let mut progress = PathProgress {
            completed: vec![false; table.tracks.len()],
            active: Vec::new(),
        };
        for (sq, &c) in (0u8..).zip(cells).filter(|(_, c)| **c != 0) {
            let arrival = Arrival {
                sq,
                color: cell_color(c),
                before: cell_type(c),
                after: cell_type(c),
                piece_id: piece_id(sq),
            };
            progress.arrive(table, arrival, &mut |_| {});
        }
        progress
    }

    /// 1 手ぶん進める。`piece_id` は動かした駒の番号。踏み終えた番号を `done` に渡す
    pub fn advance(
        &mut self,
        table: &PathTable,
        m: &Move,
        piece_id: u16,
        mut done: impl FnMut(u16),
    ) {
        let arrival = Arrival {
            sq: m.to,
            color: m.color,
            before: m.piece_type,
            after: if m.promote {
                promoted(m.piece_type)
            } else {
                m.piece_type
            },
            piece_id,
        };
        self.arrive(table, arrival, &mut done);
    }

    fn arrive(&mut self, table: &PathTable, arrival: Arrival, done: &mut dyn FnMut(u16)) {
        for &id in &table.at[usize::from(arrival.sq)] {
            let track = &table.tracks[usize::from(id)];
            if self.completed[usize::from(id)] || track.color != arrival.color {
                continue;
            }
            let slot = self
                .active
                .iter()
                .position(|&(track, piece, _)| (track, piece) == (id, arrival.piece_id));
            let stage = slot.map_or(0, |slot| self.active[slot].2);
            let step = track.steps[usize::from(stage)];
            let seen = 1u16 << arrival.after
                | if step.promoted {
                    0
                } else {
                    1 << arrival.before
                };
            if step.sq != arrival.sq || step.types & seen == 0 {
                continue;
            }
            if usize::from(stage) + 1 == track.steps.len() {
                self.completed[usize::from(id)] = true;
                self.active.retain(|&(track, ..)| track != id);
                done(id);
            } else if let Some(slot) = slot {
                self.active[slot].2 += 1;
            } else {
                self.active.push((id, arrival.piece_id, 1));
            }
        }
    }

    pub fn is_completed(&self, track: u16) -> bool {
        self.completed[usize::from(track)]
    }
}
