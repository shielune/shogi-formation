/**
 * 定義 DSL v2 の型。IR は docs/dsl-v2.md §4.1、指摘は §5、走査と進み具合の形は
 * rust/src/v2/wasm_api.rs が書き出す JSON をそのまま写したもの。
 */

export type SchemaVersion = 2
export type CatalogKind = 'castle' | 'strategy'
export type SideScope = 'self' | 'opponent' | 'any'
export type PieceOwner = 'self' | 'opponent'

export type StrategyRole = 'opening' | 'motif'
export type CastleRole = 'complete' | 'transitional' | 'fallback'
export type FormationRole = StrategyRole | CastleRole

/** 升。`file` は 1..9 (右から左)、`rank` は 1..9 (上から下)。IR では常に定義視点 (先手視点) */
export type SquareIR = { readonly file: number; readonly rank: number }

export type PieceCode =
  | 'P'
  | 'L'
  | 'N'
  | 'S'
  | 'G'
  | 'B'
  | 'R'
  | 'K'
  | '+P'
  | '+L'
  | '+N'
  | '+S'
  | '+B'
  | '+R'

/** 持駒になる駒種 */
export type HandPieceCode = 'P' | 'L' | 'N' | 'S' | 'G' | 'B' | 'R'

export interface CatalogIR {
  readonly schemaVersion: SchemaVersion
  readonly kind: CatalogKind
  readonly entries: readonly EntryIR[]
}

export type EntryIR = GroupIR | FormationIR

/** 分類の節。検出も前提の判定もしない */
export interface GroupIR {
  readonly entryType: 'group'
  readonly id: string
  readonly name: string
  readonly aliases: readonly string[]
  readonly belongsTo: readonly string[]
  readonly note: string | null
}

export interface FormationIR {
  readonly entryType: 'formation'
  readonly id: string
  readonly name: string
  readonly aliases: readonly string[]
  readonly note: string | null
  readonly belongsTo: readonly string[]
  readonly role: FormationRole
  readonly refines: readonly string[]
  readonly requires: readonly RefPredicateIR[]
  readonly excludes: readonly RefPredicateIR[]
  readonly evaluate: 'on_move' | 'game_end'
  /** すべての変化に掛かる条件 */
  readonly shared: ConstraintSetIR
  /** どれか 1 つが成り立てばよい形。空にはならない */
  readonly variants: readonly VariantIR[]
}

export interface RefPredicateIR {
  readonly side: SideScope
  readonly kind: CatalogKind
  readonly target: string
}

export interface VariantIR {
  /** 変化が 1 つだけのときは null */
  readonly label: string | null
  readonly constraints: ConstraintSetIR
  readonly cells: readonly BoardCellIR[]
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
  readonly min: number | null
  readonly max: number | null
}

export interface BishopExchangeIR {
  readonly initiator: 'self' | 'opponent' | 'any' | 'never'
  /** null は限り無し。書かなければ `never` は null、ほかは 3 */
  readonly recaptureWithin: number | null
  readonly maxPly: number | null
}

/** 升に求める中身 (升の位置を除いたもの) */
export type CellMatcherIR =
  | { readonly kind: 'empty' }
  | { readonly kind: 'any_piece'; readonly owner: PieceOwner }
  | {
      readonly kind: 'pieces'
      readonly owner: PieceOwner
      readonly pieces: readonly PieceCode[]
      readonly negated: boolean
    }

export type BoardCellIR = { readonly square: SquareIR } & CellMatcherIR

export interface GridOrGroupIR {
  readonly groupId: number
  readonly owner: PieceOwner
  readonly pieces: readonly PieceCode[] | 'any'
  readonly squares: readonly SquareIR[]
}

export interface RegionIR {
  readonly owner: PieceOwner
  readonly pieces: readonly PieceCode[]
  readonly files: readonly [number, number]
  readonly ranks: readonly [number, number]
}

export interface HandIR {
  readonly owner: PieceOwner
  readonly piece: HandPieceCode
  readonly minCount: number
}

export interface UnmovedIR {
  readonly owner: PieceOwner
  readonly piece: PieceCode
  readonly square: SquareIR
}

export interface PathIR {
  readonly owner: PieceOwner
  readonly pieces: readonly PieceCode[]
  readonly steps: readonly { readonly square: SquareIR; readonly promoted: boolean }[]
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

export type DiagnosticErrorCode =
  | 'E000'
  | 'E001'
  | 'E002'
  | 'E003'
  | 'E004'
  | 'E005'
  | 'E006'
  | 'E007'
  | 'E008'
  | 'E009'
  | 'E010'
  | 'E011'
  | 'E012'
  | 'E013'
  | 'E014'
  | 'E015'
  | 'E016'

export type DiagnosticWarningCode = 'W001' | 'W002' | 'W003' | 'W004' | 'W005'

export type DiagnosticCode = DiagnosticErrorCode | DiagnosticWarningCode

/** 元の本文の 1 行の中の範囲。行も列も 1 始まり */
export interface DiagnosticSpan {
  readonly line: number
  readonly column: number
  readonly length: number
}

export interface Diagnostic {
  readonly code: DiagnosticCode
  readonly severity: 'error' | 'warning'
  readonly catalog: CatalogKind | null
  readonly definition: string | null
  readonly variant: string | null
  /** 元の本文が無い (IR を直に検証した) ときは null */
  readonly span: DiagnosticSpan | null
  readonly message: string
}

export interface V2ParseResult<T> {
  /** 本文が読めなければ null。検証の誤りがあるだけなら IR は返る */
  readonly ir: T | null
  readonly diagnostics: readonly Diagnostic[]
}

export type AdvisoryKind =
  | 'tautological_visited'
  | 'requires_review'
  | 'unresolved_parent'
  | 'gate_through_category'
  | 'priority_dropped'
  | 'side_on_category_dropped'
  | 'multiple_visited'
  | 'bishop_exchange_unbounded'
  | 'igyoku_game_end'
  | 'or_group_is_rectangle'

/** v1 から移したあと、人が見たほうがよい所 */
export interface Advisory {
  readonly kind: AdvisoryKind
  readonly definition: string
  readonly line: number
  readonly message: string
}

export interface MigrationResult {
  readonly ir: CatalogIR | null
  readonly advisories: readonly Advisory[]
  readonly diagnostics: readonly Diagnostic[]
}

export type V2Side = 'black' | 'white'

/** 走査器に読み込んだ定義。`defId` は囲いの項目に続けて戦法の項目に振った番号 */
export interface V2Definition {
  readonly defId: number
  readonly kind: CatalogKind
  readonly id: string
  readonly name: string
}

export interface V2DetectionEvent extends V2Definition {
  readonly side: V2Side
  readonly ply: number
  readonly variantIndex: number
}

export interface V2CatalogScan {
  /** 成立したもの全部。並びは (手数, 役割, 詳しさ, id) */
  readonly events: readonly V2DetectionEvent[]
  readonly mainTags: Readonly<Record<V2Side, V2DetectionEvent | null>>
  /** `ranked: true` のときだけ */
  readonly rankedTags?: Readonly<Record<V2Side, readonly V2DetectionEvent[]>>
}

export interface V2GameResult {
  /** 合法な手の数。不正な手に当たればその手前まで */
  readonly legalPlies: number
  readonly castles: V2CatalogScan
  readonly strategies: V2CatalogScan
}

export interface V2ScanResult {
  readonly games: readonly V2GameResult[]
}

export interface V2ScanOptions {
  /** 指した側だけを照らす (既定 true) */
  readonly moverOnly?: boolean
  /** `rankedTags` も返す (既定 false) */
  readonly ranked?: boolean
}

export type V2ProgressOptions = Pick<V2ScanOptions, 'moverOnly'>

/**
 * 足りない条件。`square` は盤の上の升 (後手から見るときは回したあと)、`expected` の持ち主は
 * 調べた側から見たもの。`index` は共通・変化の順に並べた同じ種類の条件の中の順。
 */
export type MissingCondition =
  | {
      readonly kind: 'cell'
      readonly square: SquareIR
      readonly expected: CellMatcherIR
      readonly notDropped: boolean
    }
  | { readonly kind: 'region'; readonly regionIndex: number }
  | {
      readonly kind: 'hand'
      readonly owner: PieceOwner
      readonly piece: HandPieceCode
      readonly need: number
      readonly have: number
    }
  | { readonly kind: 'prerequisite'; readonly targetDefId: number; readonly side: V2Side | 'any' }
  | { readonly kind: 'excluded'; readonly targetDefId: number; readonly side: V2Side | 'any' }
  | { readonly kind: 'ply'; readonly min: number | null; readonly max: number | null }
  | { readonly kind: 'finish' }
  | { readonly kind: 'unmoved'; readonly index: number }
  | { readonly kind: 'path'; readonly index: number }
  | { readonly kind: 'igyoku'; readonly expected: boolean }
  | { readonly kind: 'bishop_exchange' }

export interface ProgressReport extends V2Definition {
  readonly variantIndex: number
  readonly matchedCount: number
  readonly totalCount: number
  readonly oneAway: boolean
  readonly missing: readonly MissingCondition[]
}
