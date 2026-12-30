//! v1 のヘッダの値の解析 (src/parser-header.ts と src/parser-finish.ts の書き写し)。
//!
//! 受理と拒否を TS 版に揃える。v2 と違い、座標は `7 6` と空白で区切る。

use super::cells::{parse_matcher, parse_piece};
use super::diagnostic::{Code, Diagnostic};
use super::ir::{
    BishopInitiator, CellMatcher, FinishMoveIR, HandIR, PieceCode, PieceOwner, PieceSet, SquareIR,
};
use super::parser_values::parse_capture;
use super::source::Text;

type Parsed<T> = Result<T, Diagnostic>;

/// `P` でも `p` でも同じ駒種
pub(super) fn parse_type(token: Text<'_>) -> Parsed<PieceCode> {
    parse_piece(token).map(|(_, piece)| piece)
}

#[derive(Clone, Copy, Default)]
pub(super) struct V1Ply {
    pub eq: Option<u32>,
    pub min: Option<u32>,
    pub max: Option<u32>,
}

/// `3` / `max 10` / `min 5, max 10`。書かれた分だけ上書きする
pub(super) fn parse_ply(value: Text<'_>, ply: &mut V1Ply) -> Parsed<()> {
    for part in value.split(",") {
        if part.is_empty() {
            continue;
        }
        let (slot, number) = if let Some(number) = part.strip_prefix("max") {
            (&mut ply.max, number.trim())
        } else if let Some(number) = part.strip_prefix("min") {
            (&mut ply.min, number.trim())
        } else {
            (&mut ply.eq, part)
        };
        let number = number
            .number()
            .ok_or_else(|| part.syntax(format!("invalid ply value \"{}\"", part.text)))?;
        *slot = Some(number);
    }
    Ok(())
}

pub(super) fn parse_priority(value: Text<'_>) -> Parsed<i64> {
    let digits = value.strip_prefix("-").unwrap_or(value);
    digits
        .number()
        .map(|number| {
            if digits.text.len() < value.text.len() {
                -i64::from(number)
            } else {
                i64::from(number)
            }
        })
        .ok_or_else(|| {
            value.syntax(format!(
                "priority must be an integer, got \"{}\"",
                value.text
            ))
        })
}

pub(super) fn parse_bishop(value: Text<'_>) -> Parsed<BishopInitiator> {
    if value.text == "true" {
        return Ok(BishopInitiator::Any);
    }
    BishopInitiator::parse(value.text).ok_or_else(|| {
        value.syntax(format!(
            "bishop_exchange must be self|opponent|any|never, got \"{}\"",
            value.text
        ))
    })
}

/// `7 6`
fn parse_square(value: Text<'_>) -> Parsed<SquareIR> {
    let square = match value.words().as_slice() {
        [file, rank] => match (file.number(), rank.number()) {
            (Some(file @ 1..=9), Some(rank @ 1..=9)) => SquareIR::new(file as u8, rank as u8),
            _ => None,
        },
        _ => None,
    };
    square.ok_or_else(|| {
        value.syntax(format!(
            "expected \"<file> <rank>\" within 1..9, got \"{}\"",
            value.text
        ))
    })
}

/// `R 2 8`
pub(super) fn parse_placed(value: Text<'_>) -> Parsed<(PieceCode, SquareIR)> {
    let Some(piece) = value.words().first().copied() else {
        return Err(value.syntax("expected \"<piece> <file> <rank>\""));
    };
    let square = parse_square(value.from(piece.text.len()).trim())?;
    Ok((parse_type(piece)?, square))
}

/// `B*2 R`
pub(super) fn parse_hand(value: Text<'_>, owner: PieceOwner) -> Parsed<Vec<HandIR>> {
    value
        .words()
        .into_iter()
        .map(|item| {
            let (piece, min_count) = match item.split_once("*") {
                None => (item, Some(1)),
                Some((piece, count)) => (piece, count.number().filter(|&count| count >= 1)),
            };
            Ok(HandIR {
                owner,
                piece: parse_type(piece)?,
                min_count: min_count.ok_or_else(|| {
                    item.syntax(format!("invalid hand count in \"{}\"", item.text))
                })?,
            })
        })
        .collect()
}

/// `8 8 > 3 3 + x B` / `3 3 打` をコンマで並べたもの
pub(super) fn parse_finish(value: Text<'_>) -> Parsed<Vec<(FinishMoveIR, Text<'_>)>> {
    // TS 版は括弧の中のコンマでも切るので、`x [B,R]` は v1 では読めない
    let mut parts = Vec::new();
    let mut rest = value;
    while let Some((part, after)) = rest.split_once(",") {
        parts.push(part.trim());
        rest = after;
    }
    parts.push(rest.trim());
    parts.retain(|part| !part.is_empty());
    if parts.is_empty() {
        return Err(value.syntax("finish needs at least one move"));
    }
    parts
        .into_iter()
        .map(|part| Ok((parse_finish_move(part)?, part)))
        .collect()
}

fn parse_finish_move(value: Text<'_>) -> Parsed<FinishMoveIR> {
    let (squares, capture) = match value.split_once("x") {
        Some((squares, capture)) => (squares.trim(), Some(parse_capture(capture.trim())?)),
        None => (value, None),
    };
    let (squares, drop) = match squares.strip_suffix("打") {
        Some(squares) => (squares.trim(), true),
        None => (squares, false),
    };
    let (squares, promote) = match squares.strip_suffix("+") {
        Some(squares) => (squares.trim(), true),
        None => (squares, false),
    };
    let (from, to) = match squares.split_once(">") {
        Some((from, to)) => (Some(parse_square(from.trim())?), to.trim()),
        None => (None, squares),
    };
    if drop && (from.is_some() || promote || capture.is_some()) {
        return Err(value.error(Code::E009, "\"打\" takes no from square, \"+\" or \"x\""));
    }
    Ok(FinishMoveIR {
        from,
        to: parse_square(to)?,
        drop,
        promote,
        capture,
    })
}

pub(super) enum V1Cell {
    Fixed(CellMatcher),
    /// `?X`
    Or(PieceOwner, PieceSet),
}

/// 盤面の 1 マス。`.` はここでは読まない
pub(super) fn parse_cell(token: Text<'_>) -> Parsed<V1Cell> {
    let or = token.strip_prefix("?");
    let inner = or.unwrap_or(token);
    let matcher = parse_matcher(inner)?;
    let is_v2_only = match matcher {
        CellMatcher::AnyPiece { owner } => owner == PieceOwner::Opponent,
        CellMatcher::Pieces { owner, negated, .. } => {
            owner == PieceOwner::Opponent && !negated && inner.text.starts_with('[')
        }
        CellMatcher::Empty => false,
    };
    if is_v2_only {
        return Err(token.syntax(format!("\"{}\" is not a v1 cell token", token.text)));
    }
    match (or, matcher) {
        (None, matcher) => Ok(V1Cell::Fixed(matcher)),
        (
            Some(_),
            CellMatcher::Pieces {
                owner,
                pieces,
                negated: false,
            },
        ) => Ok(V1Cell::Or(owner, pieces)),
        _ => Err(token.syntax(format!("\"?\" takes a piece, not \"{}\"", inner.text))),
    }
}
