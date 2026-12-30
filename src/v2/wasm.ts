/**
 * WASM の v2 の関数 (rust/src/v2/wasm_api.rs) の薄い包み。線形メモリへの出し入れと、
 * UTF-8 の JSON の読み書きだけを持つ。照合の中身はすべて Rust にある。
 *
 * 出力域は次に v2 の関数を呼ぶと書き換わるので、呼んだ直後に文字列へ写す。
 */

import { encodeGames } from '../wasm/encode.ts'
import { SCANNER_WASM_BASE64 } from '../wasm/scanner.gen.ts'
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
  V2ScanOptions,
  V2ScanResult,
} from './types.ts'

interface V2Exports {
  readonly memory: WebAssembly.Memory
  alloc(len: number): number
  dealloc(ptr: number, len: number): void
  v2_parse_and_validate(ptr: number, len: number, kind: number): number
  v2_format(ptr: number, len: number): number
  v2_parse_v1_to_ir(ptr: number, len: number, kind: number): number
  v2_compile_engine(aPtr: number, aLen: number, bPtr: number, bLen: number): number
  v2_free_engine(handle: number): void
  v2_scan_games(
    handle: number,
    movesPtr: number,
    movesLen: number,
    lensPtr: number,
    games: number,
    optionsPtr: number,
    optionsLen: number,
  ): number
  v2_inspect_progress(
    handle: number,
    movesPtr: number,
    movesLen: number,
    ply: number,
    side: number,
    optionsPtr: number,
    optionsLen: number,
  ): number
  v2_out_ptr(): number
  v2_out_len(): number
}

/** カタログは IR でも v2 の本文でもよい */
export type CatalogSource = CatalogIR | string

export interface CompiledEngine {
  /** 0 は作れなかった (誤りは `diagnostics`) */
  readonly handle: number
  readonly definitions: readonly V2Definition[]
  readonly diagnostics: readonly Diagnostic[]
}

/** WASM が status 1 で返した失敗 (本文の誤りではなく、呼び方の誤り) */
export class V2Error extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'V2Error'
  }
}

const KIND_CODE: Readonly<Record<CatalogKind, number>> = { castle: 1, strategy: 2 }

/** 1 回の scan に渡す局数の上限。出力の JSON が際限なく膨らまないよう分けて回す */
const CHUNK_GAMES = 1000

const encoder = new TextEncoder()
const decoder = new TextDecoder()

function kindCode(kind: CatalogKind): number {
  const code = KIND_CODE[kind]
  if (code === undefined) throw new V2Error(`unknown catalog kind ${String(kind)}`)
  return code
}

function bytesOf(view: ArrayBufferView): Uint8Array {
  return new Uint8Array(view.buffer, view.byteOffset, view.byteLength)
}

function sourceBytes(source: CatalogSource): Uint8Array {
  return encoder.encode(typeof source === 'string' ? source : JSON.stringify(source))
}

/** 組み立て済みの WASM 1 つ。loadV2Runtime で作る */
export class V2Runtime {
  readonly #exports: V2Exports

  constructor(exports: WebAssembly.Instance['exports']) {
    this.#exports = exports as unknown as V2Exports
  }

  parseAndValidateCatalog(dsl: string): V2ParseResult<CatalogIR> {
    return this.#parse(dsl, 0)
  }

  parseAndValidateSingle(dsl: string, kind: CatalogKind): V2ParseResult<EntryIR> {
    return this.#parse(dsl, kindCode(kind))
  }

  formatCatalog(ir: CatalogIR): string {
    return this.#format(ir)
  }

  formatEntry(ir: EntryIR): string {
    return this.#format(ir)
  }

  parseV1ToIR(v1Dsl: string, kind: CatalogKind): MigrationResult {
    const code = kindCode(kind)
    const [status, text] = this.#call(
      [encoder.encode(v1Dsl)],
      ([ptr, len]) => this.#exports.v2_parse_v1_to_ir(ptr, len, code),
    )
    return unwrap(status, text)
  }

  /** 両方のカタログを合わせた検証。走査器は作ってすぐ捨てる */
  validateLinked(castles: CatalogIR, strategies: CatalogIR): readonly Diagnostic[] {
    const compiled = this.compile(castles, strategies)
    this.free(compiled.handle)
    return compiled.diagnostics
  }

  /** 走査器を作る。使い終えたら free(handle) する。ふつうは V2Engine を使う */
  compile(castles: CatalogSource, strategies: CatalogSource): CompiledEngine {
    const [handle, text] = this.#call(
      [sourceBytes(castles), sourceBytes(strategies)],
      ([castlesPtr, castlesLen], [strategiesPtr, strategiesLen]) =>
        this.#exports.v2_compile_engine(castlesPtr, castlesLen, strategiesPtr, strategiesLen),
    )
    const out = JSON.parse(text) as Omit<CompiledEngine, 'handle'>
    return { handle, definitions: out.definitions, diagnostics: out.diagnostics }
  }

  free(handle: number): void {
    if (handle !== 0) this.#exports.v2_free_engine(handle)
  }

  scanGames(
    handle: number,
    games: readonly (readonly string[])[],
    options: V2ScanOptions = {},
  ): V2ScanResult {
    const optionBytes = encoder.encode(
      JSON.stringify({ moverOnly: options.moverOnly, ranked: options.ranked }),
    )
    const results: V2GameResult[] = []
    // 0 局でも 1 回は呼び、捨てた handle を見逃さない
    let start = 0
    do {
      const chunk = games.slice(start, start + CHUNK_GAMES)
      const { moves, lengths } = encodeGames(chunk)
      const [status, text] = this.#call(
        [moves, bytesOf(lengths), optionBytes],
        ([movesPtr, movesLen], [lensPtr], [optionsPtr, optionsLen]) =>
          this.#exports.v2_scan_games(
            handle,
            movesPtr,
            movesLen,
            lensPtr,
            chunk.length,
            optionsPtr,
            optionsLen,
          ),
      )
      for (const game of unwrap<V2ScanResult>(status, text).games) results.push(game)
      start += CHUNK_GAMES
    } while (start < games.length)
    return { games: results }
  }

  inspectProgress(
    handle: number,
    moves: readonly string[],
    ply: number,
    side: number,
    exclude: readonly number[],
    moverOnly: boolean | undefined,
  ): readonly ProgressReport[] {
    const [status, text] = this.#call(
      [encodeGames([moves]).moves, encoder.encode(JSON.stringify({ exclude, moverOnly }))],
      ([movesPtr, movesLen], [optionsPtr, optionsLen]) =>
        this.#exports.v2_inspect_progress(
          handle,
          movesPtr,
          movesLen,
          ply,
          side,
          optionsPtr,
          optionsLen,
        ),
    )
    return unwrap(status, text)
  }

  #parse<T>(dsl: string, kind: number): V2ParseResult<T> {
    const [status, text] = this.#call([encoder.encode(dsl)], ([ptr, len]) =>
      this.#exports.v2_parse_and_validate(ptr, len, kind),
    )
    return unwrap(status, text)
  }

  #format(ir: CatalogIR | EntryIR): string {
    const [status, text] = this.#call([encoder.encode(JSON.stringify(ir))], ([ptr, len]) =>
      this.#exports.v2_format(ptr, len),
    )
    // 成功の出力は JSON ではなく本文そのもの
    if (status !== 0) unwrap(status, text)
    return text
  }

  /** 引数を線形メモリに写して呼び、戻り値と出力域を返す */
  #call<const T extends readonly Uint8Array[]>(
    inputs: T,
    run: (...at: { [K in keyof T]: [ptr: number, len: number] }) => number,
  ): [result: number, out: string] {
    const exports = this.#exports
    const buffers: [ptr: number, len: number][] = []
    try {
      for (const input of inputs) {
        const ptr = exports.alloc(input.byteLength)
        if (ptr === 0) throw new V2Error('WASM alloc failed')
        buffers.push([ptr, input.byteLength])
        // alloc でメモリが伸びると以前の buffer は切り離されるので、毎回取り直す
        new Uint8Array(exports.memory.buffer).set(input, ptr)
      }
      const result = run(...(buffers as { [K in keyof T]: [number, number] }))
      const ptr = exports.v2_out_ptr()
      const out = new Uint8Array(exports.memory.buffer, ptr, exports.v2_out_len())
      return [result, decoder.decode(out)]
    } finally {
      for (const [ptr, len] of buffers) exports.dealloc(ptr, len)
    }
  }
}

function unwrap<T>(status: number, text: string): T {
  const value = JSON.parse(text) as unknown
  if (status !== 0) throw new V2Error((value as { error: string }).error)
  return value as T
}

let loading: Promise<V2Runtime> | undefined

/**
 * 同梱の WASM を組み立てる。2 回目以降は同じものを返す。
 * ブラウザの主スレッドでは 4KB を超える同期コンパイルが断られるので、非同期で組む。
 */
export function loadV2Runtime(): Promise<V2Runtime> {
  loading ??= instantiate().catch((error: unknown) => {
    loading = undefined
    throw error
  })
  return loading
}

async function instantiate(): Promise<V2Runtime> {
  const module = await WebAssembly.compile(decodeBase64(SCANNER_WASM_BASE64))
  const instance = await WebAssembly.instantiate(module, {})
  return new V2Runtime(instance.exports)
}

function decodeBase64(text: string): Uint8Array<ArrayBuffer> {
  const binary = atob(text)
  const bytes = new Uint8Array(binary.length)
  for (let k = 0; k < binary.length; k += 1) bytes[k] = binary.charCodeAt(k)
  return bytes
}
