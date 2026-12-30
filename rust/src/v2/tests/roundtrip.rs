//! 乱数で作った IR と、壊した本文での性質の確認。

use super::super::*;

/// xorshift64*。種を決めて回すので、失敗はいつでも再現する
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as usize) % n
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    fn some<T>(&mut self, percent: usize, make: impl FnOnce(&mut Self) -> T) -> Option<T> {
        self.chance(percent).then(|| make(self))
    }

    fn list<T>(&mut self, max: usize, mut make: impl FnMut(&mut Self) -> T) -> Vec<T> {
        (0..self.below(max + 1)).map(|_| make(self)).collect()
    }

    fn name(&mut self) -> String {
        const NAMES: [&str; 12] = [
            "矢倉",
            "3→4→3戦法",
            "▲4六銀 右急戦",
            "UFO銀",
            "any.X",
            "castle:Y",
            "self.strategy:Z",
            "a",
            "=== name: x",
            "--- variant: y",
            "[GS]",
            "🀄",
        ];
        self.pick(&NAMES).to_string()
    }

    fn owner(&mut self) -> PieceOwner {
        self.pick(&[PieceOwner::Own, PieceOwner::Opponent])
    }

    fn piece(&mut self) -> PieceCode {
        self.pick(&PieceCode::ALL)
    }

    fn pieces(&mut self) -> PieceSet {
        (0..1 + self.below(3)).map(|_| self.piece()).collect()
    }

    fn square(&mut self) -> SquareIR {
        let index = self.below(81);
        SquareIR::from_index(index).unwrap_or_else(|| panic!("{index} is on the board"))
    }

    fn range(&mut self) -> (u8, u8) {
        if self.chance(30) {
            return (1, 9);
        }
        let (a, b) = (self.below(9) as u8 + 1, self.below(9) as u8 + 1);
        (a.min(b), a.max(b))
    }

    fn number(&mut self) -> u32 {
        self.below(60) as u32 + 1
    }

    fn constraints(&mut self) -> ConstraintSetIR {
        ConstraintSetIR {
            ply: self.some(40, |rng| match rng.below(4) {
                0 => PlyWindowIR {
                    min: Some(7),
                    max: Some(7),
                },
                1 => PlyWindowIR {
                    min: Some(rng.number()),
                    max: None,
                },
                2 => PlyWindowIR {
                    min: None,
                    max: Some(rng.number()),
                },
                _ => PlyWindowIR {
                    min: Some(rng.number()),
                    max: Some(rng.number()),
                },
            }),
            no_drop: self.chance(20),
            bishop_exchange: self.some(30, |rng| BishopExchangeIR {
                initiator: rng.pick(&BishopInitiator::ALL),
                recapture_within: rng.some(60, |rng| rng.below(4) as u32 + 1),
                max_ply: rng.some(40, Rng::number),
            }),
            igyoku: self.some(20, |rng| rng.chance(50)),
            regions: self.list(2, |rng| RegionIR {
                owner: rng.owner(),
                pieces: rng.pieces(),
                files: rng.range(),
                ranks: rng.range(),
            }),
            hands: self.list(3, |rng| HandIR {
                owner: rng.owner(),
                piece: rng.piece(),
                min_count: rng.below(4) as u32,
            }),
            unmoved: self.list(2, |rng| UnmovedIR {
                owner: rng.owner(),
                piece: rng.piece(),
                square: rng.square(),
            }),
            paths: self.list(2, |rng| PathIR {
                owner: rng.owner(),
                pieces: rng.pieces(),
                steps: (0..1 + rng.below(3))
                    .map(|_| PathStepIR {
                        square: rng.square(),
                        promoted: rng.chance(30),
                    })
                    .collect(),
            }),
            finish_moves: self.list(3, Rng::finish),
        }
    }

    fn finish(&mut self) -> FinishMoveIR {
        let to = self.square();
        let drop = self.chance(20);
        FinishMoveIR {
            from: self.some(60, Rng::square).filter(|_| !drop),
            to,
            drop,
            promote: self.chance(30) && !drop,
            capture: self
                .some(50, |rng| match rng.below(3) {
                    0 => CaptureIR::Any,
                    1 => CaptureIR::None,
                    _ => CaptureIR::Pieces {
                        pieces: rng.pieces(),
                        negated: rng.chance(40),
                    },
                })
                .filter(|_| !drop),
        }
    }

    fn variant(&mut self, label: Option<String>) -> VariantIR {
        let mut variant = VariantIR {
            label,
            constraints: self.constraints(),
            ..VariantIR::default()
        };
        if self.chance(25) {
            return variant;
        }
        for index in 0..81 {
            let Some(square) = SquareIR::from_index(index) else {
                continue;
            };
            match self.below(12) {
                0 => {
                    let matcher = match self.below(3) {
                        0 => CellMatcher::Empty,
                        1 => CellMatcher::AnyPiece {
                            owner: self.owner(),
                        },
                        _ => CellMatcher::Pieces {
                            owner: self.owner(),
                            pieces: self.pieces(),
                            negated: self.chance(30),
                        },
                    };
                    variant.cells.push(BoardCellIR { square, matcher });
                }
                1 => {
                    let group_id = self.below(9) as u8 + 1;
                    let groups = &mut variant.grid_or_groups;
                    if let Some(group) = groups.iter_mut().find(|g| g.group_id == group_id) {
                        group.squares.push(square);
                    } else {
                        let group = GridOrGroupIR {
                            group_id,
                            owner: self.owner(),
                            pieces: self.some(80, Rng::pieces),
                            squares: vec![square],
                        };
                        variant.grid_or_groups.push(group);
                    }
                }
                _ => {}
            }
        }
        variant
    }

    fn entry(&mut self, kind: CatalogKind) -> EntryIR {
        let name = self.name();
        let id = if self.chance(50) {
            format!("id-{}", self.below(1000))
        } else {
            name.clone()
        };
        let aliases = self.list(2, Rng::name);
        let belongs_to = self.list(2, Rng::name);
        let note = self.some(40, |rng| {
            rng.pick(&["覚え書き", "https://example.com/#a", "a: b, c # d"])
                .to_string()
        });
        if self.chance(10) {
            return EntryIR::Group(GroupIR {
                id,
                name,
                aliases,
                belongs_to,
                note,
            });
        }
        let refs = |rng: &mut Rng| {
            rng.list(2, |rng| RefPredicateIR {
                side: rng.pick(&SideScope::ALL),
                kind: rng.pick(&[CatalogKind::Castle, CatalogKind::Strategy]),
                target: rng.name(),
            })
        };
        let roles: Vec<FormationRole> = FormationRole::ALL
            .into_iter()
            .filter(|role| role.kind() == kind)
            .collect();
        let variants = match self.below(3) {
            0 => (0..2 + self.below(2))
                .map(|i| self.variant(Some(format!("案{i}"))))
                .collect(),
            // 変化が 1 つだけの IR は、条件を共通の側に持つのが正規形
            _ => vec![VariantIR {
                constraints: ConstraintSetIR::default(),
                ..self.variant(None)
            }],
        };
        let mut entry = EntryIR::Formation(Box::new(FormationIR {
            id,
            name,
            aliases,
            note,
            belongs_to,
            role: self.pick(&roles),
            refines: self.list(2, Rng::name),
            requires: refs(self),
            excludes: refs(self),
            evaluate: self.pick(&[Evaluate::OnMove, Evaluate::GameEnd]),
            shared: self.constraints(),
            variants,
        }));
        entry.normalize();
        entry
    }
}

#[test]
fn random_ir_round_trips_through_text_and_json() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for case in 0..3000 {
        let kind = rng.pick(&[CatalogKind::Castle, CatalogKind::Strategy]);
        let entry = rng.entry(kind);
        let text = match format_v2_single(&entry, kind) {
            Ok(text) => text,
            Err(error) => panic!("case {case}: {error}\n{entry:?}"),
        };
        let parsed = match parse_v2_single(&text, kind) {
            Ok(parsed) => parsed.entry,
            Err(found) => panic!("case {case}:\n{text}\n{}", super::listing(&found)),
        };
        assert_eq!(parsed, entry, "case {case}:\n{text}");
        assert_eq!(
            format_v2_single(&parsed, kind).as_deref(),
            Ok(text.as_str())
        );

        let json = entry.to_canonical_json();
        assert_eq!(
            EntryIR::from_json(&json).as_ref(),
            Ok(&entry),
            "case {case}"
        );
        // 検証はどんな IR でも止まらず、本文の位置を必ず指す
        let spans = parse_v2_single(&text, kind).map(|parsed| parsed.spans);
        for d in validate_entry(&entry, kind, spans.as_ref().ok()) {
            assert!(d.span.is_some(), "case {case}: {d}");
        }
    }
}

#[test]
fn random_catalogs_round_trip() {
    let mut rng = Rng(42);
    for _ in 0..200 {
        let kind = rng.pick(&[CatalogKind::Castle, CatalogKind::Strategy]);
        let catalog = CatalogIR {
            kind,
            entries: (0..1 + rng.below(6)).map(|_| rng.entry(kind)).collect(),
        };
        let text = format_v2_catalog(&catalog).unwrap_or_else(|error| panic!("{error}"));
        let parsed = parse_v2_catalog(&text).map(|parsed| parsed.catalog);
        assert_eq!(parsed.as_ref(), Ok(&catalog), "{text}");
        let json = catalog.to_canonical_json();
        assert_eq!(CatalogIR::from_json(&json).as_ref(), Ok(&catalog));
        // 名前が重なる壊れたカタログでも、検証は止まらない
        validate_catalog(&catalog, None);
    }
}

/// 壊れた入力でも落ちず、読めたものは書いて読み直しても同じになる
#[test]
fn mutated_text_never_panics() {
    let mut rng = Rng(7);
    let junk: Vec<char> = "?1:[]!+ \t\n#/=-._*~xRrpK打、9,>:\u{3000}é"
        .chars()
        .collect();
    let mut accepted = 0;
    for _ in 0..3000 {
        let kind = CatalogKind::Strategy;
        let entry = rng.entry(kind);
        let Ok(text) = format_v2_single(&entry, kind) else {
            panic!("a generated entry must be writable");
        };
        let mut chars: Vec<char> = text.chars().collect();
        for _ in 0..1 + rng.below(3) {
            let at = rng.below(chars.len());
            match rng.below(3) {
                0 => chars[at] = rng.pick(&junk),
                1 => chars.insert(at, rng.pick(&junk)),
                _ => _ = chars.remove(at),
            }
        }
        let mutated: String = chars.into_iter().collect();
        let _ = parse_v1_to_ir(&mutated, kind, V1Options::default());
        let Ok(parsed) = parse_v2_single(&mutated, kind) else {
            continue;
        };
        let clean = !validate_entry(&parsed.entry, kind, Some(&parsed.spans))
            .iter()
            .any(Diagnostic::is_error);
        match format_v2_single(&parsed.entry, kind) {
            Ok(text) => {
                accepted += 1;
                let again = parse_v2_single(&text, kind).map(|again| again.entry);
                assert_eq!(again, Ok(parsed.entry), "{mutated}\n---\n{text}");
            }
            Err(error) => assert!(!clean, "{error}\n{mutated}"),
        }
    }
    assert!(
        accepted > 300,
        "only {accepted} mutated texts were accepted"
    );
}
