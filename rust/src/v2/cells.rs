//! 駒とセルのトークンの解析。v1 と v2 で同じ綴りの部分を持つ。

use super::diagnostic::{Code, Diagnostic};
use super::ir::{CellMatcher, PieceCode, PieceOwner, PieceSet, SquareIR};
use super::source::Text;

/// 盤面の 1 マス
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CellToken {
    /// `.`
    Free,
    Fixed(CellMatcher),
    /// `?1:G`
    Or {
        group_id: u8,
        owner: PieceOwner,
        pieces: Option<PieceSet>,
    },
}

/// `R` / `+p`。大文字が自分、小文字が相手
pub(super) fn parse_piece(token: Text<'_>) -> Result<(PieceOwner, PieceCode), Diagnostic> {
    let letter = token.text.strip_prefix('+').unwrap_or(token.text);
    let owner = if letter.starts_with(|c: char| c.is_ascii_lowercase()) {
        PieceOwner::Opponent
    } else {
        PieceOwner::Own
    };
    PieceCode::parse(&token.text.to_ascii_uppercase())
        .map(|piece| (owner, piece))
        .ok_or_else(|| token.syntax(format!("unknown piece token \"{}\"", token.text)))
}

/// `[GS]` / `[!g+p]`。駒の間に空白とコンマを挟んでもよい
pub(super) fn parse_brackets(token: Text<'_>) -> Result<(bool, PieceOwner, PieceSet), Diagnostic> {
    let Some(inner) = token
        .strip_prefix("[")
        .and_then(|rest| rest.strip_suffix("]"))
    else {
        return Err(token.syntax(format!("unterminated alternation \"{}\"", token.text)));
    };
    let (negated, body) = match inner.strip_prefix("!") {
        Some(body) => (true, body),
        None => (false, inner),
    };
    let mut set = PieceSet::default();
    let mut side = None;
    let mut start = None;
    for (at, c) in body.text.char_indices() {
        if c == '+' && start.is_none() {
            start = Some(at);
            continue;
        }
        if start.is_none() && (c.is_whitespace() || c == ',') {
            continue;
        }
        let piece = body.slice(start.take().unwrap_or(at)..at + c.len_utf8());
        let (owner, code) = parse_piece(piece)?;
        if side.is_some_and(|side| side != owner) {
            return Err(token.error(
                Code::E015,
                format!(
                    "\"{}\" mixes own (uppercase) and opponent (lowercase) pieces",
                    token.text
                ),
            ));
        }
        side = Some(owner);
        set.insert(code);
    }
    if start.is_some() {
        return Err(token.syntax(format!("dangling \"+\" in \"{}\"", token.text)));
    }
    match side {
        Some(owner) => Ok((negated, owner, set)),
        None => Err(token.syntax(format!("empty alternation \"{}\"", token.text))),
    }
}

/// `R` か `[R +R]`。打ち消しは通さない
pub(super) fn parse_piece_spec(token: Text<'_>) -> Result<(PieceOwner, PieceSet), Diagnostic> {
    if !token.text.starts_with('[') {
        return parse_piece(token).map(|(owner, piece)| (owner, PieceSet::only(piece)));
    }
    match parse_brackets(token)? {
        (true, ..) => Err(token.syntax(format!("\"{}\" cannot be negated here", token.text))),
        (false, owner, set) => Ok((owner, set)),
    }
}

/// `?` の付かないマス。`.` はここでは読まない
pub(super) fn parse_matcher(token: Text<'_>) -> Result<CellMatcher, Diagnostic> {
    Ok(match token.text {
        "_" => CellMatcher::Empty,
        "*" => CellMatcher::AnyPiece {
            owner: PieceOwner::Own,
        },
        "~" => CellMatcher::AnyPiece {
            owner: PieceOwner::Opponent,
        },
        text if text.starts_with('[') => {
            let (negated, owner, pieces) = parse_brackets(token)?;
            CellMatcher::Pieces {
                owner,
                pieces,
                negated,
            }
        }
        _ => {
            let (owner, piece) = parse_piece(token)?;
            CellMatcher::Pieces {
                owner,
                pieces: PieceSet::only(piece),
                negated: false,
            }
        }
    })
}

/// v2 の盤面の 1 マス
pub(super) fn parse_cell(token: Text<'_>) -> Result<CellToken, Diagnostic> {
    if token.text == "." {
        return Ok(CellToken::Free);
    }
    let Some(rest) = token.strip_prefix("?") else {
        return parse_matcher(token).map(CellToken::Fixed);
    };
    let group = rest
        .split_once(":")
        .and_then(|(id, inner)| match id.text.as_bytes() {
            [digit @ b'1'..=b'9'] => Some((digit - b'0', inner)),
            _ => None,
        });
    let Some((group_id, inner)) = group else {
        return Err(token.syntax(format!(
            "expected a named OR group \"?1:G\" .. \"?9:[gs]\", got \"{}\"",
            token.text
        )));
    };
    match parse_matcher(inner)? {
        CellMatcher::AnyPiece { owner } => Ok(CellToken::Or {
            group_id,
            owner,
            pieces: None,
        }),
        CellMatcher::Pieces {
            owner,
            pieces,
            negated: false,
        } => Ok(CellToken::Or {
            group_id,
            owner,
            pieces: Some(pieces),
        }),
        _ => Err(token.syntax(format!(
            "\"{}\": an OR group takes a positive piece matcher",
            token.text
        ))),
    }
}

/// 平手の初期配置でその升に居る駒 (定義視点)
pub(super) fn hirate(square: SquareIR) -> Option<(PieceOwner, PieceCode)> {
    use PieceCode::{Bishop, Gold, King, Knight, Lance, Pawn, Rook, Silver};
    const BACK: [PieceCode; 9] = [
        Lance, Knight, Silver, Gold, King, Gold, Silver, Knight, Lance,
    ];
    let own = |file: u8, rank: u8| match rank {
        9 => Some(BACK[usize::from(file) - 1]),
        8 if file == 8 => Some(Bishop),
        8 if file == 2 => Some(Rook),
        7 => Some(Pawn),
        _ => None,
    };
    let (file, rank) = (square.file(), square.rank());
    own(file, rank)
        .map(|piece| (PieceOwner::Own, piece))
        .or_else(|| own(10 - file, 10 - rank).map(|piece| (PieceOwner::Opponent, piece)))
}

/// 同じ升に掛けた 2 つの条件を、どちらも満たす局面があるか。
/// 打ち消しどうしは、残る駒を数えるまでもなく空升が満たす
pub(super) fn compatible(a: CellMatcher, b: CellMatcher) -> bool {
    use CellMatcher::{AnyPiece, Empty, Pieces};
    match (a, b) {
        (Pieces { negated: true, .. }, Pieces { negated: true, .. } | Empty)
        | (Empty, Pieces { negated: true, .. } | Empty) => true,
        (Empty, _) | (_, Empty) => false,
        (AnyPiece { owner: x }, AnyPiece { owner: y }) => x == y,
        (
            AnyPiece { owner: x },
            Pieces {
                owner: y, negated, ..
            },
        )
        | (
            Pieces {
                owner: y, negated, ..
            },
            AnyPiece { owner: x },
        ) => x == y || negated,
        (
            Pieces {
                owner: x,
                pieces: p,
                negated: m,
            },
            Pieces {
                owner: y,
                pieces: q,
                negated: n,
            },
        ) => match (m, n) {
            (false, false) => x == y && !p.intersect(q).is_empty(),
            (false, true) => x != y || !p.is_subset(q),
            _ => x != y || !q.is_subset(p),
        },
    }
}
