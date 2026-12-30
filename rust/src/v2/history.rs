//! 1 局ぶんの履歴 (docs/dsl-v2.md §6.2)。どの項目も 1 手ごとに O(1) で進む。
//!
//! 走査は必ずこの本物の履歴で照らす。局面だけから推す近似 (v1 の `Approx`) は持たない。

use super::ir::{BishopExchangeIR, BishopInitiator};
use crate::board::{BISHOP, KING, Move, NO_PIECE, PAWN, cell, unpromoted};

/// 読む手数の上限。駒の番号 (`u16`) が、全部の手が打つ手でも溢れない所で止める
pub const MAX_PLIES: u16 = u16::MAX - 81;

const ALL_SQUARES: u128 = (1 << 81) - 1;

const fn bit(sq: u8) -> u128 {
    1 << sq
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameHistory {
    /// 移動元にも行き先にもなっていない升
    untouched: u128,
    /// 升に居る駒の番号。空の升は 0
    piece_ids: [u16; 81],
    /// 最後に配った番号
    next_piece_id: u16,
    /// `[手番]` の打った駒が、打たれたまま動かずに居る升
    dropped_squares: [u128; 2],
    /// 角か馬を取った手 `(手数, 取った側)`
    bishop_captures: Vec<(u16, u8)>,
    king_first_moved: [Option<u16>; 2],
    /// 歩と角 (馬) のほかの駒が最初に取られた手数
    outbreak_turn: Option<u16>,
}

impl GameHistory {
    /// 盤に居る駒に 1 から番号を振る
    pub fn new(cells: &[u8; 81]) -> GameHistory {
        let mut piece_ids = [0; 81];
        let mut next_piece_id = 0;
        for (id, _) in piece_ids.iter_mut().zip(cells).filter(|(_, c)| **c != 0) {
            next_piece_id += 1;
            *id = next_piece_id;
        }
        GameHistory {
            untouched: ALL_SQUARES,
            piece_ids,
            next_piece_id,
            dropped_squares: [0; 2],
            bishop_captures: Vec::new(),
            king_first_moved: [None; 2],
            outbreak_turn: None,
        }
    }

    /// 1 手を記す。返すのは、動かした (打った) 駒の番号
    pub fn record_move(&mut self, m: &Move, ply: u16) -> u16 {
        let to = usize::from(m.to);
        let side = usize::from(m.color);
        let moved = bit(m.to) | if m.is_drop() { 0 } else { bit(m.from) };
        self.untouched &= !moved;
        for dropped in &mut self.dropped_squares {
            *dropped &= !moved;
        }
        if m.is_drop() {
            self.next_piece_id += 1;
            self.piece_ids[to] = self.next_piece_id;
            self.dropped_squares[side] |= bit(m.to);
        } else {
            self.piece_ids[to] = std::mem::take(&mut self.piece_ids[usize::from(m.from)]);
            if m.piece_type == KING {
                self.king_first_moved[side].get_or_insert(ply);
            }
        }
        if m.captured != NO_PIECE {
            match unpromoted(m.captured) {
                BISHOP => self.bishop_captures.push((ply, m.color)),
                PAWN => {}
                _ => {
                    self.outbreak_turn.get_or_insert(ply);
                }
            }
        }
        self.piece_ids[to]
    }

    pub fn piece_id(&self, sq: u8) -> u16 {
        self.piece_ids[usize::from(sq)]
    }

    pub fn outbreak_turn(&self) -> Option<u16> {
        self.outbreak_turn
    }

    /// `side` の打った駒が、打たれたまま居る升
    pub fn dropped(&self, side: u8) -> u128 {
        self.dropped_squares[usize::from(side)]
    }

    /// `unmoved:`。その升が一度も触られず、今も `color` の `piece_type` が居るか。
    /// 触られていないだけでは、初めから別の駒が居た (駒落ちの) 升を通してしまう
    pub fn is_unmoved(&self, cells: &[u8; 81], sq: u8, color: u8, piece_type: u8) -> bool {
        self.untouched & bit(sq) != 0 && cells[usize::from(sq)] == cell(color, piece_type)
    }

    /// 戦端が開くまで `side` の玉が動いていないか
    pub fn igyoku(&self, side: u8) -> bool {
        match (self.king_first_moved[usize::from(side)], self.outbreak_turn) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(king), Some(outbreak)) => king >= outbreak,
        }
    }

    /// 範囲の中で最初に済んだ角交換を仕掛けた側。
    ///
    /// 取り返した手が早い組を採る。取り返しが同じなら仕掛けた側も同じで、
    /// 仕掛けが早い組を採っても答えは変わらないので、一度決まれば手が進んでも動かない
    pub fn bishop_exchange_initiator(
        &self,
        recapture_within: Option<u32>,
        max_ply: Option<u32>,
    ) -> Option<u8> {
        let captures = &self.bishop_captures;
        captures
            .iter()
            .enumerate()
            .take_while(|(_, (ply, _))| max_ply.is_none_or(|max| u32::from(*ply) <= max))
            .find_map(|(i, &(second, taker))| {
                captures[..i]
                    .iter()
                    .find(|&&(first, starter)| {
                        starter != taker
                            && recapture_within.is_none_or(|n| u32::from(second - first) <= n)
                    })
                    .map(|&(_, starter)| starter)
            })
    }

    /// `bishop_exchange:` を `side` から見る
    pub fn bishop_exchange_holds(&self, rule: &BishopExchangeIR, side: u8) -> bool {
        let starter = self.bishop_exchange_initiator(rule.recapture_within, rule.max_ply);
        match rule.initiator {
            BishopInitiator::Never => starter.is_none(),
            BishopInitiator::Any => starter.is_some(),
            BishopInitiator::Own => starter == Some(side),
            BishopInitiator::Opponent => starter == Some(side ^ 1),
        }
    }
}
