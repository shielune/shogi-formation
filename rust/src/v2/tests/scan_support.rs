//! 走査の試験の下ごしらえ。ここを通した走査は、必ず素朴な照らし方 (naive_ref.rs) とも
//! 突き合わせる。

use super::super::naive_ref::Naive;
use super::super::*;
use super::{catalog, listing};
use crate::board::{BLACK, Position, WHITE};
use crate::scan::MOVE_BYTES;

/// 棋譜の符号にする。`usis` は空白区切り
pub fn encode(usis: &str) -> Vec<u8> {
    usis.split_whitespace()
        .flat_map(|usi| {
            let mut chunk = [0u8; MOVE_BYTES];
            for (slot, byte) in chunk.iter_mut().zip(usi.bytes()) {
                *slot = byte;
            }
            chunk
        })
        .collect()
}

/// `書いた段` と持駒から局面を作る。升の綴りは DSL と同じで大文字が先手。
/// 書かない段は空。`hands` は `"B P*3 r"` の形
pub fn position(rows: &[(usize, &str)], hands: &str, turn: u8) -> Position {
    let piece = |token: &str| {
        let color = if token.contains(|c: char| c.is_ascii_lowercase()) {
            WHITE
        } else {
            BLACK
        };
        let code = PieceCode::parse(&token.to_ascii_uppercase())
            .unwrap_or_else(|| panic!("bad piece {token}"));
        (color, code as u8)
    };
    let mut cells = [0u8; 81];
    for (rank, row) in rows {
        let tokens: Vec<&str> = row.split_whitespace().collect();
        assert_eq!(tokens.len(), 9, "{row}");
        for (x, token) in tokens.into_iter().enumerate().filter(|(_, t)| *t != ".") {
            let (color, piece) = piece(token);
            cells[(rank - 1) * 9 + x] = crate::board::cell(color, piece);
        }
    }
    let mut held = [[0u8; 7]; 2];
    for item in hands.split_whitespace() {
        let (token, count) = item.split_once('*').unwrap_or((item, "1"));
        let (color, piece) = piece(token);
        held[usize::from(color)][usize::from(piece)] = count.parse().unwrap();
    }
    Position::from_parts(cells, held, turn)
}

pub struct Linked {
    pub castles: CatalogIR,
    pub strategies: CatalogIR,
    pub engine: LinkedEngine,
}

/// `(名前, 陣営, 手数)`
pub type Hit = (String, u8, u16);

pub fn hits(expected: &[(&str, u8, u16)]) -> Vec<Hit> {
    expected
        .iter()
        .map(|&(name, side, ply)| (name.to_string(), side, ply))
        .collect()
}

impl Linked {
    pub fn new(castles: CatalogIR, strategies: CatalogIR) -> Linked {
        let engine = LinkedEngine::compile(&castles, &strategies)
            .unwrap_or_else(|found| panic!("{}", listing(&found)));
        Linked {
            castles,
            strategies,
            engine,
        }
    }

    /// 定義の本文から。片方のカタログは空でもよい
    pub fn parse(castles: &str, strategies: &str) -> Linked {
        let read = |kind, body: &str| {
            if body.trim().is_empty() {
                CatalogIR {
                    kind,
                    entries: Vec::new(),
                }
            } else {
                catalog(kind, body)
            }
        };
        Linked::new(
            read(CatalogKind::Castle, castles),
            read(CatalogKind::Strategy, strategies),
        )
    }

    pub fn naive(&self) -> Naive<'_> {
        Naive::new(&self.castles, &self.strategies)
    }

    /// 走査して、素朴な照らし方と 1 つも違わないことを確かめてから返す
    pub fn scan_from(&self, initial: &Position, usis: &[u8], mover_only: bool) -> GameScan {
        let scan = self
            .engine
            .scan_game_from(initial, usis, ScanOptions { mover_only });
        let naive = self.naive();
        let expected = naive.scan(initial, usis, mover_only);
        if scan != expected {
            panic!(
                "mover_only {mover_only}\n{}\n{}",
                usis.as_chunks::<MOVE_BYTES>()
                    .0
                    .iter()
                    .map(|usi| String::from_utf8_lossy(usi).replace('\0', ""))
                    .collect::<Vec<_>>()
                    .join(" "),
                self.difference(&scan, &expected)
            );
        }
        scan
    }

    /// 食い違う検出と、その定義の本文
    fn difference(&self, scan: &GameScan, expected: &GameScan) -> String {
        let events = |scan: &GameScan| -> Vec<DetectionEvent> {
            let of = |c: &CatalogScan| c.events.clone();
            [of(&scan.castles), of(&scan.strategies)].concat()
        };
        let (got, want) = (events(scan), events(expected));
        let naive = self.naive();
        let mut out = String::new();
        for (label, only, other) in [("extra", &got, &want), ("lost", &want, &got)] {
            for event in only.iter().filter(|e| !other.contains(e)) {
                let formation = naive.formation(event.def_id as usize).unwrap().clone();
                let kind = formation.role.kind();
                let text = format_v2_entry(&EntryIR::Formation(Box::new(formation)), kind).unwrap();
                out.push_str(&format!("{label} {event:?}\n{text}\n"));
            }
        }
        if out.is_empty() {
            out = format!("order, tags or length differ\n{scan:?}\n{expected:?}");
        }
        out
    }

    pub fn hit(&self, event: &DetectionEvent) -> Hit {
        let name = &self.engine.definitions()[event.def_id as usize].name;
        (name.clone(), event.side, event.ply)
    }

    fn all(&self, scan: &GameScan) -> Vec<Hit> {
        let events = scan.castles.events.iter().chain(&scan.strategies.events);
        events.map(|event| self.hit(event)).collect()
    }

    /// 平手から指して、囲い・戦法の順に全部の検出。指した側だけを照らす
    pub fn run(&self, usis: &str) -> Vec<Hit> {
        self.run_from(&Position::hirate(), usis)
    }

    pub fn run_from(&self, initial: &Position, usis: &str) -> Vec<Hit> {
        // 両方の陣営を照らす回し方も、ついでに突き合わせる
        self.legal(initial, usis, false);
        self.all(&self.legal(initial, usis, true))
    }

    /// 手で書いた棋譜に不正な手があれば、試験の書き損じなので落とす
    fn legal(&self, initial: &Position, usis: &str, mover_only: bool) -> GameScan {
        let scan = self.scan_from(initial, &encode(usis), mover_only);
        let next = usis.split_whitespace().nth(scan.legal_plies.into());
        assert_eq!(next, None, "illegal move in \"{usis}\"");
        scan
    }

    pub fn run_both_sides(&self, usis: &str) -> Vec<Hit> {
        self.all(&self.legal(&Position::hirate(), usis, false))
    }
}

/// 戦法 1 つ (`x`) だけの走査器
pub fn one(headers: &str, grid: &str) -> Linked {
    Linked::parse("", &format!("=== name: x\n{headers}\n\n{grid}\n"))
}

/// `x` が先手に成立した手数。平手から
pub fn black_ply(headers: &str, grid: &str, usis: &str) -> Option<u16> {
    side_ply(&one(headers, grid).run(usis), BLACK)
}

pub fn side_ply(found: &[Hit], side: u8) -> Option<u16> {
    found
        .iter()
        .find(|hit| hit.0 == "x" && hit.1 == side)
        .map(|hit| hit.2)
}
