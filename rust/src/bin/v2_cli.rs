//! v2 カタログの道具 (docs/dsl-v2.md §7.3 と §8 の Phase 3)。
//!
//! ```text
//! v2_cli migrate  --kind castle|strategy <v1.txt>      v1 を v2 の本文にして標準出力へ
//! v2_cli fmt      <v2.txt>                             正規の本文にして標準出力へ
//! v2_cli validate [カタログの指定]                     誤りがあれば 1 で終わる
//! v2_cli audit    [カタログの指定] [--threads N] [--top N] [--dump 出力]
//!                 [--baseline 比べる相手.tsv]... <棋譜.usi>...
//! ```
//!
//! カタログの指定は `--castles <v2.txt>` と `--strategies <v2.txt>`。省けば data/ の v2。
//!
//! 棋譜は 1 行 1 局で、USI を空白で区切ったもの。平手から始まる前提で、不正な手に当たれば
//! 走査器がその手前で打ち切る。
//!
//! # `--dump` と `--baseline` の形
//!
//! 1 行 1 局。`先手の戦法 \t 後手の戦法 \t 先手の囲い \t 後手の囲い` で、欄の中は
//! `名前@手数` を `,` でつないだもの。先頭が代表の札。棋譜と同じ順に並べ、`--baseline` は
//! 棋譜のファイルと同じ数だけ渡す。別の走査器 (v1) の結果をこの形で書けば、並べて比べられる。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::ExitCode;

use tsshogi_detect_scan::board::{BLACK, WHITE};
use tsshogi_detect_scan::scan::MOVE_BYTES;
use tsshogi_detect_scan::v2::{
    CatalogIR, CatalogKind, CatalogScan, Code, Diagnostic, EntryIR, GameScan, LinkedEngine,
    ParsedCatalog, ScanOptions, V1Options, compile_v2_catalog, format_v2_catalog_with_comments,
    parse_v1_to_ir, parse_v2_catalog, validate_linked,
};

const CASTLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/castles.v2.txt");
const STRATEGIES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/strategies.v2.txt");

/// 居飛車の代表。振り飛車と同じ陣営に出ていれば、どちらかが誤検出
const STATIC_ROOK: [&str; 2] = ["矢倉", "雁木戦法"];
const RANGING_ROOK: [&str; 4] = ["中飛車", "四間飛車", "三間飛車", "向かい飛車"];

const USAGE: &str = "usage:
  v2_cli migrate --kind castle|strategy <v1.txt>
  v2_cli fmt <v2.txt>
  v2_cli validate [--castles FILE] [--strategies FILE]
  v2_cli audit [--castles FILE] [--strategies FILE] [--threads N] [--top N]
               [--dump OUT.tsv] [--baseline BASE.tsv]... <games.usi>...";

type Outcome<T> = Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let outcome = Args::parse(rest).and_then(|args| match command.as_str() {
        "migrate" => migrate(&args),
        "fmt" => fmt(&args),
        "validate" => validate(&args),
        "audit" => audit(&args),
        _ => Err(format!("unknown command \"{command}\"\n{USAGE}")),
    });
    match outcome {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

struct Args {
    files: Vec<String>,
    kind: Option<CatalogKind>,
    castles: String,
    strategies: String,
    threads: usize,
    top: usize,
    dump: Option<String>,
    baselines: Vec<String>,
}

impl Args {
    fn parse(args: &[String]) -> Outcome<Args> {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let mut out = Args {
            files: Vec::new(),
            kind: None,
            castles: CASTLES.to_string(),
            strategies: STRATEGIES.to_string(),
            threads: cores.div_ceil(2),
            top: 20,
            dump: None,
            baselines: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{arg} needs a value"))
            };
            match arg.as_str() {
                "--kind" => {
                    let kind = value()?;
                    out.kind = Some(
                        CatalogKind::parse(&kind)
                            .ok_or_else(|| format!("--kind: unknown catalog \"{kind}\""))?,
                    );
                }
                "--castles" => out.castles = value()?,
                "--strategies" => out.strategies = value()?,
                "--threads" => out.threads = count(arg, &value()?)?.max(1),
                "--top" => out.top = count(arg, &value()?)?,
                "--dump" => out.dump = Some(value()?),
                "--baseline" => out.baselines.push(value()?),
                _ if arg.starts_with("--") => return Err(format!("unknown option {arg}\n{USAGE}")),
                _ => out.files.push(arg.clone()),
            }
        }
        Ok(out)
    }

    fn only_file(&self) -> Outcome<&str> {
        match self.files.as_slice() {
            [file] => Ok(file),
            _ => Err(format!("expected exactly one file\n{USAGE}")),
        }
    }
}

fn count(option: &str, text: &str) -> Outcome<usize> {
    text.parse()
        .map_err(|_| format!("{option}: \"{text}\" is not a number"))
}

fn read(path: &str) -> Outcome<String> {
    std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

fn listing(path: &str, found: &[Diagnostic]) -> String {
    let lines: Vec<String> = found.iter().map(|d| format!("{path}: {d}")).collect();
    lines.join("\n")
}

fn migrate(args: &Args) -> Outcome<ExitCode> {
    let path = args.only_file()?;
    let kind = args.kind.ok_or("migrate needs --kind castle|strategy")?;
    let import = parse_v1_to_ir(&read(path)?, kind, V1Options::default())
        .map_err(|found| listing(path, &found))?;
    let text = format_v2_catalog_with_comments(&import.catalog, &import.header_comments)
        .map_err(|error| format!("{path}: {error}"))?;
    print!("{text}");

    let mut kinds: BTreeMap<_, usize> = BTreeMap::new();
    for advisory in &import.advisories {
        *kinds.entry(advisory.kind).or_default() += 1;
        eprintln!(
            "{path}:{}: {} [{}]: {}",
            advisory.line,
            advisory.kind.as_str(),
            advisory.definition,
            advisory.message
        );
    }
    eprintln!(
        "{} entries, {} advisories",
        import.catalog.entries.len(),
        import.advisories.len()
    );
    for (kind, count) in kinds {
        eprintln!("  {:<26} {count}", kind.as_str());
    }
    Ok(ExitCode::SUCCESS)
}

fn fmt(args: &Args) -> Outcome<ExitCode> {
    let path = args.only_file()?;
    let parsed = parse_v2_catalog(&read(path)?).map_err(|found| listing(path, &found))?;
    print!("{}", canonical(path, &parsed)?);
    Ok(ExitCode::SUCCESS)
}

fn canonical(path: &str, parsed: &ParsedCatalog) -> Outcome<String> {
    format_v2_catalog_with_comments(&parsed.catalog, &parsed.header_comments)
        .map_err(|error| format!("{path}: {error}"))
}

fn validate(args: &Args) -> Outcome<ExitCode> {
    let mut found = Vec::new();
    let mut parsed = Vec::new();
    let mut fixable = false;
    for path in [&args.castles, &args.strategies] {
        let text = read(path)?;
        match compile_v2_catalog(&text) {
            Ok(catalog) => {
                if canonical(path, &catalog)? != text {
                    println!("{path}: not canonical (rewrite it with \"v2_cli fmt\")");
                    fixable = true;
                }
                found.extend(catalog.warnings.iter().map(|d| (path, d.clone())));
                parsed.push(catalog);
            }
            Err(all) => found.extend(all.into_iter().map(|d| (path, d))),
        }
    }
    if let [castles, strategies] = parsed.as_slice() {
        // 片方ずつの検証で出たものは、つないだ検証でも出る
        let linked = validate_linked(
            &castles.catalog,
            &strategies.catalog,
            Some((&castles.spans, &strategies.spans)),
        );
        for d in linked {
            let path = match d.catalog {
                Some(CatalogKind::Castle) => &args.castles,
                _ => &args.strategies,
            };
            if !found.iter().any(|known| known.1 == d) {
                found.push((path, d));
            }
        }
        println!(
            "{} castles, {} strategies",
            castles.catalog.entries.len(),
            strategies.catalog.entries.len()
        );
    }
    for (path, d) in &found {
        println!("{path}: {d}");
    }
    let mut codes: BTreeMap<Code, usize> = BTreeMap::new();
    for (_, d) in &found {
        *codes.entry(d.code).or_default() += 1;
    }
    let errors = found.iter().filter(|(_, d)| d.is_error()).count();
    println!("{errors} errors, {} warnings", found.len() - errors);
    for (code, count) in codes {
        println!("  {} {count}", code.as_str());
    }
    Ok(ExitCode::from(u8::from(errors > 0 || fixable)))
}

/// 1 局の、`[戦法, 囲い]` ごと・`[先手, 後手]` ごとの `(名前, 手数)`。先頭が代表の札
type Tags<'a> = [[Vec<(&'a str, u32)>; 2]; 2];

fn tags<'a>(engine: &'a LinkedEngine, scan: &GameScan) -> Tags<'a> {
    let definitions = engine.definitions();
    let of = |kind, found: &CatalogScan| {
        [BLACK, WHITE].map(|side| {
            let mut events = engine.ranking(kind).rank_main_tags(&found.events, side);
            let superseded: Vec<_> = found
                .events
                .iter()
                .filter(|event| event.side == side && !events.contains(event))
                .copied()
                .collect();
            events.extend(superseded);
            events
                .iter()
                .map(|event| {
                    let definition = &definitions[event.def_id as usize];
                    (definition.name.as_str(), u32::from(event.ply))
                })
                .collect()
        })
    };
    [
        of(CatalogKind::Strategy, &scan.strategies),
        of(CatalogKind::Castle, &scan.castles),
    ]
}

fn write_tags(out: &mut String, tags: &Tags<'_>) {
    for (i, hits) in tags.iter().flatten().enumerate() {
        if i > 0 {
            out.push('\t');
        }
        for (k, (name, ply)) in hits.iter().enumerate() {
            let comma = if k > 0 { "," } else { "" };
            let _ = write!(out, "{comma}{name}@{ply}");
        }
    }
    out.push('\n');
}

fn read_tags(line: &str) -> Option<Tags<'_>> {
    let mut fields = line.split('\t').map(|field| {
        let hits = field.split(',').filter(|hit| !hit.is_empty());
        hits.map(|hit| {
            let (name, ply) = hit.rsplit_once('@')?;
            Some((name, ply.parse().ok()?))
        })
        .collect::<Option<Vec<_>>>()
    });
    let mut next = || fields.next().flatten();
    let tags = [[next()?, next()?], [next()?, next()?]];
    fields.next().is_none().then_some(tags)
}

/// 1 つの束の集計。`[戦法, 囲い]`
#[derive(Clone, Debug, Default)]
struct Tally {
    games: usize,
    hits: [BTreeMap<String, usize>; 2],
    mains: [BTreeMap<String, usize>; 2],
    /// 代表の札の無い陣営
    untagged: [usize; 2],
    /// 両方の陣営とも戦法の札が無い局
    untagged_games: usize,
    /// STATIC_ROOK の順の、成立した陣営と、そのうち RANGING_ROOK も成立した陣営
    overlap: [(usize, usize); STATIC_ROOK.len()],
}

impl Tally {
    fn add(&mut self, tags: &Tags<'_>) {
        self.games += 1;
        self.untagged_games += usize::from(tags[0].iter().all(Vec::is_empty));
        for (i, sides) in tags.iter().enumerate() {
            for hits in sides {
                match hits.first() {
                    Some((name, _)) => bump(&mut self.mains[i], name, 1),
                    None => self.untagged[i] += 1,
                }
                for (name, _) in hits {
                    bump(&mut self.hits[i], name, 1);
                }
            }
        }
        for hits in &tags[0] {
            let has = |name: &str| hits.iter().any(|hit| hit.0 == name);
            let ranging = RANGING_ROOK.into_iter().any(has);
            for (slot, name) in self.overlap.iter_mut().zip(STATIC_ROOK) {
                if has(name) {
                    slot.0 += 1;
                    slot.1 += usize::from(ranging);
                }
            }
        }
    }

    fn merge(&mut self, other: &Tally) {
        self.games += other.games;
        self.untagged_games += other.untagged_games;
        for i in 0..2 {
            self.untagged[i] += other.untagged[i];
            for (name, count) in &other.hits[i] {
                bump(&mut self.hits[i], name, *count);
            }
            for (name, count) in &other.mains[i] {
                bump(&mut self.mains[i], name, *count);
            }
        }
        for (slot, more) in self.overlap.iter_mut().zip(other.overlap) {
            slot.0 += more.0;
            slot.1 += more.1;
        }
    }
}

fn bump(counts: &mut BTreeMap<String, usize>, name: &str, by: usize) {
    match counts.get_mut(name) {
        Some(count) => *count += by,
        None => {
            counts.insert(name.to_string(), by);
        }
    }
}

fn encode(line: &str) -> Vec<u8> {
    line.split_whitespace()
        .flat_map(|usi| {
            let mut chunk = [0u8; MOVE_BYTES];
            for (slot, byte) in chunk.iter_mut().zip(usi.bytes()) {
                *slot = byte;
            }
            chunk
        })
        .collect()
}

/// 束を `threads` 本に分けて回し、集計と `--dump` の本文を返す
fn scan(engine: &LinkedEngine, games: &[&str], threads: usize) -> Outcome<(Tally, String)> {
    let chunk = games.len().div_ceil(threads).max(1);
    let parts = std::thread::scope(|scope| {
        let workers: Vec<_> = games
            .chunks(chunk)
            .map(|games| {
                scope.spawn(move || {
                    let mut tally = Tally::default();
                    let mut dump = String::new();
                    for game in games {
                        let scan = engine.scan_game(&encode(game), ScanOptions::default());
                        let tags = tags(engine, &scan);
                        tally.add(&tags);
                        write_tags(&mut dump, &tags);
                    }
                    (tally, dump)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join())
            .collect::<Result<Vec<_>, _>>()
    })
    .map_err(|_| "a worker thread failed".to_string())?;
    let mut tally = Tally::default();
    let mut dump = String::new();
    for (part, text) in parts {
        tally.merge(&part);
        dump.push_str(&text);
    }
    Ok((tally, dump))
}

fn baseline(path: &str, games: usize) -> Outcome<Tally> {
    let text = read(path)?;
    let mut tally = Tally::default();
    for (i, line) in text.lines().enumerate() {
        let tags = read_tags(line).ok_or_else(|| format!("{path}:{}: malformed line", i + 1))?;
        tally.add(&tags);
    }
    if tally.games != games {
        return Err(format!("{path}: {} games, expected {games}", tally.games));
    }
    Ok(tally)
}

fn audit(args: &Args) -> Outcome<ExitCode> {
    if args.files.is_empty() {
        return Err(format!("audit needs at least one game file\n{USAGE}"));
    }
    if !args.baselines.is_empty() && args.baselines.len() != args.files.len() {
        return Err("audit needs one --baseline per game file".to_string());
    }
    let [castles, strategies] = [&args.castles, &args.strategies].map(|path| {
        compile_v2_catalog(&read(path)?)
            .map(|parsed| parsed.catalog)
            .map_err(|found| listing(path, &found))
    });
    let (castles, strategies) = (castles?, strategies?);
    let engine = LinkedEngine::compile(&castles, &strategies)
        .map_err(|found| listing("linked catalogs", &found))?;

    let mut total = Tally::default();
    let mut total_base = Tally::default();
    let mut dumps = String::new();
    for (i, path) in args.files.iter().enumerate() {
        let text = read(path)?;
        let games: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        let (tally, dump) = scan(&engine, &games, args.threads)?;
        dumps.push_str(&dump);
        let base = match args.baselines.get(i) {
            Some(base) => Some(baseline(base, tally.games)?),
            None => None,
        };
        summary(path, &tally, base.as_ref(), args.top);
        total.merge(&tally);
        if let Some(base) = base {
            total_base.merge(&base);
        }
    }
    let base = (!args.baselines.is_empty()).then_some(&total_base);
    if args.files.len() > 1 {
        summary("all files", &total, base, args.top);
    }
    definitions([&strategies, &castles], &total, base);
    if let Some(path) = &args.dump {
        std::fs::write(path, dumps).map_err(|error| format!("{path}: {error}"))?;
    }
    Ok(ExitCode::SUCCESS)
}

fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "-".to_string();
    }
    format!("{:.2}%", 100.0 * part as f64 / whole as f64)
}

/// `今の値` か `今の値 (比べる相手の値)`
fn versus(now: String, base: Option<String>) -> String {
    base.map_or_else(|| now.clone(), |base| format!("{now} (baseline {base})"))
}

fn summary(label: &str, tally: &Tally, base: Option<&Tally>, top: usize) {
    let share = |part: usize, whole: usize| format!("{part}/{whole} {}", percent(part, whole));
    let line = |name: &str, value: &dyn Fn(&Tally) -> String| {
        println!("  {name}: {}", versus(value(tally), base.map(value)));
    };
    println!("== {label}: {} games", tally.games);
    line("sides without a strategy", &|t| {
        share(t.untagged[0], t.games * 2)
    });
    line("games without a strategy", &|t| {
        share(t.untagged_games, t.games)
    });
    line("sides without a castle", &|t| {
        share(t.untagged[1], t.games * 2)
    });
    for (i, name) in STATIC_ROOK.into_iter().enumerate() {
        line(&format!("{name} x ranging rook"), &|t| {
            share(t.overlap[i].1, t.overlap[i].0)
        });
    }
    for (i, kind) in ["strategy", "castle"].into_iter().enumerate() {
        println!("  -- main {kind} tags");
        let mut mains: Vec<_> = tally.mains[i].iter().collect();
        mains.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (rank, (name, &count)) in mains.into_iter().take(top).enumerate() {
            let of = |t: &Tally, count| format!("{count} {}", percent(count, t.games * 2));
            let base = base.map(|t| of(t, t.mains[i].get(name).copied().unwrap_or(0)));
            println!(
                "  {:>3}. {name} {}",
                rank + 1,
                versus(of(tally, count), base)
            );
        }
    }
}

/// 定義ごとの成立と代表の札の数。一度も成立しなかったものは W006 として並べる
fn definitions(catalogs: [&CatalogIR; 2], tally: &Tally, base: Option<&Tally>) {
    let mut silent = Vec::new();
    for (i, catalog) in catalogs.into_iter().enumerate() {
        println!("== {} hits / main tags", catalog.kind.as_str());
        for formation in catalog.entries.iter().filter_map(EntryIR::formation) {
            let name = &formation.name;
            let get = |counts: &BTreeMap<String, usize>| counts.get(name).copied().unwrap_or(0);
            let of = |t: &Tally| format!("{} / {}", get(&t.hits[i]), get(&t.mains[i]));
            println!("  {name}: {}", versus(of(tally), base.map(of)));
            if get(&tally.hits[i]) == 0 {
                silent.push(name);
            }
        }
    }
    println!("== {} definitions without hits", silent.len());
    for name in silent {
        println!("  warning W006 [{name}]: no hits in these games");
    }
}
