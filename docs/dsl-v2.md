# `shogi-formation` DSL v2 Specification

**Status:** Finalized Design Specification (Ready for Implementation)  
**Scope:** `shogi-formation` (Rust core, WASM, TS, Python bindings, `.txt` catalogs), `mito-definitions` (D1/Prisma, visual editor, API, R2 snapshots), `mito-context` (Python consumers & `progress.py`)  
**Schema Version:** `2` (`dsl_version: 2`, `ir_schema_version: 2`)

---

## 1. Executive Summary & Arbitration Decisions

Following the 3-way DSL cross-review (Neon + Opus + Astra) and direct codebase inspection of `shogi-formation`, `mito-definitions`, and `mito-context`, all agreed items are locked in and the 5 divergent design points are arbitrated decisively below.

### 1.1 Arbitration Matrix

| # | Topic | Decision | Key Codebase Evidence & Rationale |
|---|---|---|---|
| **1** | **Board Surface Syntax** | **Canonical 9×9 grid ONLY** for board shapes; **grid omission** allowed when a definition has zero per-square constraints (e.g. `居玉`, pure region/history definitions); **NO sparse `at:` notation**. | `mito-definitions` has **no raw DSL textarea** (`definition-tab.tsx:5`: *"生の DSL は出さない"*); all editing is visual via `DefinitionBoard` (9×9). Median non-dot cells is 7 (`castles.txt` avg 6.8, `strategies.txt` avg 7.7). Supporting sparse `at:` creates a dual-format round-trip hazard on visual edit and destroys spatial legibility in Git diffs. Omitting the grid for zero-square definitions eliminates the 81-dot hack (`居玉`) while rejecting accidental all-dot grids as a validator error. |
| **2** | **D1 Storage & Editor Round-Trip** | **Dual-Layer Canonical Architecture**: D1 keeps `dsl` (populated with deterministic canonical v2 text for new/v2 rows; **legacy v1 rows stay immutable** with `dslVersion = 1`) + adds `irJson` (compiled Canonical IR v2). The visual editor edits typed **`DefinitionIR`** in memory and emits canonical v2 text via `formatV2(ir)`, **deleting** `grid-text.ts`, `header-text.ts`, and `header-requirement.ts`. | `prisma/schema.prisma` stores historical `FormationDefinitionRevision` rows as v1 text, and `prisma.ts` deduplicates revisions by exact `dsl` equality. Both `castles.txt` and `strategies.txt` have **0 inline comments** (`inline_comments = 0`), and the web editor has no raw textarea. Making `formatV2(ir)` a deterministic bijection with `parseV2(text)` preserves exact-match revision dedup and Git readability, preserves immutable v1 history via a read-only `parseV1ToIR()` adapter, ships compiled IR JSON directly in R2 snapshots, and deletes ~515 lines of fragile regex span surgery. |
| **3** | **Rook-Side / Region Syntax** | **Single unified `where:` surface header** compiling to ONE `InRegion` IR node (`SquareBitset` `u128`), always in **definition (Sente/self) perspective**. Drop `side:`, `opponent_style:`, `either`, and `board:`. | `strategies.txt` has 117 `ibisha`, 77 `furibisha`, 47 no-op `either`, and 0 `opponent_style`. `where: R in files 1..4` (self static), `where: R in files 5..9` (self ranging), `where: r in files 6..9` (opp static), `where: r in files 1..5` (opp ranging), `where: R in files 5..8 rank 8` (`角交換振り飛車`), and `where: B in board` (`board: B`) all express the exact same primitive with zero perspective ambiguity, explicit promotion control (`R` vs `[R +R]`), and flat `key: value` consistency. `ConditionKeys` UI (`居`/`振` buttons) maps cleanly onto these canonical `where:` predicates in `DefinitionIR`. |
| **4** | **`role:` Enum & `selectMainTag()`** | **Minimal closed enums**: `strategy` → `opening \| motif` (default `opening`); `castle` → `complete \| transitional \| fallback` (default `complete`). Separate chronological `events` stream from representative `selectMainTag()` ranked by **transitive `refines` supersession → `role` rank → `refines` depth → earliest `ply` → canonical `id`**. | Specificity (e.g., `藤井システム` over `四間飛車`, `青野流` over `横歩取り`) is already modeled structurally by `refines:`, avoiding subjective `opening` vs `variation` vs `plan` vs `novelty` taxonomy wars. `motif` cleanly prevents move-order quirks (`初手▲7八飛戦法`, `5手爆弾`) and cross-cutting themes (`対振り持久戦`, `腰掛け銀`) from hijacking the headline opening. `complete > transitional > fallback` cleanly ranks `舟囲い`/`カニ囲い` and `居玉` without `priority:` or `strictnessOf()`. |
| **5** | **Pattern Reuse** | **Support `variant:` blocks in v2.0** (disjunctive multi-shape definitions under one `name`/`id`). **Defer `fragment:`/`include:` and `extends:`** to v2.1+ (use `requires:` for cross-formation composition). | Real shogi formations (`矢倉`, `角換わり腰掛け銀`, `向かい飛車`, `エルモ囲い`) have 2–3 distinct valid shapes that cause cross-term false positives if merged into one grid and break `FormationMention` / unique-name DB constraints if split into fake names. Rust `Catalog` already maps multiple plans to one `nameId` (`rust/src/defs.rs`), and the visual editor adds only a simple variant tab bar. By contrast, `fragment:` breaks on real parent-child contradictions (`片美濃囲い` `5八=[!GS]` vs `美濃囲い` `5八=G`), introduces cross-row mutation hazards in D1, and complicates visual board editing. |

---

## 2. Phase 0: Immediate Pre-v2 Bug Fixes (Locked In)

These bugs must be patched on v1 immediately before v2 rollout (all fixes are backwards-compatible bug fixes):

1. **`unmoved:` / history bypass in `scan.ts` & `rust/src/defs.rs`**
   - **Bug:** In `shogi-formation/src/scan.ts` (`emitAt` → `detectDefinitions`) and `shogi-formation/rust/src/defs.rs` (`Def::in_p1`), definitions with history requirements (`unmoved:`, `visited:`, `igyoku:`) but no `ply`/`no_drop`/`finish`/`bishop_exchange` constraints are evaluated in Pass 1 using `Approx` (`positionOnlyHistory`) instead of real `MoveHistory`, allowing false matches after a piece moves away and returns.
   - **Fix:** Add `!hasHistoryRequirement(definition)` in `detectDefinitions` (`src/match.ts`) and `!self.has_history()` in `Def::in_p1()` (`rust/src/defs.rs`). Add regression tests proving a piece that moves off its square and moves back does NOT match `unmoved:`.

2. **Python import crash in `mito-definitions/src/shogi/formations/json.ts`**
   - **Bug:** `isTsOnly()` omits `opponentNotOf`, `opponentHandPiece`, and `kingNotIgyoku`, causing Python `castle.py`/`strategy.py` to crash when importing definitions containing those `PlacementKind`s.
   - **Fix:** Add `t.placements.some((c) => c.kind === 'opponentNotOf' || c.kind === 'opponentHandPiece' || c.kind === 'kingNotIgyoku')` to `isTsOnly()` until Python switches to the Rust core engine.

3. **Dead / broken definitions in `data/castles.txt` & `data/strategies.txt`**
   - `陽動振り飛車`: `. R R R R . . . .` requires 4 simultaneous own Rooks (impossible). Fix to `?R ?R ?R ?R` (v1) → `where: R in files 5..8 rank 8` + `path:` (v2).
   - `戸辺流4→3戦法`: `ply: 10` with `parent: 3→4→3戦法` (`ply: 12`) makes it unsatisfiable under parent gating. Fix ply/prerequisite alignment.
   - `石田流本組み` (1,005/1,005 dropped) & `角換わり右玉` (146/146 dropped): fix parent mismatch (and permanently resolved in v2 by separating `belongs_to`, `requires`, and `refines`).
   - `新型雁木`: `parent: ツノ銀雁木` is a dangling reference. Fix parent name.
   - 23 tautological hirate `visited:` entries (e.g., `visited: R 2 8` in `四間飛車` and `陽動振り飛車`): remove (and catch automatically with v2 validator `W001`).

---

## 3. DSL v2 Surface Syntax & Formal Grammar

### 3.1 Design Principles

1. **Uniform Sente (Self) Perspective Everywhere:** All coordinates (`file 1..9` right-to-left, `rank 1..9` top-to-bottom), regions (`files a..b`), paths, and finish moves are written from **self's (Black / Sente) perspective**. When evaluating White (Gote), the engine rotates every square 180° (`(file, rank) -> (10 - file, 10 - rank)`) and flips piece colors.
2. **Uniform Case = Perspective Everywhere:**
   - **Uppercase** (`P L N S G B R K +P +L +N +S +B +R`) = **self's piece**.
   - **Lowercase** (`p l n s g b r k +p +l +n +s +b +r`) = **opponent's piece**.
   - Exception explicitly noted: in `finish: ... x <capture>`, the captured piece is always the opponent's piece; v2 accepts **uppercase piece type names** (`x P`, `x [BR]`, `x [!P]`, `x *`, `x _`) as piece-kind matchers (and normalizes lowercase identically to uppercase for capture kind, emitting uppercase in canonical format).
3. **Strict Header Cardinality:** Scalar headers may appear **at most once** per scope; duplicates are a compile error (never silent overwrite). Repeatable headers accumulate in written order.
4. **No Implicit Side Effects:** `igyoku: true` does NOT imply `evaluate: game_end`. `refines:` does NOT imply `requires:`. `belongs_to:` does NOT imply `requires:` or `refines:`.
5. **Canonical Bijection:** Every valid v2 IR formats to a single deterministic canonical v2 text representation (`formatV2`), and `parseV2(formatV2(ir)) == ir`.

### 3.2 File Structure & Comments

- Line comments start with `#` or `//` and extend to end of line. (Canonical `.txt` preserves file-level header comments; author notes intended to persist through the visual editor and D1 MUST use the structured `note:` header.)
- A v2 file starts with a file-level preamble before the first `=== name:` section:
  ```text
  version: 2
  kind: strategy    # or: castle
  ```
- Single-definition strings stored in D1 (`FormationDefinition.dsl`) carry `version: 2` as their first line (or `kind` comes from the DB column; `parseV2Single(text, kind)` accepts optional `version: 2` header and requires `version: 2` when writing canonical v2 D1 strings so v1 and v2 strings are self-identifying even outside DB metadata!).

### 3.3 Section Types: Groups vs Formations

#### A. Pure Taxonomy Group (`group: true`)
Replaces v1 `category: true`. Groups exist solely to organize the UI taxonomy DAG (`belongs_to:`). They NEVER emit detections, NEVER gate children, NEVER participate in `refines:`, and NEVER affect `contentHash`.

```text
=== name: 振り飛車
group: true
aliases: 振飛車
note: 飛車を5筋〜9筋に振る戦型の総称
```

Allowed headers when `group: true`: `id`, `aliases`, `belongs_to`, `note` (and `group: true`). Any other header, `--- variant:`, or grid row is a **compile error (`E011`)**.

#### B. Detectable Formation (`group` omitted or `false`)
Consists of:
1. **Definition-level headers** (shared across all variants):
   - Identity & Metadata: `id`, `aliases`, `belongs_to`, `note`
   - Ranking & Semantics: `role`, `refines`
   - Runtime Gating & Evaluation: `requires`, `excludes`, `evaluate`, `ply`, `no_drop`, `bishop_exchange`, `igyoku`
   - Shared Constraints (optional; apply to ALL variants): `where`, `hand`, `unmoved`, `path`, `finish`
2. **Variant body (one of):**
   - **Implicit single variant** (default — 95% of definitions): optional 9×9 grid directly after headers (omitted if zero per-square constraints, e.g., `居玉`).
   - **Explicit multi-variant (`--- variant: <label>`)**: 2 or more variant blocks, each with optional variant-local headers (`where`, `hand`, `unmoved`, `path`, `finish`, `ply`, `no_drop`, `bishop_exchange`, `igyoku`) and an optional 9×9 grid.
   - Note: A single-variant definition MUST NOT have `--- variant:` in canonical output (normalized to implicit single variant), though the parser accepts 1+ explicit `--- variant:` blocks and warns if redundant.

### 3.4 Complete Header Reference

| Header | Cardinality | Scope | Value Syntax | Default / Semantics |
|---|---|---|---|---|
| `id` | scalar | def | `[a-z0-9][a-z0-9_-]*` | Optional stable ASCII slug (auto-bound to D1 UUID / canonical `name` if omitted). |
| `group` | scalar | def | `true \| false` | `false`. If `true`, pure UI taxonomy node only. |
| `aliases` | repeatable / CSV | def | `alias1, alias2` | Alternative names (unique across all formations & aliases). |
| `note` | scalar | def | free text (single line) | Human documentation; persists in IR/D1/UI; excluded from detection hash. |
| `belongs_to` | repeatable / CSV | def | `Name1, Name2` | Multi-parent UI taxonomy DAG (same catalog). **Never gates, never ranks, never hashes.** |
| `role` | scalar | def | Strategy: `opening \| motif`<br>Castle: `complete \| transitional \| fallback` | Strategy default: `opening`.<br>Castle default: `complete`. |
| `refines` | repeatable / CSV | def | `Name1, Name2` | Specialization DAG (same catalog, non-group targets). Acyclic. Supersedes target(s) in `selectMainTag()`. **Never gates.** |
| `requires` | repeatable / CSV | def | `[<side>.][<kind>:]<Name>` | Runtime causal prerequisite(s) (AND across all entries). Target must establish at `ply <= current_ply`. |
| `excludes` | repeatable / CSV | def | `[<side>.][<kind>:]<Name>` | Runtime causal exclusion(s) (AND of NOTs). Target must NOT have established at `ply <= current_ply`. |
| `evaluate` | scalar | def | `on_move \| game_end` | `on_move`. Completely decoupled from `igyoku:`. |
| `ply` | scalar | def / variant | `N` \| `min N` \| `max N` \| `min A, max B` | Unconstrained (`1..∞`). Variant `ply` intersects with def `ply` (empty intersection = `E004`). |
| `no_drop` | scalar | def / variant | `true \| false` | `false`. Own required board/region pieces must not be satisfied only by dropped pieces. |
| `bishop_exchange` | scalar | def / variant | `<initiator>[, recapture_within <N\|any>][, max_ply <M>]` | `<initiator>`: `self \| opponent \| any \| never`. Defaults: `recapture_within 3` for `self/opponent/any`, `recapture_within any` for `never`; `max_ply` unbounded. |
| `igyoku` | scalar | def / variant | `true \| false` | Unconstrained. `true` = own king has not moved before outbreak (or up to current ply); `false` = own king moved before outbreak. |
| `where` | repeatable | def / variant | `<piece_spec> in <region>` | Unified piece-in-region predicate (`InRegion` IR). |
| `hand` | repeatable | def / variant | `<hand_item> [<hand_item> ...]` | `<piece>[*<N>]`. Uppercase = self hand, lowercase = opponent hand. `N >= 1`. `K` and promoted pieces forbidden (`E005`). |
| `unmoved` | repeatable | def / variant | `<piece> <sq>` | Piece `<piece>` (case = side) stood on `<sq>` at ply 0, still stands on `<sq>`, and `<sq>` has never been touched (`from` or `to`). |
| `path` | repeatable | def / variant | `<piece_spec> <step> [-> <step> ...]` | Ordered same-piece trajectory FSM (`PieceId`-tracked). Subsumes v1 `visited:`. |
| `finish` | repeatable / CSV | def / variant | `<move_spec> [, <move_spec> ...]` | Disjunction (OR) of qualifying finishing moves on the triggering ply. |

> **Removed v1 headers (compile error in v2, automatically migrated by v1→v2 migrator):**  
> `parent:` (split into `belongs_to:` / `requires:` / `refines:`), `category:` (renamed to `group:`), `priority:` (banned), `side:` & `opponent_style:` & `board:` (unified into `where:`), `opponent_hand:` (unified into lowercase `hand:`), `visited:` (unified into `path:`), `evaluate_at_game_end:` (renamed to `evaluate: game_end`), `description:` (renamed to `note:`).

### 3.5 Detailed Clause Syntaxes

#### A. Coordinate Format (`<sq>`)
- Compact two-digit shogi coordinate `FR` (`F ∈ 1..9`, `R ∈ 1..9`, e.g., `28`, `76`, `59`) is the **canonical v2 format** (matching shogi notation `7六` = `76` and eliminating token-boundary ambiguity in `path:` and `finish:`).
- Wait: what about spaces like `7 6`? In v2, **only compact `FR` (`76`) is valid** in `unmoved:`, `path:`, and `finish:` so every square is a single atomic token! (The v1→v2 migrator converts `7 6` → `76` automatically.)

#### B. Reference Predicates (`requires:` / `excludes:`)
```ebnf
ref_pred    ::= [ side_scope "." ] [ catalog_ns ":" ] ref_name
side_scope  ::= "self" | "opponent" | "any"          (* default: self *)
catalog_ns  ::= "strategy" | "castle"                (* default: current file's kind *)
```
Examples:
- `requires: 片美濃囲い` → self established `片美濃囲い` (same catalog) at `ply <= current_ply`
- `requires: opponent.四間飛車` → opponent established `四間飛車`
- `requires: any.角換わり` → either side established `角換わり`
- `requires: self.castle:美濃囲い` → self established castle `美濃囲い` (cross-catalog reference!)
- `requires: opponent.castle:居飛車穴熊` → opponent established castle `居飛車穴熊`
- `excludes: 矢倉` → self has NOT established `矢倉` at `ply <= current_ply`

#### C. Unified Region Syntax (`where:`)
```ebnf
where_val   ::= piece_spec "in" region_spec
piece_spec  ::= piece_token                          (* R, r, +B, +b *)
              | "[" piece_token+ "]"                 (* [R +R], [r +r], [GS], [gs] — single case only *)
region_spec ::= "board"                              (* files 1..9, ranks 1..9 *)
              | "files" range [ ","? "ranks" range | ","? "rank" digit ]
              | "file" digit [ ","? "ranks" range ]
              | "ranks" range
              | "rank" digit
range       ::= digit ".." digit                     (* lo <= hi, both in 1..9 *)
```
Canonical examples (all in **self / Sente perspective**):
- `where: R in files 1..4` (replaces `side: ibisha`)
- `where: R in files 5..9` (replaces `side: furibisha`)
- `where: r in files 6..9` (replaces `opponent_style: ibisha` — opponent's files 1..4 = self's files 6..9)
- `where: r in files 1..5` (replaces `opponent_style: furibisha` — opponent's files 5..9 = self's files 1..5)
- `where: R in files 5..8, rank 8` (replaces `. ?R ?R ?R ?R . . . .` in `角交換振り飛車`)
- `where: r in files 2..5, rank 2` (replaces `. . . . ?r ?r ?r ?r .` in `対振り持久戦`)
- `where: [R +R] in files 5..9` (explicitly includes promoted Dragon when desired)
- `where: B in board` (replaces `board: B`)

#### D. 9×9 Grid Cell Tokens
Each grid has **exactly 9 rows × 9 whitespace-separated tokens** (Row 1 = rank 1 top → Row 9 = rank 9 bottom; Col 1 = file 9 left → Col 9 = file 1 right).

| Token | Meaning | Side |
|---|---|---|
| `.` | Unconstrained (wildcard) | — |
| `_` | Empty square | — |
| `*` | Any **own** piece | self |
| `~` | Any **opponent** piece | opponent |
| `P`, `+P`, `K`, ... | Exact **own** piece | self |
| `p`, `+p`, `k`, ... | Exact **opponent** piece | opponent |
| `[GS]`, `[G+P]` | Any of these **own** pieces | self |
| `[gs]`, `[g+p]` | Any of these **opponent** pieces (symmetric!) | opponent |
| `[!GS]` | NOT one of these **own** pieces (empty & opponent pieces satisfy) | self |
| `[!gs]` | NOT one of these **opponent** pieces (empty & own pieces satisfy) | opponent |
| `?<1-9>:<pos_token>` | **Named OR group** across all grid cells sharing `<id>` (`?1:G`, `?2:G`, `?1:[GS]`, `?1:r`, `?1:[gs]`) | matches `<pos_token>` |

Rules for Named OR groups (`?k:<tok>`):
- `<id>` is a digit `1..9`.
- `<pos_token>` MUST be a positive piece matcher (`P`, `p`, `[GS]`, `[gs]`, `*`, `~`); negated/empty (`[!GS]`, `_`) inside `?k:` is a syntax error.
- All cells in the same variant sharing group `<id>` MUST specify the exact same piece set & side (mismatch = compile error `E013`).
- A named OR group spanning only 1 cell is a compile error (`E014` — write the token directly without `?k:`).
- Each named OR group compiles to the **exact same `InRegion` IR node** as `where:`.

#### E. Ordered Same-Piece `path:` (FSM)
```ebnf
path_val    ::= piece_spec path_step ( "->" path_step )*
path_step   ::= sq [ "+" ]
```
- `<piece_spec>` establishes the side (case) and piece type(s).
- A step with `+` (e.g., `path: B 88 -> 33+` or `path: B 88 -> 22+ -> 33+`) requires the **promoted** form of `<piece_spec>` at that step (compile error if `<piece_spec>` cannot promote or is already promoted).
- Single-step `path: S 57` matches if any own Silver reaches `57` (subsuming v1 `visited: S 5 7`).
- Multi-step `path: R 28 -> 68 -> 78` tracks the **same physical piece instance (`PieceId`)** sequentially visiting `28`, then `68`, then `78` (possibly with intermediate squares in between). Dropped pieces receive a fresh `PieceId` and do not inherit captured pieces' trajectories.

#### F. Finishing Move (`finish:`)
```ebnf
finish_val  ::= finish_move ( "," finish_move )*
finish_move ::= sq "drop"                            (* drop onto sq; "打" accepted on parse, canonicalized to "drop" *)
              | [ sq ">" ] sq [ "+" ] [ "x" cap_spec ]
cap_spec    ::= "*" | "_" | upper_piece | "[" upper_piece+ "]" | "[!" upper_piece+ "]"
```
- Examples:
  - `finish: 28 > 68` (rook/piece moves from 2八 to 6八)
  - `finish: 88 > 33 + x B` (promotes on 3三 capturing opponent Bishop)
  - `finish: 33 drop` (drops a piece onto 3三; note: `打` is accepted as input alias and canonicalized to `drop` for pure ASCII canonical text)
  - `finish: 88 > 77, 68 > 78` (either move establishes the formation)

#### G. Scoped `bishop_exchange:`
```ebnf
bx_val      ::= bx_init ( "," bx_opt )*
bx_init     ::= "self" | "opponent" | "any" | "never"
bx_opt      ::= "recapture_within" ( positive_int | "any" )
              | "max_ply" positive_int
```
- Default `recapture_within`: **`3`** plies for `self | opponent | any` (captures immediate recapture `Δ=1` and 1-intermezzo recapture `Δ=3` while rejecting unrelated endgame bishop captures 80 plies apart); **`any`** for `never` (any mutual bishop capture violates `never` unless bounded by `max_ply` / `recapture_within`).
- Default `max_ply`: unbounded (`null`).

#### H. Complete EBNF Grammar

```ebnf
file            ::= ws_comments file_header+ section+ eof
file_header     ::= "version" ":" "2" nl
                  | "kind" ":" ( "castle" | "strategy" ) nl
section         ::= "===" "name" ":" text nl def_header* body
def_header      ::= header_key ":" header_val nl
body            ::= grid?                            (* implicit single variant; omitted if group or zero-square *)
                  | variant_block+                   (* explicit multi-variant *)
variant_block   ::= "---" "variant" ":" text nl var_header* grid?
grid            ::= grid_row{9}
grid_row        ::= cell_token ( hspace+ cell_token ){8} nl
```

### 3.6 Concrete v1 → v2 Examples

#### Example 1: `居玉` (Gridless Fallback Castle — Decoupled `igyoku` & `evaluate`)
```text
=== name: 居玉
role: fallback
evaluate: game_end
igyoku: true
```
*(No 81-dot dummy grid! `role: fallback` automatically suppresses it when any non-fallback castle established for that side.)*

#### Example 2: `美濃囲い` & `片美濃囲い` (Orthogonal `belongs_to` / `requires` / `refines`)
```text
=== name: 片美濃囲い
role: complete
belongs_to: 美濃系

. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . P P .
. . . . [!GS] _ S K .
. . . . . G _ N .

=== name: 美濃囲い
role: complete
belongs_to: 片美濃囲い
refines: 片美濃囲い
requires: 片美濃囲い

. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . P P .
. . . . G _ S K .
. . . . _ G _ N .
```

#### Example 3: `角換わり右玉` (Multi-parent Taxonomy & Refinement, Cross-Prerequisite Without Dropping!)
```text
=== name: 角換わり右玉
role: opening
belongs_to: 角換わり, 右玉
refines: 角換わり, 右玉
requires: any.角換わり
where: R in files 1..4
bishop_exchange: any, recapture_within 3, max_ply 30

. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . S . . S N . .
. . G . G K _ . .
. . . . . . . R .
```
*(Notice: no longer requires `右玉` to fire first with incompatible squares, yet still refines BOTH `角換わり` and `右玉` in `selectMainTag()`, appears under both in the UI DAG, and fires live once `角換わり` is established!)*

#### Example 4: `陽動振り飛車` (Broken 4-Rook Grid Fixed with `where:` + `path:`)
```text
=== name: 陽動振り飛車
role: opening
belongs_to: 振り飛車
where: R in files 5..8, rank 8
path: R 28 -> 26 -> 58
# or variant blocks for 26->68 / 26->78 / 26->88:
--- variant: 中飛車へ陽動
path: R 28 -> 26 -> 58
--- variant: 四間飛車へ陽動
path: R 28 -> 26 -> 68
--- variant: 三間飛車へ陽動
path: R 28 -> 26 -> 78
--- variant: 向かい飛車へ陽動
path: R 28 -> 26 -> 88
```

#### Example 5: `矢倉` (Clean Multi-Shape `variant:` Eliminating `?G`/`?P` Cross-Terms)
```text
=== name: 矢倉
role: opening
belongs_to: 居飛車
where: R in files 1..4
where: B in board
bishop_exchange: never

--- variant: 6七金型
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . P . P . . . .
. P S G . . . . .
. . . . . . . R .
. . . . . . . . .

--- variant: 7八金型
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . P P . . . . .
. P S . . . . . .
. . G . . . . R .
. . . . . . . . .
```

#### Example 6: `戸辺流4→3戦法` (Ordered Same-Piece `path:` FSM)
```text
=== name: 戸辺流4→3戦法
role: opening
belongs_to: 三間飛車
refines: 三間飛車
where: R in files 5..9
path: R 28 -> 68 -> 78
ply: max 16

. . . . . . . . .
. . . . . . . b .
. . . . . . _ . .
. . . . . . . . .
. . . . . . . . .
. . P . . . . . .
. . _ P . . . P .
. B R . . . K _ .
. . . . . . . . .
```

---

## 4. Canonical IR Schema v2 (`schema_version: 2`)

The Canonical IR is a single versioned JSON document produced by the Rust compiler (`shogi-formation-core`) and consumed identically by:
- Rust core scanner (native & WASM)
- TypeScript SDK (`shogi-formation`) & visual editor (`mito-definitions`)
- Python bindings (`mito-context`)
- R2 snapshots (`definitions.latest.json`)

### 4.1 TypeScript / Rust Data Model

```ts
export type SchemaVersion = 2
export type CatalogKind = 'castle' | 'strategy'
export type SideScope = 'self' | 'opponent' | 'any'
export type PieceOwner = 'self' | 'opponent'

export type StrategyRole = 'opening' | 'motif'
export type CastleRole = 'complete' | 'transitional' | 'fallback'
export type FormationRole = StrategyRole | CastleRole

/** 0..80 square index: sq = (rank - 1) * 9 + (9 - file), or { file: 1..9, rank: 1..9 } in JSON IR */
export type SquareIR = { readonly file: number; readonly rank: number }

export type PieceCode =
  | 'P' | 'L' | 'N' | 'S' | 'G' | 'B' | 'R' | 'K'
  | '+P' | '+L' | '+N' | '+S' | '+B' | '+R'

export interface CatalogIR {
  readonly schemaVersion: 2
  readonly kind: CatalogKind
  readonly entries: readonly EntryIR[]
}

export type EntryIR = GroupIR | FormationIR

export interface GroupIR {
  readonly entryType: 'group'
  readonly id: string               // stable ID (slug or DB UUID)
  readonly name: string
  readonly aliases: readonly string[]
  readonly belongsTo: readonly string[]   // target names/IDs in same catalog
  readonly note: string | null
}

export interface FormationIR {
  readonly entryType: 'formation'
  readonly id: string
  readonly name: string
  readonly aliases: readonly string[]
  readonly note: string | null
  readonly belongsTo: readonly string[]   // UI taxonomy DAG only
  readonly role: FormationRole            // validated against CatalogKind
  readonly refines: readonly string[]     // specificity DAG (same catalog, formations only)
  readonly requires: readonly RefPredicateIR[]
  readonly excludes: readonly RefPredicateIR[]
  readonly evaluate: 'on_move' | 'game_end'
  /** Shared constraints applied to every variant (normalized into each variant at plan build time). */
  readonly shared: ConstraintSetIR
  /** Non-empty list of disjunctive variants (len >= 1). */
  readonly variants: readonly VariantIR[]
}

export interface RefPredicateIR {
  readonly side: SideScope                // 'self' | 'opponent' | 'any'
  readonly kind: CatalogKind              // 'strategy' | 'castle'
  readonly target: string                 // target formation name (resolved to numeric index at link time)
}

export interface VariantIR {
  readonly label: string | null           // null for implicit single variant
  readonly constraints: ConstraintSetIR
  /** Sparse list of constrained board cells (sorted by rank ASC, file DESC for canonical hashing). */
  readonly cells: readonly BoardCellIR[]
  /** Named OR groups authored on the 9x9 grid (?1:G ...). Compiled alongside `regions` to InRegion. */
  readonly gridOrGroups: readonly GridOrGroupIR[]
}

export interface ConstraintSetIR {
  readonly ply: PlyWindowIR | null
  readonly noDrop: boolean
  readonly bishopExchange: BishopExchangeIR | null
  readonly igyoku: boolean | null
  readonly regions: readonly RegionIR[]
  readonly hands: readonly HandIR[]
  readonly unmoved: readonly UnmovedIR[]
  readonly paths: readonly PathIR[]
  readonly finishMoves: readonly FinishMoveIR[]
}

export interface PlyWindowIR {
  readonly min: number | null             // >= 1
  readonly max: number | null             // >= min
}

export interface BishopExchangeIR {
  readonly initiator: 'self' | 'opponent' | 'any' | 'never'
  readonly recaptureWithin: number | null // null = unbounded; default 3 for positive, null for never
  readonly maxPly: number | null
}

export type BoardCellIR =
  | { readonly square: SquareIR; readonly kind: 'empty' }
  | { readonly square: SquareIR; readonly kind: 'any_piece'; readonly owner: PieceOwner }
  | {
      readonly square: SquareIR
      readonly kind: 'pieces'
      readonly owner: PieceOwner
      readonly pieces: readonly PieceCode[]   // canonical order P..+R, non-empty
      readonly negated: boolean
    }

export interface GridOrGroupIR {
  readonly groupId: number                // 1..9
  readonly owner: PieceOwner
  readonly pieces: readonly PieceCode[] | 'any'
  readonly squares: readonly SquareIR[]   // len >= 2, sorted rank ASC, file DESC
}

export interface RegionIR {
  readonly owner: PieceOwner
  readonly pieces: readonly PieceCode[]   // canonical order, non-empty
  readonly files: readonly [number, number] // [lo, hi], 1..9
  readonly ranks: readonly [number, number] // [lo, hi], 1..9
}

export interface HandIR {
  readonly owner: PieceOwner
  readonly piece: 'P' | 'L' | 'N' | 'S' | 'G' | 'B' | 'R'
  readonly minCount: number               // >= 1
}

export interface UnmovedIR {
  readonly owner: PieceOwner
  readonly piece: PieceCode
  readonly square: SquareIR
}

export interface PathIR {
  readonly owner: PieceOwner
  readonly pieces: readonly PieceCode[]   // base pieces allowed along path
  readonly steps: readonly {
    readonly square: SquareIR
    readonly promoted: boolean            // true if step has '+' suffix
  }[]
}

export interface FinishMoveIR {
  readonly from: SquareIR | null
  readonly to: SquareIR
  readonly drop: boolean
  readonly promote: boolean
  readonly capture:
    | null
    | { readonly kind: 'any' }
    | { readonly kind: 'none' }
    | { readonly kind: 'pieces'; readonly pieces: readonly PieceCode[]; readonly negated: boolean }
}
```

### 4.2 Deterministic Canonical Formatter (`formatV2`)

`formatV2(entry: EntryIR): string` produces byte-identical canonical v2 DSL text:
1. Header order is fixed: `version: 2` (for standalone D1 string) → `=== name: <name>` → `id` → `group` → `role` (omitted when default) → `aliases` → `belongs_to` → `refines` → `requires` → `excludes` → `evaluate` (omitted when `on_move`) → `ply` → `no_drop` (omitted when `false`) → `bishop_exchange` → `igyoku` → `where` → `hand` → `unmoved` → `path` → `finish` → `note`.
2. Within `variants`:
   - If `variants.length === 1` and `variants[0].label === null`: emit variant constraints inline under def headers, followed by a blank line and the 9×9 grid (or omit grid completely if `cells.length === 0 && gridOrGroups.length === 0`).
   - If `variants.length >= 2`: emit each variant starting with `--- variant: <label>` followed by variant-local headers and optional 9×9 grid.
3. Grid cells are formatted with single-space separation (or column-aligned within each variant if any token has width > 1; deterministic single-space is simplest and produces minimal line diffs).
4. **Bijection Guarantee (Unit-Tested Property):**
   - For all valid IRs: `parseV2(formatV2(ir)) == ir`.
   - For all valid canonical texts: `formatV2(parseV2(text)) == text`.

### 4.3 Semantic Content & Context Hashing (`mito-definitions`)

In v1, `judge.ts` hashed raw DSL text `${id}:${dsl}`, causing 30,000-game rejudges whenever a comment, alias, description, or UI taxonomy group changed.

In v2, `formationContentHashes()` hashes **ONLY the detection-semantic projection of `FormationIR`**:
- **Included in detection hash:** `evaluate`, `requires`, `excludes`, `shared`, `variants` (all board cells, regions, hands, paths, unmoved, finish, ply, noDrop, bishopExchange, igyoku), plus `role === 'fallback'` (for castle fallback suppression), plus `ENGINE_VERSION`.
- **Excluded from detection hash:** `name` (keyed by `id`!), `aliases`, `note`, `belongsTo`, `refines`, non-fallback `role` (`opening` vs `motif`, `complete` vs `transitional` only affect `selectMainTag()`, not hit existence!).
- **Dependency set (`contextHash`):**
  - Transitive closure of `requires` and `excludes` targets (across both catalogs when cross-catalog refs exist!).
  - For `castle` with `role: fallback`: all non-fallback castles.
  - Note: `belongs_to` and `refines` do **NOT** create hash dependencies! Reorganizing the UI tree or tweaking `refines` triggers **0** rejudge jobs!

---

## 5. Compile-Time Semantic Validator

Every parse/compile step (CLI, Rust core, TS SDK, `mito-definitions` save API, CI check) runs the semantic validator and returns structured diagnostics `{ code, severity: 'error' | 'warning', definition, variant, span, message }`. **Errors reject compilation/saving; warnings surface in CLI/CI/UI without blocking save.**

### 5.1 Compile Errors (Hard Reject)

| Code | Rule | Detail |
|---|---|---|
| `E001` | **Piece count overflow** | Within any variant, the count of required positive placements (grid exact + own/opp `hand` minCount + `unmoved` on distinct squares) exceeds the legal shogi piece supply per piece type (total across both sides: `K`≤1 own + 1 opp; `R`/`+R`≤2 total; `B`/`+B`≤2 total; `G`≤4; `S`/`+S`≤4; `N`/`+N`≤4; `L`/`+L`≤4; `P`/`+P`≤18). Catches `陽動振り飛車` (4 rooks). |
| `E002` | **Illegal Nifu (Two Pawns)** | A variant requires 2 or more unpromoted `P` (for self) or `p` (for opponent) on the same file. |
| `E003` | **Dead-end piece placement** | Unpromoted `P` or `L` required on rank 1 (self) or rank 9 (opponent); unpromoted `N` required on rank 1–2 (self) or rank 8–9 (opponent). |
| `E004` | **Empty ply window** | `ply.min > ply.max` (within def, within variant, or after intersecting def & variant ply windows), or `ply.min < 1`. |
| `E005` | **Invalid hand piece** | `hand:` specifies `K`/`k` or any promoted piece (`+P`..`+R`), or `minCount < 1` or exceeds piece supply. |
| `E006` | **Dangling reference** | Any target in `belongs_to`, `refines`, `requires`, or `excludes` does not resolve to an entry in the referenced catalog. Catches `新型雁木`. |
| `E007` | **Cyclic reference** | Cycle detected in `belongs_to`, `refines`, or `requires ∪ excludes` dependency graphs. A `game_end` castle with `role: fallback` implicitly waits for every non-fallback `game_end` castle, so such a castle must not reach it through `requires`/`excludes`, directly or through other definitions. |
| `E008` | **Invalid target type** | `refines`, `requires`, or `excludes` targets a `group: true` entry (groups never establish). |
| `E009` | **Finish vs board conflict** | A `finish:` move contradicts the variant's own board state after the move: e.g., `finish: 88 > 33 +` when `33` requires `_` or an unpromoted piece or opponent piece; `finish: 28 > 68` when `28` requires an own piece (origin square is guaranteed empty after a non-drop move!); `finish: 33 drop` combined with `no_drop: true` when `33` requires an own piece; `finish: ... drop` with `from`/`+`/`x`. |
| `E010` | **All-wildcard (81-dot) grid** | A grid block is present, yet all 81 cells are `.`. (Definitions with zero board constraints must omit the grid!) |
| `E011` | **Group with conditions/grid** | `group: true` entry contains any condition header, `role`, `refines`, `requires`, `excludes`, `--- variant:`, or grid rows. |
| `E012` | **Duplicate scalar header** | A scalar header (`role`, `evaluate`, `ply`, `no_drop`, `bishop_exchange`, `igyoku`, `group`, `id`, `note`) appears more than once in the same scope. |
| `E013` | **Inconsistent named OR group** | Two grid cells with the same `?k:` group ID specify different piece sets or different owners (e.g., `?1:G` and `?1:S`). |
| `E014` | **Singleton OR group** | A `?k:` group appears on only 1 square (write the piece token directly). |
| `E015` | **Mixed-case alternation / invalid role** | `[Gs]` mixes self and opponent pieces in one bracket; `role` does not match catalog `kind`; `unmoved:` conflicts with an incompatible grid cell on the same square; `path:` `+` suffix used on unpromotable piece (`K`, `G`, or already promoted). |
| `E016` | **Unreachable ply vs prerequisite** | Definition `D` has `ply.max = M`, and `requires: self.P` where `P` has `ply.min = N > M` (mathematically impossible for `P` to establish before `D`). Catches `戸辺流4→3戦法` (`ply: 10` vs parent `ply: 12`)! |

### 5.2 Compile & Corpus Warnings (Advisory)

| Code | Rule | Detail |
|---|---|---|
| `W001` | **Tautological hirate path** | A 1-step `path: <piece> <sq>` names a square where `<piece>` already stands in the hirate initial position (trivially satisfied at ply 0). Catches all 23 tautological `visited:` headers! |
| `W002` | **Unsatisfiable `unmoved:` in hirate** | `unmoved: <piece> <sq>` names a piece/square that does NOT exist in hirate (valid only for non-hirate handicap initial positions). |
| `W003` | **Redundant `variant:`** | Only 1 explicit `--- variant:` block is written (can be simplified to implicit single variant). |
| `W004` | **Grid cell shadowed by region** | A `where:` region is trivially implied by an exact piece placed on a square inside that region in the same variant. |
| `W005` | **Empty definition** | A non-group formation has zero constraints across board, regions, hands, history, finish, and prerequisites (would match ply 1 of every game). |
| `W006` | **Zero corpus hits (CI/audit check)** | Optional corpus-level validator pass (`shogi-formation validate --corpus`): flags any non-group formation with 0 hits across the reference game corpus. |

---

## 6. Single Rust Core Engine (`shogi-formation-core`) & Runtime Semantics

### 6.1 Crate & Binding Architecture

Eliminate 3-runtime drift (`TS` vs `Rust/WASM` vs `Python`) and `tsOnlyConstraint` completely:

```
                   ┌───────────────────────────────────────────┐
                   │         shogi-formation-core (Rust)       │
                   │  • v2 Parser & Canonical Formatter        │
                   │  • v1 Read-Only Parser → v2 IR Adapter    │
                   │  • Semantic Validator (E001..E016, W001+) │
                   │  • Linked Multi-Catalog Compiler & Plans  │
                   │  • Incremental Game Scanner (Live Gating) │
                   │  • selectMainTag() / rankMainTags()       │
                   │  • inspectProgress() / oneAway()          │
                   └──────────────┬───────────────┬────────────┘
                                  │               │
                 ┌────────────────▼──┐         ┌──▼────────────────┐
                 │  wasm32-unknown   │         │ PyO3 (abi3 wheel) │
                 │  (TS / Browser /  │         │ (Python 3.12+ /   │
                 │  CF Workers)      │         │  mito-context)    │
                 └───────────────────┘         └───────────────────┘
```

- **Zero hand-written TS or Python matchers:** TS (`shogi-formation`) becomes a thin typed facade over WASM (loading Canonical IR v2 JSON or v2 DSL text directly; binary encoding `encode.ts` is replaced by direct IR/binary-blob compilation inside Rust!). Python (`mito-context`) imports the compiled `shogi_formation` PyO3 wheel (with zero `tsOnlyConstraint` skipping!).
- **Multi-catalog linking:** The scanner always loads **both** `castles` and `strategies` catalogs together into a single `LinkedEngine`, enabling cross-catalog `requires: castle:美濃囲い` / `requires: strategy:角換わり` with a single pass over the game's moves!

### 6.2 History State Extensions in Rust Core

For each game, `History` maintains compact, O(1)-update structures:

1. **`untouched: u128`** (81-bit mask, initialized to `(1u128 << 81) - 1`):
   - On non-drop move `from -> to`: `untouched &= !(1u128 << from); untouched &= !(1u128 << to);`
   - On drop move `* -> to`: `untouched &= !(1u128 << to);`
   - `unmoved(owner, piece, rot_sq)` holds iff `(untouched >> rot_sq) & 1 == 1 && pos.cells[rot_sq] == cell(owner, piece)`.
2. **`piece_ids: [u16; 81]` + `next_piece_id: u16`** (same-piece identity tracking for `path:` FSM):
   - Ply 0: assign `1..=40` to occupied squares (`0` = empty).
   - Non-drop `from -> to`: `let pid = piece_ids[from]; piece_ids[from] = 0; piece_ids[to] = pid;`
   - Drop `* -> to`: `next_piece_id += 1; piece_ids[to] = next_piece_id;`
   - Each unique `PathSpec` across the catalog is deduplicated into a global `PathTable` (typically < 80 unique paths). For each `(path_id, side)`, track per-active-`pid` progress `stage: u8` (only updated when a piece moves to a square referenced by `path_id`'s next step — O(1) via an inverted `(rot_sq -> path_ids)` index!). Once any `pid` reaches `stage == steps.len()`, set `path_completed[side].set(path_id)` (monotone boolean!).
3. **`dropped_squares: [u128; 2]`**:
   - Bit `sq` in `dropped_squares[side]` is `1` iff a piece dropped by `side` currently sits undisturbed on `sq`.
   - **`no_drop:` witness-aware semantics (fixes v1 `defs.rs` bug):**
     - For a fixed own cell requirement (`Piece`, `AnyOf`, `AnyPiece`) at `sq`: fails if `(dropped_squares[side] >> rot_sq) & 1 == 1`.
     - For an own `InRegion` requirement (`where:` or `?k:`): succeeds under `no_drop` iff **there exists at least one square `sq ∈ region`** holding a matching own piece where `(dropped_squares[side] >> rot_sq) & 1 == 0`! (An unrelated dropped piece elsewhere in the region no longer falsely invalidates the match!)
4. **`bishop_captures: SmallVec<[(u16, u8); 4]>`**:
   - On any move capturing `B` or `+B`, push `(ply, mover)`.
   - Evaluating `BishopExchangeIR { initiator, recapture_within, max_ply }` for `side`:
     - Find the earliest pair `(t1, c1)` and `(t2, c2)` with `t1 < t2`, `c1 != c2`, `t2 <= max_ply.unwrap_or(u16::MAX)`, and `t2 - t1 <= recapture_within.unwrap_or(u16::MAX)`.
     - If `initiator == Never`: holds iff **no** such pair exists.
     - Otherwise: holds iff such a pair exists AND (`Any` || (`Self` && `c1 == side`) || (`Opponent` && `c1 != side`)).
5. **`king_first_moved: [Option<u16>; 2]` + `outbreak_turn: Option<u16>`**:
   - `outbreak_turn` = first ply where a captured piece has `unpromoted(captured) ∉ {PAWN, BISHOP}`.
   - `igyoku(side)` holds at ply `p` iff `king_first_moved[side]` is `None` or `>= outbreak_turn.unwrap_or(u16::MAX)`. (Wait: if `outbreak_turn` is `None`, then `king_first_moved[side]` must be `None`.)
   - `igyoku: true` requires `igyoku(side) == true`; `igyoku: false` requires `igyoku(side) == false`.

### 6.3 Live Prerequisite Gating (Eliminating Post-Hoc Dropping)

At compile/link time:
- Compute a global topological ordering of all formations across `castles` + `strategies` over the combined `requires ∪ excludes` DAG (guaranteed acyclic by `E007`).
- Every formation `F` has `established[F][side]: Option<u16>` (initially `None`).
- Maintain an inverted adjacency list `dependents_of[P]` listing all formations that reference `P` in `requires`.
- **At each ply `p` (for `mover = move.color`):**
  1. Update `Position`, `History`, incremental board flip counters (`sat`), and `PathTable` completions.
  2. Gather candidate variants triggered by board flips, ply window entry (`lo == p`), region/hand/king/bishop/path/finish triggers, **plus** any formation woken by a prerequisite established earlier in ply `p`.
  3. Process triggered formations in **topological order of the prerequisite DAG**:
     - Skip if `established[F][side].is_some()`.
     - Check live prerequisites:
       - Every `req ∈ F.requires` must already have `established[req.target][resolved_side].is_some()` (note: since we process in topological order, a prerequisite established at the same ply `p` is ALREADY visible!).
       - Every `exc ∈ F.excludes` must have `established[exc.target][resolved_side].is_none()`.
     - Check if **at least one** variant `v ∈ F.variants` satisfies all its constraints (ply window, finish move, board cells, regions, hands, unmoved, paths, igyoku, no_drop, bishop_exchange).
     - If matched:
       - Set `established[F][side] = Some(p)`.
       - Emit `Event { def_id: F, side, ply: p, variant_index: v }`.
       - Wake all formations in `dependents_of[F]` so they are evaluated in this same ply `p` (later in the topological pass) if their shape already holds!
- **Game-End Phase (`evaluate: game_end`, after all legal moves):**
  - Evaluate all `evaluate: game_end` formations in topological order:
    - For `castle` with `role: fallback` (e.g. `居玉`): suppress for `side` if ANY non-fallback castle has `established[C][side].is_some()`. They come last in the topological order; a non-fallback `game_end` castle that would have to wait for one is rejected (`E007`).
    - Record established ply as `history.outbreak_turn.unwrap_or(legal_plies)`.
- **Zero post-hoc dropping:** Because prerequisites are checked *before* marking `established[F][side]`, a formation whose board shape briefly appears before its prerequisite establishes is NOT prematurely locked and dropped — it cleanly establishes at the first ply where BOTH its prerequisites and its pattern hold!

### 6.4 Event Stream vs Representative Tag (`selectMainTag()`)

The engine returns **two distinct views** per catalog (`castles`, `strategies`):

1. **`events: Vec<DetectionEvent>`** (chronological event log — nothing dropped):
   - Every established formation `(def_id, side, ply, variant_index)`.
   - Sorted by `(ply ASC, role_rank DESC, refines_depth DESC, canonical_id ASC)`.
2. **`selectMainTag(events, catalog, side) -> Option<DetectionEvent>`** (and `rankMainTags(...) -> Vec<DetectionEvent>`):
   Given the set `S` of all `DetectionEvent`s for `side` in one catalog (`castle` or `strategy`):
   1. **Transitive `refines` supersession:** Compute `Active = { e ∈ S | ¬∃ e' ∈ S such that e'.def_id →+ e.def_id in the refines DAG }`. (Since `refines` is validated acyclic by `E007`, `S ≠ ∅ ⟹ Active ≠ ∅`.)
   2. **Total order comparator on `Active`** (descending priority):
      1. **`role` rank DESC:**
         - `strategy`: `opening (2) > motif (1)`
         - `castle`: `complete (3) > transitional (2) > fallback (1)`
      2. **`refines` depth DESC:** longest directed path length from `def_id` to a root in the `refines` DAG (purely structural specificity; never counts grid cells or heuristics!).
      3. **Earliest `ply` ASC:** lower `ply` wins (prevents late-game accidental matches from overriding the actual opening/castle).
      4. **Canonical `id` ASC:** UTF-8 byte order (100% locale- and runtime-independent).
   3. `selectMainTag` returns `Active[0]` (`None` if `S` is empty). `rankMainTags` returns all of `Active` sorted by this order.

### 6.5 Progress & One-Away API (For Python `mito-context/scripts/lib/shogi/progress.py`)

Expose a first-class method on the Rust `LinkedEngine`:

```rust
pub struct ProgressReport {
    pub def_id: u32,
    pub variant_index: u16,
    pub matched_count: u16,
    pub total_count: u16,
    pub one_away: bool,
    pub missing: Vec<MissingCondition>,
}

pub enum MissingCondition {
    Cell { square: u8, expected: CellExpectation },
    Region { region_index: u16 },
    Hand { owner: u8, piece: u8, need: u8, have: u8 },
    Prerequisite { target_def_id: u32, side: u8 },
    History { kind: HistoryMissingKind },
}
```

- `inspect_progress(moves, ply, side, exclude_def_ids) -> Vec<ProgressReport>`:
  - Evaluates exact missing conditions per variant against the **live `Position` + real `History` + live `established` prerequisites**.
  - Implements conservative `one_away` reachability directly in Rust (using the exact same move-generation legality & frozen-square check as `progress.py`, plus `no_drop` & `where:` rook-region preservation!).
  - Eliminates `mito-context/scripts/lib/shogi/{castle,strategy,progress}.py`'s re-implementation of shogi rules and requirement matchers!

---

## 7. D1 Storage, Visual Editor & v1 → v2 Migration Plan

### 7.1 Prisma / D1 Schema Evolution (`mito-definitions/prisma/schema.prisma`)

Additive, zero-downtime migration (preserves all historical v1 revisions untouched):

```prisma
model FormationDefinition {
  id          String   @id @default(uuid(7))
  kind        String   // "castle" | "strategy"
  name        String   @unique
  dsl         String   // canonical v2 text (or v1 text while dslVersion == 1)
  dslVersion  Int      @default(1) @map("dsl_version")
  irJson      String?  @map("ir_json") // compiled EntryIR v2 JSON (source of truth for v2 runtime)
  revision    Int      @default(1)
  contentHash String?  @map("content_hash")
  contextHash String?  @map("context_hash")
  activeHash  String?  @map("active_hash")
  updatedAt   DateTime @updatedAt @map("updated_at")
  hits        GameFormationHit[]
  revisions   FormationDefinitionRevision[]
  @@unique([kind, name])
  @@map("formation_definitions")
}

model FormationDefinitionRevision {
  id           String   @id @default(uuid(7))
  formationId  String   @map("formation_id")
  revision     Int
  name         String
  dsl          String   // IMMUTABLE: v1 text for legacy revisions, canonical v2 text for new revisions
  dslVersion   Int      @default(1) @map("dsl_version")
  irJson       String?  @map("ir_json")
  note         String   @default("")
  hits         Int?
  games        Int?
  countedHash  String?  @map("counted_hash")
  mentionHits  Int?     @map("mention_hits")
  mentionGames Int?     @map("mention_games")
  createdAt    DateTime @default(now()) @map("created_at")
  definition   FormationDefinition @relation(fields: [formationId], references: [id], onDelete: Cascade)
  @@unique([formationId, revision])
  @@map("formation_definition_revisions")
}
```

- **Reading historical v1 revisions:** When loading a revision with `dslVersion == 1` (for revision comparison in `board-change.ts` or adopting an old revision in `adoptFormationRevision`), pass `row.dsl` through `parseV1ToIR(row.dsl, kind)` (read-only Rust/WASM adapter).
- **Saving in v2:** API validates `EntryIR` (or parses v2 DSL → `EntryIR` → runs semantic validator), rejects any `E001..E016` with HTTP 400 and structured diagnostics, canonicalizes `dsl = formatV2(ir)` and `irJson = canonicalJson(ir)`, and stores `dslVersion = 2`. Revision dedup (`stored.dsl === input.dsl`) works identically because `formatV2(ir)` is strictly deterministic!
- **R2 Snapshots (`definitions.latest.json`):** Emit `CatalogIR` (`schemaVersion: 2`) directly, ready for zero-parse loading into the Rust WASM scanner.

### 7.2 Visual Editor Refactoring (`mito-definitions`)

1. **Draft state becomes typed `EntryIR`** (`use-definition-draft.ts`):
   - All visual interactions (`DefinitionBoard`, `PiecePalette`, `ConditionKeys`, `DefinitionFinish`, `DefinitionExtras`, `HandRack`) mutate immutable `EntryIR` directly via pure reducers (undo/redo stack holds `EntryIR` snapshots!).
   - **Delete** `shogi-formation/src/grid-text.ts` (149 lines), `header-text.ts` (171 lines), and `header-requirement.ts` (195 lines) once v2 editor lands.
   - `board-change.ts` compares two `EntryIR` objects directly (across variants & cells!) instead of regex-extracting text grids.
2. **New visual editor controls for v2 features:**
   - **Variant tab bar** above `DefinitionBoard` (`案1 | 案2 | +` — hidden/minimal when single anonymous variant).
   - **Symmetric opponent piece palette** (`[gs]`, `[!gs]`, `?1:[gs]`, `~`) + **Named OR group selector (`?1`..`?9`)** on the OR button.
   - **Split relationship controls** (replacing single `parent` & `priority`!):
     - `分類` (`belongs_to:` multi-select, edited in tree/DAG view)
     - `前提` (`requires:` / `excludes:` chips with `自/相/任意` and `戦法/囲い` scope)
     - `詳細化` (`refines:` multi-select)
     - `役割` (`role:` 2-way `戦型/手筋・要素` for strategy; 3-way `完成/経過/代替` for castle)
     - Remove `優先度` (`priority`) input from `ConditionKeys`!
   - **Rook-side buttons (`自飛車`/`相手飛車`)** in `ConditionKeys` read/write the canonical `where: R in files 1..4` / `5..9` and `where: r in files 6..9` / `1..5` predicates, plus an expandable `領域 (where)` editor for custom file/rank rectangles.
   - **`path:` builder** in `DefinitionExtras` (ordered square sequence with arrows on board preview + promotion toggle) replacing `visited:`.
   - **Scoped `bishop_exchange`** controls (`仕掛け側` + optional `取り返し手数` + `上限手数`).
   - **Explicit `評価タイミング` (`毎手` / `終局時`)** decoupled from `居玉` (`要` / `不` / `－`).
   - **Live validator diagnostics banner** surfacing `E001..E016` (blocking save) and `W001..W005` (advisory badges).

### 7.3 Automated v1 → v2 Catalog Migration Rules

Provide a deterministic CLI tool `shogi-formation migrate-v1-to-v2`:

| v1 Construct | Automated v2 Translation | Manual Review Flag |
|---|---|---|
| `category: true` | `group: true` | — |
| `parent: X` (where `X` is a `category`) | `belongs_to: X` | — |
| `parent: X` (where `X` is a detectable def) | `belongs_to: X` + `refines: X` + `requires: X` | Flag if `parentGaps(X, self) > 0` or corpus drop > 0 so author can remove spurious `requires: X` (e.g. `石田流本組み`, `角換わり右玉`). |
| `side: ibisha` / `furibisha` | `where: R in files 1..4` / `files 5..9` | — |
| `side: either` | *(dropped)* | — |
| `opponent_style: ibisha` / `furibisha` | `where: r in files 6..9` / `files 1..5` | — |
| `board: B` | `where: B in board` | — |
| `hand: B*2` / `opponent_hand: R` | `hand: B*2 r` | — |
| `?X` on grid | `?1:X`, `?2:Y` (assigned sequential group IDs per distinct piece spec) | Review if `?X` is a clean file/rank box that reads better as `where:`. |
| `visited: P F R` | `path: P FR` (or stripped if `W001` tautological hirate square!) | Flag multi-`visited` defs for upgrade to ordered `path: P sq1 -> sq2`. |
| `unmoved: P F R` | `unmoved: P FR` | Check `W002` (non-hirate square). |
| `igyoku: true` | `igyoku: true` + `evaluate: game_end` (+ `role: fallback` for `居玉`) | Verify whether `game_end` was truly intended. |
| `igyoku: false` | `igyoku: false` (`evaluate: on_move`) | — |
| `evaluate_at_game_end: true` | `evaluate: game_end` | — |
| `bishop_exchange: X` | `bishop_exchange: X, recapture_within any` (for strict v1 parity initially; then tighten to default `3` with corpus diff review) | Review diff on 6 definitions. |
| `finish: 8 8 > 3 3 + x P` / `3 3 打` | `finish: 88 > 33 + x P` / `finish: 33 drop` | — |
| `priority: N` | *(dropped)* | Flag any non-zero `priority` for `role:` / `refines:` assignment (currently 0 defs in `.txt`). |
| 81-dot grid (`居玉`) | *(grid omitted)* | — |
| `description: ...` | `note: ...` | — |

---

## 8. Phased Implementation Roadmap

| Phase | Scope & Deliverables | Exit Gate |
|---|---|---|
| **Phase 0** *(Immediate)* | Fix `unmoved:` history bypass (`scan.ts`, `rust/src/defs.rs`), fix `json.ts` `isTsOnly` crash, repair broken/dead v1 definitions (`陽動振り飛車`, `戸辺流4→3戦法`, `石田流本組み`, `角換わり右玉`, `新型雁木`, 23 tautological `visited:`). | All unit + fuzz + WASM-vs-TS parity tests green; Python import test green. |
| **Phase 1** *(Rust Core v2)* | Build `shogi-formation-core` v2: v2 parser, `formatV2` canonicalizer, `parseV1ToIR` read-only adapter, semantic validator (`E001..E016`, `W001..W005`), Canonical IR v2 JSON serde. | Round-trip property tests (`parse(format(ir)) == ir`), 100% validator error/warning test coverage. |
| **Phase 2** *(Engine & Bindings)* | Implement v2 Rust scanner: multi-catalog `LinkedEngine`, live topological `requires`/`excludes` gating, `PieceId` `path:` FSM, witness-aware `no_drop`, scoped `bishop_exchange`, `selectMainTag()`, `inspect_progress()`. Build WASM + PyO3 bindings. | Differential test vs naive reference evaluator on 10,000+ random & real shogi games; benchmark parity/improvement vs v1 Rust scanner. |
| **Phase 3** *(Catalog Migration)* | Run `migrate-v1-to-v2` on `castles.txt` (113 defs) & `strategies.txt` (244 defs); resolve all flagged manual items (`role:` assignments for `motif`/`transitional`/`fallback`, multi-variant `矢倉`/`陽動振り飛車`, ordered `path:` for `4→3戦法`); run 30,000-game corpus diff audit. | 0 validator errors, 0 `W001` tautologies, reviewed corpus diff report approved. |
| **Phase 4** *(mito-definitions & D1)* | Add `dslVersion` + `irJson` D1 migration; switch API validation & semantic content hashing to Rust WASM v2; refactor visual editor (`use-definition-draft.ts`, `DefinitionBoard`, `ConditionKeys`, `DefinitionExtras`, `board-change.ts`) to edit `EntryIR`; delete `grid-text.ts`, `header-text.ts`, `header-requirement.ts`; backfill active D1 rows to v2 while leaving historical v1 revisions immutable. | Full vitest + Playwright editor round-trip tests (including viewing/comparing/adopting legacy v1 revisions). |
| **Phase 5** *(Python `mito-context` & Cleanup)* | Switch `mito-context/scripts/lib/shogi/{castle,strategy,progress}.py` to the `shogi_formation` PyO3 wheel; delete `json.ts` `tsOnlyConstraint` workaround and legacy TS matcher duplicates (`match.ts`, `scan.ts`, `encode.ts`). | All `mito-context` pytest suites (`test_castle.py`, `test_strategy.py`, `test_progress.py`) green; single Rust runtime verified across all 3 repos. |
