//! data/*.v2.txt の回帰試験 (docs/dsl-v2.md §8 の Phase 3)。
//!
//! - `catalog` — 検証・正規形・v1 との対応・役割と参照の決まり
//! - `strategies` と `castles` — 棋譜 1 つにつき代表の札 1 つ。手数まで確かめる
//! - `repaired` — v1 で壊れていた定義。成立する棋譜と、しない棋譜の両方
//! - `ordering` — 代表の札の選び方と、陣営・手順の絡む決まり
//!
//! `strategies` と `castles` の棋譜は、公開の対局から該当の手までを切り出したもの。
//! ほかは手で作った。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use tsshogi_detect_scan::board::{BLACK, WHITE};
use tsshogi_detect_scan::scan::MOVE_BYTES;
use tsshogi_detect_scan::v2::*;

const CASTLES: &str = include_str!("../../data/castles.v2.txt");
const STRATEGIES: &str = include_str!("../../data/strategies.v2.txt");
const V1_CASTLES: &str = include_str!("../../data/castles.txt");
const V1_STRATEGIES: &str = include_str!("../../data/strategies.txt");

struct Catalogs {
    castles: ParsedCatalog,
    strategies: ParsedCatalog,
    engine: LinkedEngine,
}

fn compile(text: &str) -> ParsedCatalog {
    compile_v2_catalog(text).unwrap_or_else(|found| panic!("{}", listing(&found)))
}

fn listing(found: &[Diagnostic]) -> String {
    let lines: Vec<String> = found.iter().map(Diagnostic::to_string).collect();
    lines.join("\n")
}

fn catalogs() -> &'static Catalogs {
    static CATALOGS: OnceLock<Catalogs> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        let (castles, strategies) = (compile(CASTLES), compile(STRATEGIES));
        let engine = LinkedEngine::compile(&castles.catalog, &strategies.catalog)
            .unwrap_or_else(|found| panic!("{}", listing(&found)));
        Catalogs {
            castles,
            strategies,
            engine,
        }
    })
}

fn formation(kind: CatalogKind, name: &str) -> &'static FormationIR {
    let catalog = match kind {
        CatalogKind::Castle => &catalogs().castles.catalog,
        CatalogKind::Strategy => &catalogs().strategies.catalog,
    };
    let entry = catalog.entries.iter().find(|entry| entry.name() == name);
    entry
        .and_then(EntryIR::formation)
        .unwrap_or_else(|| panic!("no formation {name}"))
}

/// 1 局の結果。名前で引けるようにしたもの
struct Played(GameScan);

/// 手で書いた棋譜に不正な手があれば、試験の書き損じなので落とす
fn play(usis: &str) -> Played {
    let moves: Vec<&str> = usis.split_whitespace().collect();
    let encoded: Vec<u8> = moves
        .iter()
        .flat_map(|usi| {
            let mut chunk = [0u8; MOVE_BYTES];
            chunk[..usi.len()].copy_from_slice(usi.as_bytes());
            chunk
        })
        .collect();
    let scan = catalogs()
        .engine
        .scan_game(&encoded, ScanOptions::default());
    let legal = usize::from(scan.legal_plies);
    assert_eq!(moves.get(legal), None, "illegal move at ply {}", legal + 1);
    Played(scan)
}

/// 後手は飛車を往復させるだけにして、先手の手順を並べる
fn play_black(usis: &str) -> Played {
    let idle = ["8b7b", "7b8b"].into_iter().cycle();
    let moves: Vec<&str> = usis
        .split_whitespace()
        .zip(idle)
        .flat_map(|(own, reply)| [own, reply])
        .collect();
    play(&moves[..moves.len() - 1].join(" "))
}

impl Played {
    fn catalog(&self, kind: CatalogKind) -> &CatalogScan {
        match kind {
            CatalogKind::Castle => &self.0.castles,
            CatalogKind::Strategy => &self.0.strategies,
        }
    }

    fn name(event: &DetectionEvent) -> &'static str {
        &catalogs().engine.definitions()[event.def_id as usize].name
    }

    fn main(&self, kind: CatalogKind, side: u8) -> Option<(&'static str, u16)> {
        let tag = self.catalog(kind).main_tags[usize::from(side)];
        tag.map(|event| (Played::name(&event), event.ply))
    }

    fn strategy(&self, side: u8) -> Option<&'static str> {
        self.main(CatalogKind::Strategy, side).map(|tag| tag.0)
    }

    fn castle(&self, side: u8) -> Option<&'static str> {
        self.main(CatalogKind::Castle, side).map(|tag| tag.0)
    }

    /// `name` が `side` に成立した手数
    fn ply(&self, name: &str, side: u8) -> Option<u16> {
        // 書き損じた名前で「成立しない」を通さない
        let engine = &catalogs().engine;
        assert!(
            engine.definitions().iter().any(|d| d.name == name),
            "no definition {name}"
        );
        let events = self.0.castles.events.iter();
        events
            .chain(&self.0.strategies.events)
            .find(|event| event.side == side && Played::name(event) == name)
            .map(|event| event.ply)
    }
}

/// `試験の名前: 陣営 "定義" @ 手数, "棋譜";`。棋譜の最後の手で成立し、代表の札になる
macro_rules! main_tags {
    ($kind:ident; $($test:ident: $side:ident $name:literal @ $ply:literal, $usis:literal;)+) => {
        $(
            #[test]
            fn $test() {
                let played = play($usis);
                let kind = CatalogKind::$kind;
                assert_eq!(played.main(kind, $side), Some(($name, $ply)));
            }
        )+
    };
}

mod catalog {
    use super::*;

    fn formations(parsed: &ParsedCatalog) -> impl Iterator<Item = &FormationIR> {
        parsed.catalog.entries.iter().filter_map(EntryIR::formation)
    }

    fn both() -> [&'static ParsedCatalog; 2] {
        [&catalogs().castles, &catalogs().strategies]
    }

    fn role(formation: &FormationIR) -> &'static str {
        formation.role.as_str()
    }

    #[test]
    fn castles_compile_without_diagnostics() {
        let warnings = &catalogs().castles.warnings;
        assert!(warnings.is_empty(), "{}", listing(warnings));
    }

    #[test]
    fn strategies_compile_without_diagnostics() {
        let warnings = &catalogs().strategies.warnings;
        assert!(warnings.is_empty(), "{}", listing(warnings));
    }

    #[test]
    fn linked_catalogs_have_no_diagnostics() {
        let [castles, strategies] = both();
        let spans = Some((&castles.spans, &strategies.spans));
        let found = validate_linked(&castles.catalog, &strategies.catalog, spans);
        assert!(found.is_empty(), "{}", listing(&found));
        assert!(catalogs().engine.warnings().is_empty());
    }

    #[test]
    fn castles_text_is_canonical() {
        let parsed = &catalogs().castles;
        let text = format_v2_catalog_with_comments(&parsed.catalog, &parsed.header_comments);
        assert_eq!(text.as_deref(), Ok(CASTLES));
    }

    #[test]
    fn strategies_text_is_canonical() {
        let parsed = &catalogs().strategies;
        let text = format_v2_catalog_with_comments(&parsed.catalog, &parsed.header_comments);
        assert_eq!(text.as_deref(), Ok(STRATEGIES));
    }

    #[test]
    fn every_entry_round_trips_alone() {
        for parsed in both() {
            let kind = parsed.catalog.kind;
            for entry in &parsed.catalog.entries {
                let text = format_v2_single(entry, kind).unwrap();
                let again = parse_v2_single(&text, kind)
                    .unwrap_or_else(|found| panic!("{}\n{text}", listing(&found)));
                assert_eq!(&again.entry, entry);
            }
        }
    }

    #[test]
    fn canonical_json_round_trips() {
        for parsed in both() {
            let json = parsed.catalog.to_canonical_json();
            assert_eq!(CatalogIR::from_json(&json).as_ref(), Ok(&parsed.catalog));
        }
    }

    #[test]
    fn names_aliases_and_order_match_v1() {
        for (parsed, v1) in both().into_iter().zip([V1_CASTLES, V1_STRATEGIES]) {
            let v1 = parse_v1_to_ir(v1, parsed.catalog.kind, V1Options::default()).unwrap();
            let names = |catalog: &CatalogIR| -> Vec<(String, Vec<String>, bool)> {
                let entries = catalog.entries.iter();
                entries
                    .map(|entry| {
                        let group = entry.formation().is_none();
                        (entry.name().to_string(), entry.aliases().to_vec(), group)
                    })
                    .collect()
            };
            assert_eq!(names(&parsed.catalog), names(&v1.catalog));
        }
        let sizes = both().map(|parsed| parsed.catalog.entries.len());
        assert_eq!(sizes, [113, 244]);
    }

    #[test]
    fn igyoku_is_the_only_fallback() {
        let fallback: Vec<&str> = formations(&catalogs().castles)
            .filter(|f| f.role.is_fallback())
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(fallback, ["居玉"]);
        let igyoku = formation(CatalogKind::Castle, "居玉");
        assert_eq!(igyoku.evaluate, Evaluate::GameEnd);
        assert_eq!(igyoku.shared.igyoku, Some(true));
    }

    #[test]
    fn transitional_castles_are_stepping_stones() {
        let transitional: Vec<&str> = formations(&catalogs().castles)
            .filter(|f| role(f) == "transitional")
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(
            transitional,
            ["カニ囲い", "矢倉早囲い", "舟囲い", "片ツノ銀囲い"]
        );
    }

    #[test]
    fn themes_are_motifs() {
        for name in [
            "腰掛け銀",
            "棒銀",
            "早繰り銀",
            "原始棒銀",
            "対振り持久戦",
            "初手▲3六歩戦法",
            "初手▲7八飛戦法",
            "初手▲7八銀戦法",
            "2手目△3二飛戦法",
            "2手目△6二銀戦法",
            "2手目△7四歩戦法",
            "5手爆弾",
            "引き角",
            "筋違い角",
            "鎖鎌銀",
            "玉頭銀",
            "玉頭位取り",
            "5筋位取り",
            "6筋位取り",
        ] {
            assert_eq!(
                role(formation(CatalogKind::Strategy, name)),
                "motif",
                "{name}"
            );
        }
    }

    #[test]
    fn openings_are_openings() {
        for name in [
            "矢倉",
            "雁木戦法",
            "相掛かり",
            "横歩取り",
            "角換わり",
            "一手損角換わり",
            "右四間飛車",
            "中飛車",
            "四間飛車",
            "三間飛車",
            "向かい飛車",
            "角交換振り飛車",
            "陽動振り飛車",
            "石田流本組み",
            "鬼殺し",
            "右玉",
            "角換わり右玉",
            "戸辺流4→3戦法",
        ] {
            let found = role(formation(CatalogKind::Strategy, name));
            assert_eq!(found, "opening", "{name}");
        }
    }

    /// 手筋が戦型を消したり、手筋を辿った深さで戦型どうしの順が狂ったりしないこと
    #[test]
    fn refines_never_crosses_roles_in_strategies() {
        for from in formations(&catalogs().strategies) {
            for target in &from.refines {
                let to = formation(CatalogKind::Strategy, target);
                assert_eq!(role(from), role(to), "{} -> {target}", from.name);
            }
        }
    }

    #[test]
    fn complete_castles_do_not_refine_transitional_ones() {
        for from in formations(&catalogs().castles).filter(|f| role(f) == "complete") {
            for target in &from.refines {
                let to = formation(CatalogKind::Castle, target);
                assert_eq!(role(to), "complete", "{} -> {target}", from.name);
            }
        }
    }

    /// v1 の親ゲートで落ちていた囲いを戻したので、残るのは玉の位置を親に任せる 2 つだけ
    #[test]
    fn castle_gates_are_limited_to_shapes_without_a_king() {
        let gated: Vec<(&str, &str)> = formations(&catalogs().castles)
            .flat_map(|f| {
                f.requires
                    .iter()
                    .map(|r| (f.name.as_str(), r.target.as_str()))
            })
            .collect();
        assert_eq!(
            gated,
            [("四枚美濃", "天守閣美濃"), ("四枚銀冠", "居飛車銀冠")]
        );
    }

    /// 同じ条件の定義が 2 つあると、片方はいつも隠れる
    #[test]
    fn no_two_definitions_detect_the_same_thing() {
        for parsed in both() {
            let mut seen: BTreeMap<String, &str> = BTreeMap::new();
            for entry in &parsed.catalog.entries {
                let Some(projection) = detection_projection(entry) else {
                    continue;
                };
                let known = seen.insert(projection, entry.name());
                assert_eq!(known, None, "same as {}", entry.name());
            }
        }
    }

    #[test]
    fn groups_are_the_v1_categories() {
        let groups: BTreeSet<&str> = both()
            .into_iter()
            .flat_map(|parsed| &parsed.catalog.entries)
            .filter(|entry| entry.formation().is_none())
            .map(EntryIR::name)
            .collect();
        assert_eq!(groups, BTreeSet::from(["その他", "居飛車", "振り飛車"]));
    }
}

mod strategies {
    use super::*;

    main_tags! { Strategy;
    shiken_bisha: BLACK "四間飛車" @ 1,
        "2h6h";
    normal_shiken_bisha: BLACK "ノーマル四間飛車" @ 17,
        "7g7f 8c8d 2h6h 8d8e 8h7g 7a7b 6g6f 6a6b 7i7h 3c3d 5i4h 2b3c 4h3h 4c4d 3h2h \
         3a2b 3i3h";
    fujii_system: WHITE "藤井システム" @ 20,
        "2g2f 3c3d 2f2e 2b3c 7g7f 4c4d 3i4h 8b4b 5i6h 3a3b 6h7h 9c9d 4i5h 4a5b 8h7g \
         7a7b 7h8h 7c7d 9i9h 8a7c";
    sanken_bisha: BLACK "三間飛車" @ 1,
        "2h7h";
    normal_sanken_bisha: BLACK "ノーマル三間飛車" @ 19,
        "7g7f 8c8d 2h7h 8d8e 8h7g 3c3d 6g6f 7a6b 7i6h 6a5b 5i4h 5a4b 6i5h 7c7d 4h3h \
         6c6d 3h2h 8a7c 3i3h";
    ishida: BLACK "石田流" @ 7,
        "7g7f 3c3d 7f7e 8c8d 2h7h 8d8e 7h7f";
    ishida_hongumi: BLACK "石田流本組み" @ 9,
        "7g7f 3c3d 7f7e 3d3e 2h7h 8b3b 7h7f 6a7b 8i7g";
    haya_ishida: BLACK "早石田" @ 5,
        "7g7f 8b4b 7f7e 4c4d 2h7h";
    masuda_ishida: BLACK "升田式石田流" @ 7,
        "7g7f 8c8d 2h7h 3c3d 7f7e 8d8e 5i4h";
    naka_bisha: BLACK "中飛車" @ 3,
        "7g7f 8c8d 2h5h";
    gokigen_naka_bisha: WHITE "ゴキゲン中飛車" @ 4,
        "7g7f 5c5d 2g2f 8b5b";
    gosuji_kuraidori_naka_bisha: WHITE "5筋位取り中飛車" @ 6,
        "7g7f 5c5d 8h7g 8b5b 4i5h 5d5e";
    genshi_naka_bisha: BLACK "原始中飛車" @ 1,
        "2h5h";
    mukai_bisha: BLACK "向かい飛車" @ 5,
        "7g7f 8c8d 8h7g 8d8e 2h8h";
    direct_mukai_bisha: WHITE "ダイレクト向かい飛車" @ 8,
        "7g7f 3c3d 8h2b+ 3a2b 7i8h 2b3c 8h7g 8b2b";
    kakukokan_furibisha: WHITE "角交換振り飛車" @ 4,
        "7g7f 3c3d 8h2b+ 8b2b";
    uso_yagura: BLACK "ウソ矢倉" @ 9,
        "7g7f 3c3d 6g6f 8c8d 7i7h 8d8e 7h7g 7a7b 2h7h";
    yodo_furibisha: WHITE "陽動振り飛車" @ 4,
        "7g7f 8c8d 2g2f 8b5b";
    yagura: BLACK "矢倉" @ 13,
        "7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 5g5f 7c7d 6i7h 5c5d 4i5h 3a3b 5i6i";
    yagura_bogin: WHITE "矢倉棒銀" @ 20,
        "9g9f 3c3d 2g2f 3a4b 2f2e 4b3c 8h9g 6a5b 3i4h 4a3b 7i6h 5a4a 5i5h 9c9d 4i3i \
         8c8d 6i7i 7a7b 2h2f 7b8c";
    yagura_naka_bisha: WHITE "矢倉中飛車" @ 22,
        "7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a4b 4i5h 4a3b 5h6g 5a4a 6h7g \
         6c6d 8h7i 6b6c 6i7h 7c7d 5i6i 8b5b";
    gangi: BLACK "雁木戦法" @ 13,
        "7g7f 8c8d 7i6h 8d8e 8h7g 3c3d 6g6f 7a6b 6h6g 7c7d 6i7h 6b7c 4i5h";
    kakugawari: WHITE "角換わり" @ 4,
        "7g7f 3c3d 8h7g 2b7g+";
    kakugawari_koshikake_gin: BLACK "角換わり腰掛け銀" @ 27,
        "7g7f 3c3d 6i7h 2b8h+ 7i8h 3a2b 8h7g 2b3c 5i6h 8b4b 3i4h 5a6b 4g4f 6b7b 4h4g \
         7b8b 4g5f 4c4d 4i4h 7a7b 3g3f 9c9d 2i3g 2c2d 2g2f 4b2b 2h2i";
    kakugawari_hayakuri_gin: BLACK "角換わり早繰り銀" @ 15,
        "2g2f 3c3d 2f2e 2b3c 7g7f 3a2b 3i3h 4a3b 3g3f 1c1d 8h3c+ 2b3c 3h3g 1a1b 3g4f";
    kakugawari_bogin: WHITE "角換わり棒銀" @ 10,
        "7g7f 3c3d 8h2b+ 3a2b 7i8h 7a7b 3i4h 8c8d 9g9f 7b8c";
    ittezon_kakugawari: BLACK "一手損角換わり" @ 5,
        "7g7f 8c8d 6i7h 3c3d 8h2b+";
    migi_shiken_bisha: WHITE "右四間飛車" @ 2,
        "7g7f 8b6b";
    migi_shiken_kyusen: BLACK "右四間飛車急戦" @ 9,
        "4g4f 3c3d 2h4h 8b4b 3i3h 5a6b 3h4g 6b7b 4g5f";
    taifuri_jikyusen: BLACK "対振り持久戦" @ 7,
        "5i6h 8b3b 7g7f 3a4b 8h7g 5a6b 6h7h";
    aigakari: WHITE "相掛かり" @ 6,
        "2g2f 8c8d 6i7h 8d8e 2f2e 4a3b";
    yokofudori: BLACK "横歩取り" @ 15,
        "2g2f 3c3d 7g7f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d";
    ai_yokofudori: WHITE "相横歩取り" @ 18,
        "2g2f 3c3d 7g7f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d \
         2b8h+ 7i8h 8f7f";
    aonoryu: BLACK "青野流" @ 17,
        "7g7f 8c8d 2g2f 3c3d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d \
         2b3c 5i5h";
    sansan_kaku_kuchusen: WHITE "△3三角型空中戦法" @ 16,
        "7g7f 8c8d 2g2f 3c3d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d \
         2b3c";
    migigyoku: BLACK "右玉" @ 13,
        "3i4h 3c3d 4g4f 4c4d 4h4g 4a3b 3g3f 6a5b 2i3g 5b4c 5i4h 5c5d 2h2i";
    kakugawari_migigyoku: WHITE "角換わり右玉" @ 26,
        "7g7f 3c3d 2g2f 4a3b 2f2e 2b3c 3i4h 3a4b 8h3c+ 4b3c 7i8h 7a7b 8h7g 6c6d 6i7h \
         7b6c 3g3f 6a5b 4g4f 7c7d 4h4g 8a7c 2i3g 5a6b 4i4h 8b8a";
    habu_migigyoku: WHITE "羽生流右玉" @ 16,
        "5g5f 7a6b 2h5h 6c6d 7g7f 6b6c 5i4h 7c7d 4h3h 8a7c 3h2h 5a6b 3i4h 8b8a 5h7h \
         6a7b";
    tsunogin_migigyoku: BLACK "ツノ銀型右玉" @ 29,
        "7g7f 3c3d 2g2f 8c8d 6g6f 7a6b 7i6h 5a4b 3i4h 3a3b 6h6g 4b3a 4g4f 6a5b 4h4g \
         6c6d 8h7g 6b6c 3g3f 7c7d 2i3g 6c5d 6i7h 9c9d 4i5h 8a7c 2h2i 8d8e 5i4h";
    tobe_four_three: WHITE "戸辺流4→3戦法" @ 12,
        "7g7f 3c3d 2g2f 8b4b 2f2e 6a6b 6g6f 5a6a 3i4h 6a7b 5g5f 4b3b";
    three_four_three: WHITE "3→4→3戦法" @ 12,
        "7g7f 3c3d 2g2f 3d3e 5i6h 8b4b 3i4h 5a6b 2f2e 6b7b 6h7h 4b3b";
    onigoroshi: BLACK "鬼殺し" @ 3,
        "7g7f 3c3d 8i7g";
    chokyusen: BLACK "超急戦" @ 17,
        "7g7f 5c5d 2g2f 3c3d 2f2e 8b5b 4i5h 5d5e 2e2d 2c2d 2h2d 5e5f 5g5f 2b8h+ 7i8h \
         B*3c 2d2a+";
    ureshino: BLACK "嬉野流" @ 1,
        "7i6h";
    shin_ureshino: BLACK "新嬉野流" @ 5,
        "7i6h 3c3d 5g5f 8c8d 6h5g";
    hineri_bisha: BLACK "ひねり飛車" @ 7,
        "2g2f 3c3d 2f2e 2b3c 2h2f 3c4d 2f3f";
    chikatetsu_bisha: BLACK "地下鉄飛車" @ 31,
        "7g7f 3c3d 2g2f 4c4d 3i4h 8b4b 5g5f 5a6b 3g3f 3a3b 5i5h 7a7b 2i3g 6b7a 4i3h \
         7a8b 7i6h 9c9d 6i7h 9d9e 2h2i 4a5b 8h6f 6c6d 8i7g 5b6c 9i9h 7c7d 9g9f 9e9f \
         2i9i";
    yontekaku: WHITE "四手角" @ 32,
        "2g2f 3c3d 2f2e 2b3c 3i4h 3a2b 7g7f 7a6b 3g3f 4a3b 6g6f 5a4a 1g1f 1c1d 7i6h \
         5c5d 4g4f 6b5c 6i7h 7c7d 4h4g 3c5a 9g9f 9c9d 6h6g 6a5b 5i6h 8c8d 2i3g 8d8e \
         8h7g 5a8d";
    u_turn_bisha: WHITE "Uターン飛車" @ 32,
        "9g9f 1c1d 9f9e 8c8d 9i9h 8d8e 7i7h 8e8f 8g8f 8b8f 8h9g 8f9f 7h8g 9f9e 9g5c+ \
         9e5e 5c9g 5e5g+ 2h5h P*5f 5h5g 5f5g+ R*5c R*5b 5c4c+ P*5h 4i5h 5g5h 6i5h P*5g \
         P*5c 5b8b";
    hashi_bogin: BLACK "端棒銀" @ 7,
        "7g7f 8c8d 7i6h 8d8e 6h7g 8e8f 7g8f";
    koshikake_gin: BLACK "腰掛け銀" @ 9,
        "7g7f 3c3d 3i4h 4c4d 4g4f 4a3b 4h4g 8b4b 4g5f";
    bogin: BLACK "棒銀" @ 11,
        "2g2f 5c5d 2f2e 8b5b 3i3h 4a3b 5i4h 3a4b 3h2g 4b5c 2g2f";
    legspe: BLACK "レグスペ" @ 35,
        "7g7f 8c8d 2h6h 8d8e 8h7g 6a5b 7i7h 3c3d 5i4h 7a6b 4h3h 5c5d 3h2h 6b5c 1i1h \
         4a3b 6g6f 3a4b 2h1i 1c1d 3i2h 1d1e 4i3i 4b3c 6i5h 3c2d 5h4h 2b4d 4h3h 2a3c \
         6f6e 5a4b 7g4d 4c4d 7h7g";
    toyama: BLACK "遠山流" @ 7,
        "5g5f 5c5d 7g7f 8b5b 2h5h 3c3d 4i3h";
    takada_hidarigyoku: BLACK "高田流左玉" @ 37,
        "7g7f 8c8d 7i6h 8d8e 8h7g 3c3d 6g6f 3d3e 2h3h 8b3b 5g5f 5a6b 4i4h 6b7b 6h6g \
         1c1d 1g1f 4a5b 5i6h 2b1c 6h7h 3b3d 6i5h 3a4b 3i2h 7b8b 3h3i 9a9b 9g9f 8b9a \
         7g6h 7a8b 8i7g 2a3c 6h4f 6a7a 3i8i";
    }
}

mod castles {
    use super::*;

    main_tags! { Castle;
    mino: BLACK "美濃囲い" @ 11,
        "2h6h 3c3d 5i4h 5a4b 4h3h 7a6b 3h2h 4b3b 3i3h 6a5b 6i5h";
    kata_mino: BLACK "片美濃囲い" @ 9,
        "2h5h 4a3b 5i4h 5a4b 4h3h 6a5b 3h2h 3c3d 3i3h";
    taka_mino: BLACK "高美濃囲い" @ 15,
        "2h6h 3c3d 5i4h 5a4b 4h3h 7a6b 3h2h 4b3b 3i3h 6a5b 6i5h 5c5d 4g4f 8c8d 5h4g";
    ginkanmuri: BLACK "銀冠" @ 23,
        "7g7f 3c3d 2h6h 4a3b 5i4h 4c4d 4h3h 6a5b 3h2h 3a4b 3i3h 5b4c 6i5h 4b3c 4g4f \
         5c5d 5h4g 5a4a 2g2f 2b3a 3h2g 3a4b 4i3h";
    igyoku: BLACK "居玉" @ 5,
        "7g7f 3c3d 8h2b+ 3a4b 2b1a";
    funagakoi: WHITE "舟囲い" @ 8,
        "2h6h 6a5b 6g6f 5a4b 6f6e 7a6b 7i7h 4b3b";
    kanigakoi: BLACK "カニ囲い" @ 7,
        "6i7h 3c3d 7i6h 8b4b 5i6i 5a6b 4i5h";
    kin_yagura: BLACK "金矢倉" @ 19,
        "7g7f 3c3d 6i7h 2b8h+ 7i8h 8c8d 8h7g 8d8e 4i5h 9c9d 5i6i 9d9e 6g6f 1c1d 5h6g \
         2c2d 6i7i B*6d 7i8h";
    so_yagura: BLACK "総矢倉" @ 27,
        "7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 5i6h 5c5d 6h7h 6a5b 4i5h 3a3b 5g5f 4c4d 6g6f \
         2b3a 3i4h 5a4b 5h6g 4b3c 8h7i 3c2b 7h8h 5b4c 6i7h 7c7d 4h5g";
    yagura_hayagakoi: BLACK "矢倉早囲い" @ 17,
        "7g7f 3c3d 2g2f 2b8h+ 7i8h 3a2b 8h7g 2b3c 5i6h 5a4b 6h7h 6a5b 4i5h 4b3b 6g6f \
         3b2b 5h6g";
    amano_yagura: WHITE "天野矢倉" @ 24,
        "7g7f 3c3d 3i4h 8c8d 8h2b+ 3a2b 7i8h 2b3c 6i7h 5a4b 6g6f 4b3b 5g5f 6a5b 4h5g \
         4c4d 6f6e 5b4c 5g6f 7a6b 7f7e 8d8e 8h7g 4a4b";
    ibisha_anaguma: BLACK "居飛車穴熊" @ 27,
        "2g2f 3c3d 2f2e 2b3c 5i6h 8b4b 6h7h 4c4d 7g7f 3a3b 8h7g 3b4c 7h8h 9c9d 9i9h \
         9d9e 8h9i 7a7b 7i8h 7c7d 6i7i 8c8d 4i5i 8a7c 5i6i 4a3b 6i7h";
    yonmai_anaguma: BLACK "四枚穴熊" @ 31,
        "2g2f 3c3d 7g7f 4c4d 3i4h 8b4b 5g5f 2b3c 4h5g 3a3b 5i6h 5a6b 6h7h 6b7b 8h7g \
         7b8b 7h8h 7a7b 9i9h 4a5b 8h9i 3d3e 7i8h 4d4e 6i7i 9c9d 4i5i 6c6d 5i6i 4b4d \
         6i7h";
    furibisha_anaguma: BLACK "振り飛車穴熊" @ 13,
        "2h7h 8c8d 5i4h 3a4b 4h3h 5c5d 1i1h 4b5c 3h2h 2b3a 2h1i 8d8e 3i2h";
    hidari_mino: WHITE "左美濃" @ 8,
        "5g5f 3c3d 2h5h 6a5b 5f5e 5a4b 7g7f 3a3b";
    ibisha_ginkanmuri: BLACK "居飛車銀冠" @ 19,
        "2g2f 3c3d 7g7f 8b4b 3i4h 5a6b 5i6h 6b7b 6h7h 2b8h+ 7h8h 3a3b 7i7h 3b3c 8g8f \
         7b8b 7h8g 9a9b 6i7h";
    nakazumai: BLACK "中住まい" @ 5,
        "6i7h 3c3d 4i3h 4c4d 5i5h";
    elmo: BLACK "エルモ囲い" @ 7,
        "5i6h 8b4b 6h7h 7a7b 7i6h 7c7d 6i7i";
    shingata_gangi: BLACK "新型雁木" @ 35,
        "2g2f 3c3d 2f2e 2b3c 7g7f 4c4d 3i4h 3a3b 4i5h 6a5b 7i6h 8c8d 6i7h 8d8e 8h7g \
         5b4c 6g6f 5c5d 5g5f 3c4b 6h6g 3b3c 3g3f 4a3b 4g4f 5a4a 1g1f 1c1d 4h4g 7a6b \
         2i3g 4a3a 2h2i 6c6d 7g6h";
    old_gangi: WHITE "オールド雁木" @ 18,
        "5g5f 5c5d 2h5h 3a4b 6i7h 7a6b 7g7f 6b5c 5i4h 4c4d 7i6h 4b4c 4h3h 4a3b 3h2h \
         5a4a 1i1h 6a5b";
    kinmuso: BLACK "金無双" @ 15,
        "7g7f 3c3d 2h7h 4c4d 7f7e 3a4b 5i4h 4b4c 4h3h 2b3c 4i4h 4c5d 6i5h 8b2b 3i2h";
    matsuo_anaguma: WHITE "松尾流穴熊" @ 36,
        "7g7f 8c8d 5g5f 8d8e 8h7g 3c3d 5f5e 7a6b 2h5h 6a5b 7i6h 5a4b 6h5g 4b3b 5g4f \
         4c4d 5i4h 5b4c 4h3h 2b3c 3h2h 3b2b 1i1h 1a1b 2h1i 2b1a 3i2h 3a2b 4i3i 4a3b \
         9g9f 6b5a 9f9e 5a4b 3g3f 4b3a";
    ginkanmuri_anaguma: BLACK "銀冠穴熊" @ 35,
        "2g2f 3c3d 2f2e 2b3c 7g7f 8b4b 3i4h 3a3b 4i5h 5a6b 5i6h 3c8h+ 7i8h 6b7b 6i7h \
         3b3c 6h7i 7b8b 9g9f 9a9b 8g8f 8b9a 8h8g 7a8b 5h6h 6a7a 9i9h 4a5b 7i8h 5b6b \
         8h9i 6b7b 7h8h 4b2b 6h7h";
    ibisha_kinkanmuri: WHITE "居飛車金冠" @ 28,
        "2g2f 3a3b 2f2e 3c3d 2e2d 2c2d 2h2d 3b3c 2d2h P*2d P*2c 2b3a 7g7f 4c4d 3i4h \
         4a3b 3g3f 3b2c 4h3g 6a5b 1g1f 5b4c 7i6h 5a4b 5g5f 4b3b 4i5h 3b2b";
    hekomi_yagura: BLACK "へこみ矢倉" @ 21,
        "7g7f 7a6b 5i6h 4a3b 6h7h 3c3d 3i4h 6c6d 8h2b+ 3a2b 7i8h 2b3c 8h7g 6b6c 7h8h \
         3c4d 6i7h 5a4b 4i5h 6c5d 5h6h";
    }
}

mod repaired {
    use super::*;

    /// `28 > 58` から `28 > 88` のどれでも、2筋を突いてあれば陽動
    #[test]
    fn yodo_covers_every_file() {
        for (file, basic) in [
            (5, "中飛車"),
            (6, "四間飛車"),
            (7, "三間飛車"),
            (8, "向かい飛車"),
        ] {
            let played = play(&format!("2g2f 8c8d 7g7f 3c3d 8h7g 4c4d 2h{file}h"));
            assert_eq!(played.ply("陽動振り飛車", BLACK), Some(7), "{file}");
            assert_eq!(played.ply(basic, BLACK), Some(7), "{file}");
            assert_eq!(played.strategy(BLACK), Some("陽動振り飛車"), "{file}");
        }
    }

    #[test]
    fn yodo_needs_the_pushed_pawn_at_the_swing() {
        let played = play("7g7f 8c8d 2h6h 3c3d 2g2f");
        assert_eq!(played.ply("陽動振り飛車", BLACK), None);
        assert_eq!(played.strategy(BLACK), Some("四間飛車"));
    }

    /// 突いていない 27 の歩を角に取られ、27 が空いてから振った形
    #[test]
    fn yodo_ignores_a_captured_unmoved_pawn() {
        let played = play("7g7f 3c3d 8h2b+ 3a2b 7i8h B*4e 1g1f 4e2g+ 9g9f 2g4e 9f9e 8c8d 2h6h");
        assert_eq!(played.ply("四間飛車", BLACK), Some(13));
        assert_eq!(played.ply("陽動振り飛車", BLACK), None);
    }

    #[test]
    fn yodo_needs_a_static_rook_opponent() {
        let played = play("2g2f 3c3d 7g7f 8b4b 2h6h");
        assert_eq!(played.ply("陽動振り飛車", BLACK), None);
        assert_eq!(played.ply("四間飛車", BLACK), Some(5));
    }

    #[test]
    fn yodo_needs_a_swing() {
        let played = play("2g2f 8c8d 2f2e 8d8e 6i7h 4a3b");
        for side in [BLACK, WHITE] {
            assert_eq!(played.ply("陽動振り飛車", side), None);
        }
    }

    const TOBE: &str = "7g7f 3c3d 2g2f 8b4b 2f2e 6a6b 6g6f 5a6a 3i4h 6a7b 5g5f";

    #[test]
    fn tobe_fires_without_the_three_four_three_gate() {
        let played = play(&format!("{TOBE} 4b3b"));
        assert_eq!(played.ply("戸辺流4→3戦法", WHITE), Some(12));
        assert_eq!(played.ply("3→4→3戦法", WHITE), None);
        assert_eq!(played.ply("四間飛車", WHITE), Some(4));
    }

    #[test]
    fn tobe_needs_the_rook_to_pass_the_fourth_file() {
        let direct = TOBE.replace("8b4b", "8b3b");
        let played = play(&format!("{direct} 9c9d"));
        assert_eq!(played.ply("戸辺流4→3戦法", WHITE), None);
        assert_eq!(played.ply("三間飛車", WHITE), Some(4));
    }

    #[test]
    fn tobe_closes_at_ply_sixteen() {
        let on_time = play(&format!("{TOBE} 9c9d 9g9f 1c1d 1g1f 4b3b"));
        assert_eq!(on_time.ply("戸辺流4→3戦法", WHITE), Some(16));
        let late = play(&format!("{TOBE} 9c9d 9g9f 1c1d 1g1f 9d9e 4g4f 4b3b"));
        assert_eq!(late.ply("戸辺流4→3戦法", WHITE), None);
    }

    #[test]
    fn ishida_hongumi_supersedes_every_earlier_stage() {
        let played = play("7g7f 3c3d 7f7e 8c8d 2h7h 8d8e 7h7f 6a7b 8i7g");
        assert_eq!(played.ply("三間飛車", BLACK), Some(5));
        assert_eq!(played.ply("石田流", BLACK), Some(7));
        assert_eq!(played.ply("石田流本組み", BLACK), Some(9));
        assert_eq!(played.strategy(BLACK), Some("石田流本組み"));
    }

    #[test]
    fn ishida_hongumi_needs_the_knight() {
        let played = play("7g7f 3c3d 7f7e 8c8d 2h7h 8d8e 7h7f 6a7b 9g9f");
        assert_eq!(played.ply("石田流本組み", BLACK), None);
        assert_eq!(played.strategy(BLACK), Some("石田流"));
    }

    /// 26 から回った飛車は、同じ形でも石田流ではない
    #[test]
    fn a_rook_from_the_second_file_is_not_ishida() {
        let played = play(
            "2g2f 3c3d 2f2e 4a3b 2e2d 2c2d 2h2d P*2c 2d2f 5c5d 7g7f 5d5e 7f7e 8c8d \
             2f7f 7a7b 8i7g",
        );
        assert_eq!(played.ply("石田流", BLACK), None);
        assert_eq!(played.ply("石田流本組み", BLACK), None);
    }

    const KAKUGAWARI_MIGIGYOKU: &str = "7g7f 3c3d 2g2f 4a3b 2f2e 2b3c 3i4h 3a4b 8h3c+ 4b3c \
         7i8h 7a7b 8h7g 6c6d 6i7h 7b6c 3g3f 6a5b 4g4f 7c7d 4h4g 8a7c 2i3g 5a6b 4i4h 8b8a";

    #[test]
    fn kakugawari_migigyoku_supersedes_both_parents() {
        let played = play(KAKUGAWARI_MIGIGYOKU);
        assert_eq!(played.ply("右玉", WHITE), Some(26));
        assert_eq!(played.ply("角換わり右玉", WHITE), Some(26));
        assert_eq!(played.strategy(WHITE), Some("角換わり右玉"));
        let formation = formation(CatalogKind::Strategy, "角換わり右玉");
        assert_eq!(formation.belongs_to, ["角換わり", "右玉"]);
        assert_eq!(formation.refines, ["角換わり", "右玉"]);
    }

    /// 角換わりは先手に成立していて、右玉に組んだのは後手
    #[test]
    fn kakugawari_migigyoku_accepts_an_exchange_by_either_side() {
        let played = play(KAKUGAWARI_MIGIGYOKU);
        assert_eq!(played.ply("角換わり", BLACK), Some(9));
        assert_eq!(played.ply("角換わり", WHITE), None);
    }

    /// 仕掛けた側だけでなく、取り返した側も角換わり
    #[test]
    fn kakugawari_covers_both_sides_of_the_exchange() {
        let white_starts = play("7g7f 8c8d 2g2f 8d8e 8h7g 3c3d 7i8h 2b7g+ 8h7g");
        assert_eq!(white_starts.ply("角換わり", WHITE), Some(8));
        assert_eq!(white_starts.ply("角換わり", BLACK), Some(9));
        let black_starts = play("2g2f 3c3d 7g7f 8c8d 2f2e 4a3b 6i7h 2b3c 8h3c+ 3b3c");
        assert_eq!(black_starts.ply("角換わり", BLACK), Some(9));
        assert_eq!(black_starts.ply("角換わり", WHITE), Some(10));
        for played in [white_starts, black_starts] {
            for side in [BLACK, WHITE] {
                assert_eq!(played.strategy(side), Some("角換わり"));
            }
        }
    }

    /// 飛車先を突いていない側は、まだ振るかもしれない。突いてから、自分の次の手で成立する
    #[test]
    fn kakugawari_defender_waits_for_both_rook_pawns() {
        let opening = "7g7f 3c3d 2g2f 2b8h+ 7i8h 3a2b 3i4h";
        let swung = play(&format!("{opening} 2b3c 5i6h 8b2b"));
        assert_eq!(swung.ply("角換わり", BLACK), None);
        assert_eq!(swung.strategy(WHITE), Some("ダイレクト向かい飛車"));
        let pushed = play(&format!("{opening} 8c8d 5i6h"));
        assert_eq!(pushed.ply("角換わり", BLACK), Some(9));
    }

    /// 振ってから 82 へ戻した飛車を、初めから居飛車だったことにしない
    #[test]
    fn kakugawari_defender_ignores_a_ranging_rook_that_came_back() {
        let played = play(
            "2g2f 3c3d 2f2e 2b3c 7g7f 3c8h+ 7i8h 3a3b B*2b 3b3c 2b1a+ 8b3b 1a2a 3b8b \
             2a4c 4a4b 4c6e B*4c 6e6f 8c8d",
        );
        assert_eq!(played.ply("三間飛車", WHITE), Some(12));
        assert_eq!(played.ply("角換わり", BLACK), None);
    }

    #[test]
    fn kakugawari_ignores_the_exchange_in_yokofudori() {
        let played = play(
            "2g2f 3c3d 7g7f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d \
             2b8h+ 7i8h 8f7f",
        );
        assert_eq!(played.ply("横歩取り", BLACK), Some(15));
        for side in [BLACK, WHITE] {
            assert_eq!(played.ply("角換わり", side), None);
        }
    }

    /// 7八金が 9 手目なので、6 手目までと 7 手目の形では拾えない
    const AIGAKARI: &str = "2g2f 8c8d 2f2e 8d8e 3i3h 4a3b 1i1h 7a7b 6i7h 6a5b";

    /// 2四歩でも 3八銀でも、先手は 7 手目、後手は 6 手目に成立する
    #[test]
    fn aigakari_covers_both_sides_by_the_seventh_move() {
        for seventh in ["2e2d", "3i3h"] {
            let played = play(&format!("2g2f 8c8d 2f2e 8d8e 6i7h 4a3b {seventh}"));
            assert_eq!(played.ply("相掛かり", BLACK), Some(7), "{seventh}");
            assert_eq!(played.ply("相掛かり", WHITE), Some(6), "{seventh}");
            for side in [BLACK, WHITE] {
                assert_eq!(played.strategy(side), Some("相掛かり"), "{seventh}");
            }
        }
    }

    /// 相手の手で形が揃うと 6 手目までの形では拾えない。5八玉か 3六歩で成立する
    #[test]
    fn aigakari_fires_after_the_sixth_move() {
        for (rest, ply) in [
            ("", None),
            ("5i5h", Some(11)),
            ("9g9f 1c1d 3g3f", Some(13)),
            ("2e2d 2c2d 2h2d P*2c 2d2f 6c6d 3g3f", Some(17)),
        ] {
            let played = play(&format!("{AIGAKARI} {rest}"));
            assert_eq!(played.ply("相掛かり", BLACK), ply, "{rest}");
            assert_eq!(played.strategy(BLACK), ply.map(|_| "相掛かり"), "{rest}");
        }
    }

    #[test]
    fn aigakari_closes_at_ply_twenty() {
        let shuffle = "1g1f 1c1d 9g9f 9c9d 9f9e 1d1e 4i4h 5b6b";
        let on_time = play(&format!("{AIGAKARI} {shuffle} 5i5h"));
        assert_eq!(on_time.ply("相掛かり", BLACK), Some(19));
        let late = play(&format!("{AIGAKARI} {shuffle} 4h4i 6b5b 5i5h"));
        assert_eq!(late.ply("相掛かり", BLACK), None);
    }

    /// 角道が両方とも開いた形は横歩取りと空中戦法のもの
    #[test]
    fn aigakari_stays_out_of_yokofudori_and_kuchusen() {
        let played = play(
            "7g7f 8c8d 2g2f 3c3d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d \
             2b3c 5i5h",
        );
        for side in [BLACK, WHITE] {
            assert_eq!(played.ply("相掛かり", side), None);
        }
        assert_eq!(played.ply("横歩取り", BLACK), Some(15));
        assert_eq!(played.strategy(WHITE), Some("△3三角型空中戦法"));
    }

    #[test]
    fn aigakari_stays_out_of_yagura_and_gangi() {
        for (usis, name) in [
            (
                "7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 5g5f 7c7d 6i7h 5c5d 4i5h 4a3b 5i6i",
                "矢倉",
            ),
            (
                "7g7f 8c8d 7i6h 8d8e 8h7g 3c3d 6g6f 7a6b 6h6g 7c7d 6i7h 4a3b 4i5h",
                "雁木戦法",
            ),
        ] {
            let played = play(&format!("{usis} 1c1d 2g2f 9c9d 2f2e 9d9e 3g3f"));
            assert_eq!(played.ply("相掛かり", BLACK), None, "{name}");
            assert_eq!(played.strategy(BLACK), Some(name));
        }
    }

    /// 相掛かりの出だしから移った先の、より詳しい戦型が代表の札になる
    #[test]
    fn openings_reached_through_aigakari_supersede_it() {
        for (rest, aigakari, name, ply) in [
            (
                "5i5h 9c9d 9g9f 7c7d 2e2d 2c2d 2h2d 3c3d 7g7f 7b7c 1g1f 8e8f 8g8f 8b8f 2d3d",
                11,
                "横歩取り",
                25,
            ),
            (
                "9g9f 9c9d 3g3f 8e8f 8g8f 8b8f 3h3g 8f8e P*8g 3c3d 3g4f",
                13,
                "新村田システム",
                21,
            ),
        ] {
            let played = play(&format!("{AIGAKARI} {rest}"));
            assert_eq!(played.ply("相掛かり", BLACK), Some(aigakari), "{name}");
            assert_eq!(played.main(CatalogKind::Strategy, BLACK), Some((name, ply)));
        }
    }

    #[test]
    fn migigyoku_without_a_bishop_exchange_is_not_kakugawari() {
        let played = play(
            "7g7f 3c3d 2g2f 8c8d 6g6f 7a6b 7i6h 5a4b 3i4h 3a3b 6h6g 4b3a 4g4f 6a5b 4h4g \
             6c6d 8h7g 6b6c 3g3f 7c7d 2i3g 6c5d 6i7h 9c9d 4i5h 8a7c 2h2i 8d8e 5i4h",
        );
        assert_eq!(played.ply("右玉", BLACK), Some(29));
        assert_eq!(played.ply("角換わり右玉", BLACK), None);
    }

    #[test]
    fn onigoroshi_fires_before_the_rook_moves() {
        let played = play("7g7f 3c3d 8i7g");
        assert_eq!(played.ply("鬼殺し", BLACK), Some(3));
        assert_eq!(played.ply("三間飛車", BLACK), None);
    }

    #[test]
    fn onigoroshi_stays_the_main_tag_after_the_rook_moves() {
        let played = play("7g7f 3c3d 8i7g 8c8d 2h7h");
        assert_eq!(played.ply("三間飛車", BLACK), Some(5));
        assert_eq!(played.strategy(BLACK), Some("鬼殺し"));
    }

    #[test]
    fn onigoroshi_needs_the_third_move_and_the_open_diagonal() {
        for usis in ["7g7f 8c8d 8i7g", "7g7f 3c3d 9g9f 8c8d 8i7g"] {
            assert_eq!(play(usis).ply("鬼殺し", BLACK), None, "{usis}");
        }
    }

    #[test]
    fn shingata_gangi_has_a_real_parent() {
        let shingata = formation(CatalogKind::Castle, "新型雁木");
        assert_eq!(shingata.belongs_to, ["オールド雁木"]);
        assert!(shingata.requires.is_empty() && shingata.refines.is_empty());
        formation(CatalogKind::Castle, "オールド雁木");
    }

    #[test]
    fn old_and_new_gangi_are_different_castles() {
        let played = play(
            "5g5f 5c5d 2h5h 3a4b 6i7h 7a6b 7g7f 6b5c 5i4h 4c4d 7i6h 4b4c 4h3h 4a3b 3h2h \
             5a4a 1i1h 6a5b",
        );
        assert_eq!(played.ply("オールド雁木", WHITE), Some(18));
        assert_eq!(played.ply("新型雁木", WHITE), None);
    }

    #[test]
    fn ittezon_needs_the_gold_on_78() {
        let played = play("7g7f 3c3d 8h2b+");
        assert_eq!(played.ply("一手損角換わり", BLACK), None);
    }

    #[test]
    fn exchange_on_33_is_kakugawari_and_not_ittezon() {
        let played = play("7g7f 3c3d 6i7h 2b3c 8h3c+");
        assert_eq!(played.ply("角換わり", BLACK), Some(5));
        assert_eq!(played.ply("一手損角換わり", BLACK), None);
    }

    const CHOKYUSEN: &str = "7g7f 5c5d 2g2f 3c3d 2f2e 8b5b 4i5h 5d5e 2e2d 2c2d 2h2d 5e5f 5g5f \
         2b8h+ 7i8h B*3c";

    #[test]
    fn chokyusen_starts_with_the_dragon() {
        assert_eq!(play(CHOKYUSEN).ply("超急戦", BLACK), None);
        let dragon = play(&format!("{CHOKYUSEN} 2d2a+"));
        assert_eq!(dragon.ply("超急戦", BLACK), Some(17));
        let retreat = play(&format!("{CHOKYUSEN} 2d2h"));
        assert_eq!(retreat.ply("超急戦", BLACK), None);
    }

    #[test]
    fn legspe_needs_a_bishop_exchange() {
        let played = play(
            "7g7f 3c3d 6g6f 8c8d 2h6h 7a6b 5i4h 5a4b 4h3h 4b3b 3h2h 6a5b 1i1h 1c1d 2h1i \
             9c9d 3i2h 5c5d 4i3i 6b5c 6i5h 7c7d 5h4h 6c6d 4h3h",
        );
        assert_eq!(played.ply("四間飛車", BLACK), Some(5));
        assert_eq!(played.ply("振り飛車穴熊", BLACK), Some(17));
        assert_eq!(played.ply("レグスペ", BLACK), None);
    }

    #[test]
    fn direct_mukai_bisha_is_one_rook_move() {
        let played = play("7g7f 3c3d 6g6f 8b4b 2g2f 3a3b 2f2e 3b3c 7i6h 2b3a 6h6g 4b2b");
        assert_eq!(played.ply("向かい飛車", WHITE), Some(12));
        assert_eq!(played.ply("ダイレクト向かい飛車", WHITE), None);
    }

    /// v1 の 4 つの `visited:` は「どれか」の意味だった
    #[test]
    fn origin_lists_are_alternatives() {
        for (name, moves) in [
            ("四手角", 4),
            ("Uターン飛車", 4),
            ("地下鉄飛車", 2),
            ("端棒銀", 2),
        ] {
            let formation = formation(CatalogKind::Strategy, name);
            assert_eq!(formation.shared.finish_moves.len(), moves, "{name}");
            assert!(formation.shared.paths.is_empty(), "{name}");
        }
    }
}

mod ordering {
    use super::*;

    /// 金を 58 に上がってから玉を囲うと、片美濃囲いを通らない
    #[test]
    fn mino_does_not_wait_for_kata_mino() {
        let played = play("2h6h 3c3d 5i4h 5a4b 4h3h 7a6b 6i5h 4b3b 3h2h 6a5b 3i3h");
        assert_eq!(played.ply("片美濃囲い", BLACK), None);
        assert_eq!(
            played.main(CatalogKind::Castle, BLACK),
            Some(("美濃囲い", 11))
        );
    }

    #[test]
    fn mino_supersedes_kata_mino() {
        let played = play("2h6h 3c3d 5i4h 5a4b 4h3h 7a6b 3h2h 4b3b 3i3h 6a5b 6i5h");
        assert_eq!(played.ply("片美濃囲い", BLACK), Some(9));
        assert_eq!(played.castle(BLACK), Some("美濃囲い"));
    }

    #[test]
    fn igyoku_is_suppressed_only_for_the_castled_side() {
        let played = play("7g7f 3c3d 6i7h 4c4d 4i3h 9c9d 5i5h 8b4b");
        assert_eq!(played.castle(BLACK), Some("中住まい"));
        assert_eq!(played.ply("居玉", BLACK), None);
        assert_eq!(played.castle(WHITE), Some("居玉"));
    }

    #[test]
    fn igyoku_covers_both_sides_when_nobody_castles() {
        let played = play("7g7f 3c3d 8h2b+ 3a2b");
        for side in [BLACK, WHITE] {
            assert_eq!(played.castle(side), Some("居玉"));
        }
    }

    #[test]
    fn a_moved_king_is_not_igyoku() {
        let played = play("5i6h 3c3d 7g7f 4c4d");
        assert_eq!(played.castle(BLACK), None);
        assert_eq!(played.castle(WHITE), Some("居玉"));
    }

    /// 玉か 2 枚目の金のどちらかを入れれば矢倉になる、先手の形
    const NEARLY_YAGURA: &str = "7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 5g5f 5c5d 6i7h 3a3b";

    /// 手数を待たずに、玉と 2 枚目の金が揃った手で成立する
    #[test]
    fn yagura_needs_the_king_and_the_second_gold() {
        for (first, last) in [("4i5h", "5i6i"), ("5i6i", "4i5h")] {
            let done = play(&format!("{NEARLY_YAGURA} {first} 7c7d {last}"));
            assert_eq!(done.ply("矢倉", BLACK), Some(13), "{last}");
            let quiet = "1g1f 1c1d 9g9f 9c9d 1f1e 6a5b 9f9e 5a4b 4g4f";
            let half = play(&format!("{NEARLY_YAGURA} {first} 7c7d {quiet}"));
            assert_eq!(half.ply("矢倉", BLACK), None, "{first}");
        }
    }

    /// 78 に金の居ない組み方。矢倉が先に成立し、囲いが後から仕上がる
    #[test]
    fn yagura_accepts_a_gold_on_67_without_one_on_78() {
        for (castle, usis) in [
            (
                "土居矢倉",
                "7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 6g6f 5c5d 5g5f 3a3b 6i5h 7c7d 5h6g 1c1d 5i6i \
                 9c9d 4i5h 6a5b 6i7h 4c4d 8h7i",
            ),
            (
                "矢倉早囲い",
                "7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a3b 4i5h 6a5b 5h6g 4c4d 6h7g \
                 2b3a 5i6h 1c1d 8h7i 9c9d 6h7h",
            ),
        ] {
            let played = play(usis);
            assert_eq!(played.ply("矢倉", BLACK), Some(17), "{castle}");
            assert_eq!(played.ply(castle, BLACK), Some(21), "{castle}");
        }
    }

    #[test]
    fn a_rook_swung_from_the_yagura_shape_is_not_yagura() {
        let played = play(&format!("{NEARLY_YAGURA} 2h5h 7c7d 5i6h 1c1d 6h6i"));
        assert_eq!(played.ply("矢倉", BLACK), None);
        assert_eq!(played.ply("中飛車", BLACK), Some(11));
    }

    /// 飛車が 28 に戻って形が揃っても、一度振っていれば言わない
    #[test]
    fn yagura_and_gangi_are_excluded_after_a_ranging_rook() {
        for (name, usis) in [
            (
                "矢倉",
                "7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 5g5f 5c5d 6i7h 3a3b 4i5h 7c7d 5i6i",
            ),
            (
                "雁木戦法",
                "7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 6h6g 7c7d 6i7h 5c5d 4i5h",
            ),
        ] {
            let last = usis.split(' ').count() as u16;
            assert_eq!(play(usis).ply(name, BLACK), Some(last), "{name}");
            let played = play(&format!("2h6h 1c1d 6h2h 9c9d {usis}"));
            assert_eq!(played.ply("四間飛車", BLACK), Some(1), "{name}");
            assert_eq!(played.ply(name, BLACK), None, "{name}");
            assert_eq!(played.strategy(BLACK), Some("四間飛車"), "{name}");
        }
    }

    /// 左の矢倉か雁木を組み終えてから振っても、中飛車のほかは振り飛車と言わない
    #[test]
    fn a_completed_yagura_or_gangi_blocks_ranging_rooks_except_nakabisha() {
        for (castle, ply, shape, swings) in [
            (
                "金矢倉",
                25,
                "7g7f 6g6f 7i6h 6h7g 6i7h 5g5f 4i5h 5h6g 8h7i 7i4f 5i6i 6i7i 7i8h",
                [
                    ("中飛車", "2h5h"),
                    ("四間飛車", "2h6h"),
                    ("三間飛車", "7h7i 2h7h"),
                    ("向かい飛車", "8h9h 7h7i 2h8h"),
                    ("早石田", "7h7i 7f7e 2h7h"),
                ],
            ),
            (
                "オールド雁木",
                19,
                "7g7f 6g6f 7i6h 6h6g 5g5f 3i4h 4h5g 6i7h 4i5h 5i6i",
                [
                    ("中飛車", "5h5i 2h5h"),
                    ("四間飛車", "5h5i 2h6h"),
                    ("三間飛車", "5h5i 7h7i 2h7h"),
                    ("向かい飛車", "5h5i 8h7g 7h7i 2h8h"),
                    ("早石田", "5h5i 7h7i 7f7e 2h7h"),
                ],
            ),
        ] {
            for (name, swing) in swings {
                let usis = format!("{shape} {swing}");
                let last = usis.split(' ').count() as u16 * 2 - 1;
                let played = play_black(&usis);
                assert_eq!(played.ply(castle, BLACK), Some(ply), "{castle} {name}");
                let expected = (name == "中飛車").then_some(last);
                assert_eq!(played.ply(name, BLACK), expected, "{castle} {name}");
            }
        }
    }

    /// 囲いより先に振っていれば、あとから矢倉に組んでも振り飛車のまま
    #[test]
    fn a_ranging_rook_before_the_yagura_castle_is_kept() {
        let played = play_black(
            "2h6h 6h2h 7g7f 6g6f 7i6h 6h7g 6i7h 5g5f 4i5h 5h6g 8h7i 7i4f 5i6i 6i7i 7i8h",
        );
        assert_eq!(played.ply("四間飛車", BLACK), Some(1));
        assert_eq!(played.ply("金矢倉", BLACK), Some(29));
    }

    /// 右矢倉は相振り飛車の囲いなので、振り飛車を止めない。四間飛車と三間飛車はこの手順だと
    /// 25 手目の振りになり、`ply: max 24` を超えるので付かない
    #[test]
    fn a_completed_right_yagura_does_not_block_ranging_rooks() {
        let shape = "3g3f 3i3h 3h3g 4i3h 2h1h 5i4h 4h3i 3i2h 2h3i 3i4i 3h3i 1h2h";
        for (name, swing) in [
            ("中飛車", "2h5h"),
            ("四間飛車", "2h6h"),
            ("三間飛車", "2h7h"),
            ("向かい飛車", "7g7f 8h7g 2h8h"),
        ] {
            let usis = format!("{shape} {swing}");
            let last = usis.split(' ').count() as u16 * 2 - 1;
            let played = play_black(&usis);
            assert_eq!(played.ply("右矢倉", BLACK), Some(15), "{name}");
            let capped = matches!(name, "四間飛車" | "三間飛車");
            assert_eq!(played.ply(name, BLACK), (!capped).then_some(last), "{name}");
        }
    }

    /// 親を待たずに成立する振り飛車の定義にも、同じ囲いがすべて並んでいること。
    /// `excludes:` があると棋譜の無い局面では判定できなくなるので、7 万局で囲いの後に一度も
    /// 出ていない ノーマル三間飛車・菅井流三間飛車・楠本式石田流・穴角向かい飛車 には付けない
    #[test]
    fn ranging_rooks_exclude_every_left_yagura_and_gangi() {
        let castles: Vec<&str> = (catalogs().castles.catalog.entries.iter())
            .map(EntryIR::name)
            .filter(|name| name.contains("矢倉") || name.contains("雁木"))
            .filter(|name| *name != "右矢倉")
            .collect();
        assert_eq!(castles.len(), 26);
        for name in [
            "四間飛車",
            "三間飛車",
            "向かい飛車",
            "ウソ矢倉",
            "石田流",
            "石田流本組み",
            "早石田",
            "ダイレクト向かい飛車",
            "高田流左玉",
            "陽動振り飛車",
            "角交換振り飛車",
        ] {
            let excluded: Vec<&str> = (formation(CatalogKind::Strategy, name).excludes.iter())
                .filter(|r| r.kind == CatalogKind::Castle)
                .map(|r| r.target.as_str())
                .collect();
            assert_eq!(excluded, castles, "{name}");
        }
        for name in ["中飛車", "矢倉中飛車"] {
            let excludes = &formation(CatalogKind::Strategy, name).excludes;
            assert!(excludes.is_empty(), "{name}");
        }
    }

    /// 居玉のままでもよいが、2 枚目の金は左に、玉は右へ囲わないこと
    #[test]
    fn gangi_needs_the_second_gold_and_no_king_on_the_right() {
        let shape = "7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 6h6g 7c7d 6i7h 5c5d";
        assert_eq!(
            play(&format!("{shape} 4i5h")).ply("雁木戦法", BLACK),
            Some(11)
        );
        for rest in [
            "1g1f 1c1d 9g9f 9c9d 1f1e 6a5b 9f9e 5a4b 4g4f 4c4d 2g2f",
            "5i4h 1c1d 4i5h 9c9d 2g2f",
        ] {
            let played = play(&format!("{shape} {rest}"));
            assert_eq!(played.ply("雁木戦法", BLACK), None, "{rest}");
        }
    }

    #[test]
    fn a_first_move_motif_does_not_hide_the_opening() {
        let played = play("2h7h");
        assert_eq!(played.ply("初手▲7八飛戦法", BLACK), Some(1));
        assert_eq!(played.strategy(BLACK), Some("三間飛車"));
    }

    #[test]
    fn an_earlier_motif_loses_to_a_later_opening() {
        let played = play("7i6h 3c3d 4g4f 8c8d 2h4h");
        assert_eq!(played.ply("嬉野流", BLACK), Some(1));
        assert_eq!(played.ply("右四間飛車", BLACK), Some(5));
        assert_eq!(played.strategy(BLACK), Some("右四間飛車"));
    }

    #[test]
    fn a_motif_is_the_main_tag_when_alone() {
        let played = play("7g7f 3c3d 3i4h 4c4d 4g4f 4a3b 4h4g 8b4b 4g5f");
        assert_eq!(
            played.main(CatalogKind::Strategy, BLACK),
            Some(("腰掛け銀", 9))
        );
    }

    #[test]
    fn hidari_mino_needs_the_king_on_the_left() {
        let played = play("4i5h 3c3d 5i4i 4a3b 7i7h");
        assert_eq!(played.ply("左美濃", BLACK), None);
    }

    /// 相横歩取りの前提は、相手の横歩取り
    #[test]
    fn ai_yokofudori_follows_the_opponents_capture() {
        let played = play(
            "2g2f 3c3d 7g7f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d \
             2b8h+ 7i8h 8f7f",
        );
        assert_eq!(played.strategy(BLACK), Some("横歩取り"));
        assert_eq!(played.strategy(WHITE), Some("相横歩取り"));
        assert_eq!(played.ply("横歩取り", WHITE), Some(16));
        assert_eq!(played.ply("相横歩取り", BLACK), None);
    }

    /// 仕掛けた側だけでなく、横歩を取られた側も横歩取り。受け側は次の手で成立する
    #[test]
    fn yokofudori_covers_both_sides_of_the_capture() {
        const TAKEN: &str = "2g2f 3c3d 7g7f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f \
             8g8f 8b8f 2d3d";
        assert_eq!(play(TAKEN).ply("横歩取り", WHITE), None);
        for (reply, name) in [
            ("2b3c", "△3三角型空中戦法"),
            ("2b8h+ 7i8h", "横歩取り"),
            ("5a5b", "横歩取り"),
        ] {
            let played = play(&format!("{TAKEN} {reply}"));
            assert_eq!(played.ply("横歩取り", BLACK), Some(15), "{reply}");
            assert_eq!(played.ply("横歩取り", WHITE), Some(16), "{reply}");
            assert_eq!(played.strategy(WHITE), Some(name), "{reply}");
        }
    }

    #[test]
    fn yokofudori_covers_the_sente_defender() {
        let played = play(
            "2g2f 3c3d 7g7f 4a3b 6i7h 8c8d 2f2e 8d8e 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f P*8g \
             8f7f 8h2b+",
        );
        assert_eq!(played.ply("横歩取り", WHITE), Some(16));
        assert_eq!(played.ply("横歩取り", BLACK), Some(17));
    }

    /// 青野流と勇気流は仕掛けた側だけのもの
    #[test]
    fn yokofudori_defender_is_not_aono_or_yuki() {
        for (king, name) in [("5i5h", "青野流"), ("5i6h", "勇気流")] {
            let played = play(&format!(
                "7g7f 8c8d 2g2f 3c3d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d \
                 2b3c {king}"
            ));
            assert_eq!(played.ply(name, BLACK), Some(17));
            assert_eq!(played.ply(name, WHITE), None);
            assert_eq!(played.ply("横歩取り", WHITE), Some(16));
        }
    }

    /// 横歩を取っていない形。後のほうは、後手の飛車が歩の無い 76 へ回っただけ
    #[test]
    fn yokofudori_stays_out_of_games_without_the_capture() {
        for usis in [
            "2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d P*2c 2d2f 8e8f 8g8f 8b8f P*8g 8f8b",
            "7g7f 3c3d 2g2f 4a3b 2f2e 2b3c 8h3c+ 3b3c 7i8h 3a2b",
            "7g7f 3c3d 7f7e 5a4b 2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f \
             P*8g 8f7f 8h2b+ 3a2b",
        ] {
            let played = play(usis);
            for side in [BLACK, WHITE] {
                assert_eq!(played.ply("横歩取り", side), None, "{usis}");
            }
        }
    }

    #[test]
    fn an_illegal_move_stops_the_game() {
        let engine = &catalogs().engine;
        let mut usis = Vec::new();
        for usi in ["7g7f", "3c3d", "8i7h", "2h7h"] {
            usis.extend_from_slice(usi.as_bytes());
            usis.push(0);
        }
        let scan = engine.scan_game(&usis, ScanOptions::default());
        assert_eq!(scan.legal_plies, 2);
        assert!(scan.strategies.events.is_empty());
    }
}

/// `finish:` を付けた定義。形が揃っても、決まった手で組み上がったときだけ成立する
mod finishes {
    use super::*;

    #[test]
    fn kata_mino_fires_when_the_silver_or_the_king_arrives() {
        for usis in ["2h6h 5i4h 4h3h 3h2h 3i3h", "2h6h 5i4h 3i3h 4h3i 3i2h"] {
            assert_eq!(play_black(usis).ply("片美濃囲い", BLACK), Some(9), "{usis}");
        }
    }

    /// 58 の金が離れると片美濃囲いの形に戻るが、組んだのではなく崩れた、または進んだ形
    #[test]
    fn kata_mino_does_not_fire_when_the_gold_leaves_mino() {
        let mino = "2h6h 5i4h 4h3h 6i5h 3h2h 3i3h";
        for (rest, castle) in [("5h5i", "美濃囲い"), ("4g4f 5h4g", "高美濃囲い")] {
            let played = play_black(&format!("{mino} {rest}"));
            assert_eq!(played.ply("美濃囲い", BLACK), Some(11), "{rest}");
            assert_eq!(played.ply("片美濃囲い", BLACK), None, "{rest}");
            assert_eq!(played.castle(BLACK), Some(castle), "{rest}");
        }
    }

    /// 後手は 34歩・44歩・33角 の形にして、あとは飛車を往復させる
    #[test]
    fn left_silver_kyusen_starts_with_the_pawn_push() {
        let shape = "7g7f 3c3d 5i6h 4c4d 6h7h 2b3c 3i4h 8b7b 7i6h 7b8b 5g5f 8b7b 6h5g 7b8b";
        let push = play(&format!("{shape} 5g4f 8b7b 3g3f 7b8b 3f3e"));
        assert_eq!(push.ply("▲4六銀左急戦", BLACK), Some(19));
        let silver = play(&format!("{shape} 3g3f 8b7b 3f3e 7b8b 5g4f"));
        assert_eq!(silver.ply("▲4六銀左急戦", BLACK), None);
    }

    #[test]
    fn mukai_bisha_is_a_swing_along_the_rank() {
        for (usis, ply) in [
            ("7g7f 8h7g 2h8h", Some(5)),
            ("7g7f 8h7g 2h6h 6h8h", Some(7)),
            ("7g7f 8h7g 2h7h 7h8h", Some(7)),
            ("7g7f 8h7g 2h5h 5h8h", Some(7)),
            // 98 から戻った飛車は振ったのではない
            ("7g7f 8h7g 2h9h 9h8h", None),
        ] {
            assert_eq!(play_black(usis).ply("向かい飛車", BLACK), ply, "{usis}");
        }
    }
}
