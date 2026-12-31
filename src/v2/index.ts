/**
 * `shogi-formation/v2` — 定義 DSL v2 (docs/dsl-v2.md) の型付きの入口。
 *
 * ```ts
 * const { ir, diagnostics } = await parseAndValidateV2Catalog(text)
 *
 * const engine = await V2Engine.create(castles, strategies) // 誤りがあれば V2CompileError
 * const { games } = engine.scanGames([usis])
 * engine.dispose()
 * ```
 *
 * 単発の関数は WASM を組み立てるので非同期。同じことを同期で呼びたければ
 * `await loadV2Runtime()` して V2Runtime を使う。走査は平手から始まる棋譜だけを扱う。
 */

import type {
  CatalogIR,
  CatalogKind,
  Diagnostic,
  EntryIR,
  MigrationResult,
  ProgressReport,
  V2Definition,
  V2GameResult,
  V2ParseResult,
  V2ProgressOptions,
  V2ScanOptions,
  V2ScanResult,
  V2Side,
} from './types.ts'
import { type CatalogSource, loadV2Runtime, V2Error, type V2Runtime } from './wasm.ts'

export * from './types.ts'
export {
  type CatalogSource,
  type CompiledEngine,
  loadV2Runtime,
  V2Error,
  V2Runtime,
} from './wasm.ts'

export async function parseAndValidateV2Catalog(dsl: string): Promise<V2ParseResult<CatalogIR>> {
  return (await loadV2Runtime()).parseAndValidateCatalog(dsl)
}

/** 1 定義だけの本文 (D1 の `dsl`) を読む。他の定義との関係は見ない */
export async function parseAndValidateV2Single(
  dsl: string,
  kind: CatalogKind,
): Promise<V2ParseResult<EntryIR>> {
  return (await loadV2Runtime()).parseAndValidateSingle(dsl, kind)
}

/** 正規の本文にする。本文に書けない IR は V2Error */
export async function formatV2Catalog(ir: CatalogIR): Promise<string> {
  return (await loadV2Runtime()).formatCatalog(ir)
}

export async function formatV2Entry(ir: EntryIR): Promise<string> {
  return (await loadV2Runtime()).formatEntry(ir)
}

export async function parseV1ToIR(v1Dsl: string, kind: CatalogKind): Promise<MigrationResult> {
  return (await loadV2Runtime()).parseV1ToIR(v1Dsl, kind)
}

/** 囲いと戦法を合わせて検証する (カタログをまたぐ参照と循環も見る) */
export async function validateLinkedIR(
  castles: CatalogIR,
  strategies: CatalogIR,
): Promise<readonly Diagnostic[]> {
  return (await loadV2Runtime()).validateLinked(castles, strategies)
}

export class V2CompileError extends Error {
  /** 警告も含めた全部の指摘 */
  readonly diagnostics: readonly Diagnostic[]

  constructor(diagnostics: readonly Diagnostic[]) {
    const errors = diagnostics.filter((d) => d.severity === 'error')
    const first = errors[0]
    super(
      `failed to compile the v2 catalogs with ${errors.length} error(s)` +
        (first === undefined
          ? ''
          : `: ${first.code} ${first.definition ?? ''} ${first.message}`),
    )
    this.name = 'V2CompileError'
    this.diagnostics = diagnostics
  }
}

const SIDE_CODE: Readonly<Record<V2Side, number>> = { black: 0, white: 1 }

/** 囲いと戦法をつないだ走査器。使い終えたら dispose() する (`using` も使える) */
export class V2Engine {
  readonly #runtime: V2Runtime
  #handle = 0
  #definitions: readonly V2Definition[] = []
  #disposed = false

  constructor(runtime: V2Runtime) {
    this.#runtime = runtime
  }

  /** WASM を組み立て、2 つのカタログを読み込んだ走査器を返す */
  static async create(castles: CatalogSource, strategies: CatalogSource): Promise<V2Engine> {
    const engine = new V2Engine(await loadV2Runtime())
    engine.compile(castles, strategies)
    return engine
  }

  /**
   * カタログを読み込み、警告を返す。誤りがあれば V2CompileError を投げ、前に読み込んだものは
   * そのまま残る。
   */
  compile(castles: CatalogSource, strategies: CatalogSource): readonly Diagnostic[] {
    this.#assertAlive()
    const compiled = this.#runtime.compile(castles, strategies)
    if (compiled.handle === 0) throw new V2CompileError(compiled.diagnostics)
    this.#runtime.free(this.#handle)
    this.#handle = compiled.handle
    this.#definitions = compiled.definitions
    return compiled.diagnostics
  }

  /** `defId` の順の定義 */
  get definitions(): readonly V2Definition[] {
    return this.#definitions
  }

  get disposed(): boolean {
    return this.#disposed
  }

  /** 棋譜 (USI の指し手の列) をまとめて走査する */
  scanGames(
    games: readonly (readonly string[])[],
    options: V2ScanOptions = {},
  ): V2ScanResult {
    return this.#runtime.scanGames(this.#compiled(), games, options)
  }

  scanGame(moves: readonly string[], options: V2ScanOptions = {}): V2GameResult {
    const [game] = this.scanGames([moves], options).games
    if (game === undefined) throw new V2Error('the scanner returned no game')
    return game
  }

  /**
   * `ply` 手目を指したあとの局面で、`side` から見た全部の変化の進み具合を返す。
   * `excludeIds` は飛ばす `defId`。`ply` まで合法な手が続かなければ V2Error。
   */
  inspectProgress(
    moves: readonly string[],
    ply: number,
    side: V2Side,
    excludeIds: readonly number[] = [],
    options: V2ProgressOptions = {},
  ): readonly ProgressReport[] {
    const code = SIDE_CODE[side]
    if (code === undefined) throw new V2Error(`side must be "black" or "white", got ${String(side)}`)
    // u32 の引数は JS 側で丸められるので、ここで断る
    if (!Number.isInteger(ply) || ply < 0 || ply > 0xffff) {
      throw new V2Error(`ply ${ply} is out of range`)
    }
    return this.#runtime.inspectProgress(
      this.#compiled(),
      moves,
      ply,
      code,
      excludeIds,
      options.moverOnly,
    )
  }

  /** 何度呼んでもよい */
  dispose(): void {
    this.#runtime.free(this.#handle)
    this.#handle = 0
    this.#definitions = []
    this.#disposed = true
  }

  [Symbol.dispose](): void {
    this.dispose()
  }

  #assertAlive(): void {
    if (this.#disposed) throw new V2Error('this V2Engine was disposed')
  }

  #compiled(): number {
    this.#assertAlive()
    if (this.#handle === 0) throw new V2Error('this V2Engine has no compiled catalogs')
    return this.#handle
  }
}
