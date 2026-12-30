// 同梱の WASM に、定義 DSL v2 の関数が載っていて、文書どおりに呼べるか。
// 走査の中身は rust/ の試験 (素朴な照らし方との突き合わせ) が見ている。

import { describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { encodeGames } from '../src/wasm/encode.ts'
import { SCANNER_WASM_BASE64 } from '../src/wasm/scanner.gen.ts'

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

type Event = { defId: number; name: string; side: string; ply: number; variantIndex: number }
type Catalog = { events: Event[]; mainTags: { black: Event | null; white: Event | null } }
type Entry = {
  name: string
  belongsTo: string[]
  refines?: string[]
  requires?: { target: string }[]
}
type Ir = { kind: string; entries: Entry[] }

const { instance } = await WebAssembly.instantiate(Buffer.from(SCANNER_WASM_BASE64, 'base64'))
const wasm = instance.exports as unknown as V2Exports

/** 引数を線形メモリに写して呼び、返す前に全部解放する */
function call(run: (...at: [ptr: number, len: number][]) => number, ...inputs: Uint8Array[]) {
  const buffers = inputs.map((bytes): [number, number] => {
    const ptr = wasm.alloc(bytes.byteLength)
    new Uint8Array(wasm.memory.buffer).set(bytes, ptr)
    return [ptr, bytes.byteLength]
  })
  const status = run(...buffers)
  for (const [ptr, len] of buffers) wasm.dealloc(ptr, len)
  const out = new Uint8Array(wasm.memory.buffer, wasm.v2_out_ptr(), wasm.v2_out_len())
  return { status, text: new TextDecoder().decode(out) }
}

const utf8 = (text: string) => new TextEncoder().encode(text)
const bytesOf = (view: ArrayBufferView) =>
  new Uint8Array(view.buffer, view.byteOffset, view.byteLength)

const at = (buffers: [number, number][], i: number): [number, number] => {
  const buffer = buffers[i]
  if (buffer === undefined) throw new Error(`no buffer ${i}`)
  return buffer
}

function compile(castles: string, strategies: string): number {
  const { status, text } = call(
    (...b) => wasm.v2_compile_engine(...at(b, 0), ...at(b, 1)),
    utf8(castles),
    utf8(strategies),
  )
  if (status === 0) throw new Error(text)
  return status
}

function scan(handle: number, games: string[][], options = '') {
  const { moves, lengths } = encodeGames(games)
  const { status, text } = call(
    (...b) =>
      wasm.v2_scan_games(handle, ...at(b, 0), at(b, 1)[0], games.length, ...at(b, 2)),
    bytesOf(moves),
    bytesOf(lengths),
    utf8(options),
  )
  expect(status).toBe(0)
  return JSON.parse(text) as {
    games: { legalPlies: number; castles: Catalog; strategies: Catalog }[]
  }
}

const parseV1 = (file: string, kind: number) => {
  const text = readFileSync(join(import.meta.dir, '..', 'data', file), 'utf8')
  const result = call((...b) => wasm.v2_parse_v1_to_ir(...at(b, 0), kind), utf8(text))
  expect(result.status).toBe(0)
  return JSON.parse(result.text) as {
    ir: Ir
    advisories: unknown[]
    diagnostics: { code: string; severity: string; definition: string }[]
  }
}

describe('v2 の WASM', () => {
  test('v1 のカタログを移し、壊れた 3 定義を除けば走査できる', () => {
    const castles = parseV1('castles.txt', 1)
    const strategies = parseV1('strategies.txt', 2)
    const errors = [...castles.diagnostics, ...strategies.diagnostics]
      .filter((diagnostic) => diagnostic.severity === 'error')
      .map((diagnostic) => `${diagnostic.code} ${diagnostic.definition}`)
    expect(errors.sort()).toEqual(['E001 陽動振り飛車', 'E006 新型雁木', 'E016 戸辺流4→3戦法'])

    const broken = new Set(errors.map((error) => error.slice(5)))
    const strip = ({ ir }: { ir: Ir }) =>
      JSON.stringify({
        ...ir,
        entries: ir.entries
          .filter((entry) => !broken.has(entry.name))
          .map((entry) => ({
            ...entry,
            belongsTo: entry.belongsTo.filter((name) => !broken.has(name)),
            ...(entry.refines && { refines: entry.refines.filter((name) => !broken.has(name)) }),
            ...(entry.requires && {
              requires: entry.requires.filter(({ target }) => !broken.has(target)),
            }),
          })),
      })
    const handle = compile(strip(castles), strip(strategies))
    const usis =
      '7g7f 3c3d 2g2f 5c5d 3i4h 5d5e 5i6h 8b5b 6h7h 5a6b 7i6h 6b7b 4i5h 7b8b 2f2e 2b3c 6h7g 5e5f 5g5f 5b5f 6g6f 5f5a 6f6e 3a4b 7g6f 4b5c 4h5g 7a7b 5h6g 5c5d'.split(
        ' ',
      )
    const [first, empty] = scan(handle, [usis, []]).games
    expect(first?.legalPlies).toBe(30)
    expect(first?.castles.events.map(({ name, side, ply }) => [name, side, ply])).toContainEqual([
      '片美濃囲い',
      'white',
      28,
    ])
    expect(empty?.legalPlies).toBe(0)
    expect(empty?.strategies.events).toEqual([])
    wasm.v2_free_engine(handle)
  })

  const strategies = `version: 2
kind: strategy

=== name: 四間飛車
where: R in file 6

=== name: 角道止め四間
refines: 四間飛車
requires: 四間飛車

. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . P . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
`
  const castles = 'version: 2\nkind: castle\n\n=== name: 囲い\nwhere: K in files 1..3\n'

  test('本文と IR と正規の本文を行き来する', () => {
    const parsed = call((...b) => wasm.v2_parse_and_validate(...at(b, 0), 0), utf8(strategies))
    expect(parsed.status).toBe(0)
    const { ir, diagnostics } = JSON.parse(parsed.text) as { ir: Ir; diagnostics: unknown[] }
    expect(diagnostics).toEqual([])
    const formatted = call((...b) => wasm.v2_format(...at(b, 0)), utf8(JSON.stringify(ir)))
    expect(formatted).toEqual({ status: 0, text: strategies })
  })

  test('走査して代表の札を選び、あと 1 手を答える', () => {
    const handle = compile(castles, strategies)
    const usis = ['7g7f', '3c3d', '2h6h', '8c8d', '6g6f']
    const [game] = scan(handle, [usis], '{"ranked":true}').games
    expect(game?.strategies.events.map(({ name, ply }) => [name, ply])).toEqual([
      ['四間飛車', 3],
      ['角道止め四間', 5],
    ])
    expect(game?.strategies.mainTags.black?.name).toBe('角道止め四間')
    expect(game?.strategies.mainTags.white).toBeNull()

    const progress = call(
      (...b) => wasm.v2_inspect_progress(handle, ...at(b, 0), 4, 0, ...at(b, 1)),
      bytesOf(encodeGames([usis]).moves),
      utf8('{"exclude":[1]}'),
    )
    expect(progress.status).toBe(0)
    const reports = JSON.parse(progress.text) as { name: string; oneAway: boolean }[]
    expect(reports.map(({ name, oneAway }) => [name, oneAway])).toEqual([
      ['囲い', false],
      ['角道止め四間', true],
    ])
    wasm.v2_free_engine(handle)
  })

  test('誤りは status と error で返る', () => {
    const { status, text } = call((...b) => wasm.v2_format(...at(b, 0)), utf8('{}'))
    expect(status).toBe(1)
    expect(typeof (JSON.parse(text) as { error: unknown }).error).toBe('string')
  })
})
