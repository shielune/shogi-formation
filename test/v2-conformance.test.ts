// 定義 DSL v2 の意味 (docs/dsl-v2.md §5 §6) が、WASM を通して文書どおりに出るか。
//
// 棋譜は平手からの合法な手だけを使い、全部読まれたことを毎回確かめる。升は定義視点の
// 「筋 段」(76 = 7六)。USI の 7g7f は 77 → 76。

import { beforeAll, describe, expect, test } from 'bun:test'
import {
  type CatalogIR,
  type CatalogKind,
  type DiagnosticCode,
  loadV2Runtime,
  type ProgressReport,
  V2Engine,
  V2Error,
  type V2GameResult,
  type V2Runtime,
  type V2ScanOptions,
  type V2Side,
} from '../src/v2/index.ts'

let runtime: V2Runtime

beforeAll(async () => {
  runtime = await loadV2Runtime()
})

const moves = (text: string) => (text === '' ? [] : text.split(' '))

/** 筋 段の升に駒を書いた 9x9 の盤面 */
function grid(cells: Readonly<Record<string, string>>): string {
  let out = ''
  for (let rank = 1; rank <= 9; rank += 1) {
    const row = Array.from({ length: 9 }, (_, i) => cells[`${9 - i}${rank}`] ?? '.')
    out += `${row.join(' ')}\n`
  }
  return out
}

/** `=== name:` の節。`body` はヘッダの行、`cells` があれば盤面を付ける */
function def(name: string, body: readonly string[], cells?: Readonly<Record<string, string>>) {
  const head = [`=== name: ${name}`, ...body].join('\n')
  return cells === undefined ? `${head}\n` : `${head}\n\n${grid(cells)}`
}

function source(kind: CatalogKind, definitions: readonly string[]): CatalogIR | string {
  if (definitions.length === 0) return { schemaVersion: 2, kind, entries: [] }
  return `version: 2\nkind: ${kind}\n\n${definitions.join('\n')}`
}

function engineFor(strategies: readonly string[], castles: readonly string[] = []): V2Engine {
  const engine = new V2Engine(runtime)
  engine.compile(source('castle', castles), source('strategy', strategies))
  return engine
}

function scan(engine: V2Engine, game: string, options?: V2ScanOptions): V2GameResult {
  const list = moves(game)
  const result = engine.scanGame(list, options)
  expect(result.legalPlies).toBe(list.length)
  return result
}

type Hit = [name: string, side: V2Side, ply: number]

/** 戦法と囲いを合わせた検出 */
function hits(result: V2GameResult): Hit[] {
  return [...result.strategies.events, ...result.castles.events].map(
    (e): Hit => [e.name, e.side, e.ply],
  )
}

/** 1 回きりの走査 */
function run(strategies: readonly string[], game: string, options?: V2ScanOptions): Hit[] {
  const engine = engineFor(strategies)
  const result = hits(scan(engine, game, options))
  engine.dispose()
  return result
}

/** 定義 1 つの検出を `陣営@手数` にする */
function when(body: readonly string[], game: string, cells?: Readonly<Record<string, string>>) {
  return run([def('甲', body, cells)], game)
    .map(([, side, ply]) => `${side}@${ply}`)
    .sort()
}

describe('where:', () => {
  test('own static rook: each side reads it from its own seat', () => {
    expect(when(['where: R in files 1..4'], '7g7f 3c3d')).toEqual(['black@1', 'white@2'])
  })

  test('own ranging rook for black', () => {
    expect(when(['where: R in files 5..9'], '2h6h')).toEqual(['black@1'])
  })

  test('own ranging rook for white is rotated', () => {
    expect(when(['where: R in files 5..9'], '7g7f 8b4b')).toEqual(['white@2'])
  })

  test('opponent static rook', () => {
    expect(when(['where: r in files 6..9'], '7g7f 3c3d')).toEqual(['black@1', 'white@2'])
  })

  test('opponent ranging rook is seen at the next move of the watching side', () => {
    expect(when(['where: r in files 1..5'], '7g7f 8b4b 2g2f')).toEqual(['black@3'])
  })

  test('moverOnly: false sees the opponent move at once', () => {
    const hit = run([def('甲', ['where: r in files 1..5'])], '7g7f 8b4b', { moverOnly: false })
    expect(hit).toEqual([['甲', 'black', 2]])
  })

  test('a box limits files and ranks together', () => {
    const box = ['where: R in files 5..8, rank 8']
    expect(when(box, '2h6h')).toEqual(['black@1'])
    expect(when(box, '2h3h')).toEqual([])
  })

  test('board means anywhere on the board, never the hand', () => {
    const game = '7g7f 3c3d 8h2b+ 3a2b'
    expect(when(['ply: min 4', 'where: B in board'], game)).toEqual([])
    expect(when(['where: B in board'], game)).toEqual(['black@1', 'white@2'])
  })

  test('a promoted piece is a different piece', () => {
    const game = '7g7f 3c3d 8h2b+'
    expect(when(['where: +B in board'], game)).toEqual(['black@3'])
    expect(when(['ply: min 3', 'where: B in board'], game)).toEqual([])
    expect(when(['ply: min 3', 'where: [B +B] in files 1..4'], game)).toEqual(['black@3'])
  })

  test('several regions are all required', () => {
    const both = ['where: R in files 5..9', 'where: K in files 1..4']
    expect(when(both, '2h6h 3c3d')).toEqual([])
    expect(when(both, '2h6h 3c3d 5i4h')).toEqual(['black@3'])
  })
})

describe('named OR groups', () => {
  const gold = { '78': '?1:G', '58': '?1:G' }

  test('any one square of the group is enough', () => {
    expect(when([], '6i7h', gold)).toEqual(['black@1'])
    expect(when([], '4i5h', gold)).toEqual(['black@1'])
    expect(when([], '7g7f', gold)).toEqual([])
  })

  test('the white side reads the group rotated', () => {
    expect(when([], '7g7f 4a3b', gold)).toEqual(['white@2'])
  })

  test('separate groups are all required', () => {
    const cells = { '78': '?1:G', '58': '?1:G', '68': '?9:S', '48': '?9:S' }
    expect(when([], '6i7h 3c3d 7i6h', cells)).toEqual(['black@3'])
  })

  test('a group may list several pieces and use any-piece tokens', () => {
    expect(when([], '6i7h', { '78': '?2:[GS]', '68': '?2:[GS]' })).toEqual(['black@1'])
    expect(when([], '6i7h', { '78': '?3:*', '58': '?3:*' })).toEqual(['black@1'])
  })
})

describe('symmetric opponent tokens', () => {
  test('~ matches any opponent piece, from either seat', () => {
    expect(when([], '7g7f 3c3d 2g2f', { '34': '~' })).toEqual(['black@3', 'white@2'])
  })

  test('[gs] matches only an opponent gold or silver', () => {
    expect(when([], '7g7f 4a3b 2g2f', { '32': '[gs]' })).toEqual(['black@3'])
    expect(when([], '7g7f 4a5b 2g2f', { '32': '[gs]' })).toEqual([])
  })

  test('[!gs] accepts empty squares and other pieces but not an opponent gold or silver', () => {
    const cells = { '31': '[!gs]' }
    expect(when([], '7g7f', cells)).toEqual([])
    // 3一の銀が出れば空く
    expect(when([], '7g7f 3a4b 2g2f', cells)).toContain('black@3')
  })

  test('[!GS] is satisfied by an opponent piece on the square', () => {
    expect(when([], '7g7f', { '31': '[!GS]' })).toContain('black@1')
    expect(when([], '7g7f', { '39': '[!GS]' })).toEqual([])
  })

  test('_ and * look at emptiness and own pieces', () => {
    expect(when([], '7g7f', { '77': '_' })).toEqual(['black@1'])
    expect(when([], '7g7f', { '76': '*' })).toEqual(['black@1'])
    expect(when([], '7g7f', { '34': '*' })).toEqual([])
  })

  test('lowercase exact pieces are the opponent', () => {
    expect(when([], '7g7f 3c3d 2g2f', { '34': 'p', '76': 'P' })).toEqual(['black@3', 'white@2'])
  })
})

describe('hand:', () => {
  const exchange = '7g7f 3c3d 8h2b+ 3a2b 2g2f'
  const pawns = '2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f'

  test('own hand', () => {
    expect(when(['hand: B'], exchange)).toEqual(['black@3', 'white@4'])
  })

  test('opponent hand', () => {
    expect(when(['hand: b'], exchange)).toEqual(['black@5', 'white@4'])
  })

  test('both hands at once', () => {
    expect(when(['hand: B b'], exchange)).toEqual(['black@5', 'white@4'])
  })

  test('a count is a lower bound', () => {
    expect(when(['hand: P'], pawns)).toEqual(['black@9', 'white@8'])
    expect(when(['hand: P*2'], pawns)).toEqual(['black@11', 'white@12'])
    expect(when(['hand: P*3'], pawns)).toEqual([])
  })
})

describe('unmoved:', () => {
  const silver = ['unmoved: S 79']

  test('holds while the piece has never left', () => {
    expect(when(silver, '7g7f 3c3d')).toEqual(['black@1', 'white@2'])
  })

  test('a piece that left and came back does not count', () => {
    expect(when(silver, '7i6h 3c3d 6h7i')).toEqual(['white@2'])
  })

  test('holds for an opponent piece too', () => {
    const rook = ['ply: min 3', 'unmoved: r 82']
    expect(when(rook, '7g7f 3c3d 2g2f')).toEqual(['black@3'])
    expect(when(rook, '7g7f 8b4b 2g2f')).toEqual([])
  })

  test('a square another piece passed through stays touched', () => {
    // 2八の飛が動いて戻る
    expect(when(['unmoved: R 28'], '2h6h 3c3d 6h2h')).toEqual(['white@2'])
  })
})

describe('path:', () => {
  const rook = ['path: R 28 -> 68 -> 78']

  test('the same piece visits the squares in order', () => {
    expect(when(rook, '2h6h 3c3d 6h7h')).toEqual(['black@3'])
  })

  test('other squares may come between the steps', () => {
    expect(when(rook, '2h6h 3c3d 6h2h 8c8d 2h7h')).toEqual(['black@5'])
  })

  test('the wrong order never completes', () => {
    expect(when(rook, '2h7h 3c3d 7h6h')).toEqual([])
  })

  test('completion stays after the piece moves on', () => {
    const path = ['path: R 58', 'ply: min 3']
    expect(when(path, '2h5h 3c3d 5h2h')).toEqual(['black@3'])
  })

  test('a + step requires the promoted form', () => {
    const horse = ['path: B 88 -> 22+']
    expect(when(horse, '7g7f 3c3d 8h2b+')).toEqual(['black@3'])
    expect(when(horse, '7g7f 3c3d 8h2b')).toEqual([])
  })

  test('a step without + also counts the move that promotes on arrival', () => {
    expect(when(['path: B 88 -> 22'], '7g7f 3c3d 8h2b+')).toEqual(['black@3'])
  })

  test('a dropped piece does not inherit the captured piece trajectory', () => {
    const drop = '7g7f 3c3d 8h2b+ 3a2b B*5e'
    expect(when(['path: B 88 -> 55'], drop)).toEqual([])
    // 同じ 1 枚が直に行けば踏める
    expect(when(['path: B 88 -> 55'], '7g7f 3c3d 8h5e')).toEqual(['black@3'])
    // 打った駒も、1 段だけの道は着いたことになる
    expect(when(['path: B 55'], drop)).toEqual(['black@5'])
  })

  test('an opponent path is read from the watching side', () => {
    expect(when(['path: r 82 -> 42'], '7g7f 8b4b 2g2f')).toEqual(['black@3'])
    expect(when(['path: r 82 -> 42'], '2h6h 3c3d')).toEqual(['white@2'])
  })

  test('several paths are all required', () => {
    const both = ['path: R 28 -> 68', 'path: S 79 -> 78']
    expect(when(both, '2h6h 3c3d')).toEqual([])
    expect(when(both, '2h6h 3c3d 7i7h')).toEqual(['black@3'])
  })
})

describe('no_drop:', () => {
  const drop = '7g7f 3c3d 8h2b+ 3a2b B*5e'
  const pawns = '2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f P*2e'

  test('a required square filled by a drop is refused', () => {
    expect(when([], drop, { '55': 'B' })).toEqual(['black@5'])
    expect(when(['no_drop: true'], drop, { '55': 'B' })).toEqual([])
  })

  test('the same square filled by a move is accepted', () => {
    expect(when(['no_drop: true'], '7g7f 3c3d 8h5e', { '55': 'B' })).toEqual(['black@3'])
  })

  test('a region held only by a dropped piece is refused', () => {
    expect(when(['ply: min 5', 'where: B in board'], drop)).toEqual(['black@5'])
    expect(when(['ply: min 5', 'no_drop: true', 'where: B in board'], drop)).toEqual([])
  })

  test('a region is satisfied by any undropped witness despite another dropped piece', () => {
    const only = ['ply: min 11', 'where: P in rank 5']
    expect(when(only, pawns)).toEqual(['black@11'])
    expect(when([...only, 'no_drop: true'], pawns)).toEqual([])
    const witness = ['ply: min 11', 'no_drop: true', 'where: P in ranks 5..7']
    expect(when(witness, pawns)).toEqual(['black@11'])
  })

  test('a named OR group also needs an undropped witness', () => {
    const cells = { '55': '?1:B', '45': '?1:B' }
    expect(when([], drop, cells)).toEqual(['black@5'])
    expect(when(['no_drop: true'], drop, cells)).toEqual([])
  })
})

describe('bishop_exchange:', () => {
  const immediate = '7g7f 3c3d 8h2b+ 3a2b 2g2f'
  const gap3 = '7g7f 3c3d 8h2b+ 8c8d 2g2f 3a2b'
  const gap5 = '7g7f 3c3d 8h2b+ 8c8d 2g2f 8d8e 2f2e 3a2b'
  const bx = (rule: string, game: string) => when([`bishop_exchange: ${rule}`], game)

  test('self and opponent name the side that took first', () => {
    expect(bx('self', immediate)).toEqual(['black@5'])
    expect(bx('opponent', immediate)).toEqual(['white@4'])
  })

  test('any matches both sides', () => {
    expect(bx('any', immediate)).toEqual(['black@5', 'white@4'])
  })

  test('the default window is 3 plies', () => {
    expect(bx('any', gap3)).toEqual(['white@6'])
    expect(bx('any', gap5)).toEqual([])
  })

  test('recapture_within widens or removes the window', () => {
    expect(bx('any, recapture_within 5', gap5)).toEqual(['white@8'])
    expect(bx('any, recapture_within 4', gap5)).toEqual([])
    expect(bx('any, recapture_within any', gap5)).toEqual(['white@8'])
  })

  test('max_ply bounds the recapture', () => {
    expect(bx('any, max_ply 3', immediate)).toEqual([])
    expect(bx('any, max_ply 4', immediate)).toEqual(['black@5', 'white@4'])
  })

  test('never fails once both bishops have been taken', () => {
    const never = ['ply: min 4', 'bishop_exchange: never']
    expect(when(never, immediate)).toEqual([])
    expect(when(never, gap5)).toEqual(['black@5', 'white@4'])
  })

  test('never with max_ply ignores a later exchange', () => {
    const never = ['ply: min 4', 'bishop_exchange: never, max_ply 3']
    expect(when(never, immediate)).toEqual(['black@5', 'white@4'])
  })

  test('one captured bishop is not an exchange', () => {
    expect(bx('any', '7g7f 3c3d 8h2b+')).toEqual([])
  })
})

describe('igyoku: and evaluate:', () => {
  const outbreak = '7g7f 3c3d 8h2b+ 8c8d 2b1a 5a5b 5i5h'
  const kingFirst = '5i5h 3c3d 7g7f 8c8d 8h2b+ 8d8e 2b1a'

  test('igyoku: true is checked on every move unless evaluate says otherwise', () => {
    expect(when(['igyoku: true'], '7g7f 3c3d 5i5h')).toEqual(['black@1', 'white@2'])
  })

  test('igyoku: false fires when the king moves before the fight', () => {
    expect(when(['igyoku: false'], '5i5h 3c3d')).toEqual(['black@1'])
  })

  test('a king moving after the outbreak still counts as igyoku', () => {
    expect(when(['igyoku: true', 'evaluate: game_end'], outbreak)).toEqual(['black@5', 'white@5'])
    expect(when(['igyoku: false', 'evaluate: game_end'], outbreak)).toEqual([])
  })

  test('a king that moved first is not igyoku', () => {
    expect(when(['igyoku: true', 'evaluate: game_end'], kingFirst)).toEqual(['white@7'])
    expect(when(['igyoku: false', 'evaluate: game_end'], kingFirst)).toEqual(['black@7'])
  })

  test('game_end is independent of igyoku and records the last ply without a fight', () => {
    expect(when(['evaluate: game_end', 'where: R in files 5..9'], '2h6h 3c3d 7g7f')).toEqual([
      'black@3',
    ])
  })

  test('game_end looks only at the final position', () => {
    const final = ['evaluate: game_end', 'where: R in files 5..9']
    expect(when(final, '2h6h 3c3d 6h2h')).toEqual([])
  })

  test('a fallback castle is suppressed only for the side that has another castle', () => {
    const fallback = def('居玉', ['role: fallback', 'evaluate: game_end', 'igyoku: true'])
    const real = def('右囲い', ['where: G in file 7'])
    const engine = engineFor([], [fallback, real])
    expect(hits(scan(engine, '6i7h 3c3d'))).toEqual([
      ['右囲い', 'black', 1],
      ['居玉', 'white', 2],
    ])
    engine.dispose()
  })
})

describe('finish:', () => {
  const exchange = '7g7f 3c3d 8h2b+'

  test('origin and destination', () => {
    expect(when(['finish: 28 > 68'], '2h6h')).toEqual(['black@1'])
    expect(when(['finish: 38 > 68'], '2h6h')).toEqual([])
  })

  test('the finishing move is rotated for white', () => {
    expect(when(['finish: 28 > 68'], '7g7f 8b4b')).toEqual(['white@2'])
  })

  test('promotion and captured piece', () => {
    expect(when(['finish: 88 > 22 + x B'], exchange)).toEqual(['black@3'])
    expect(when(['finish: 22 x [!P]'], exchange)).toEqual(['black@3'])
    expect(when(['finish: 22 x R'], exchange)).toEqual([])
  })

  test('x * needs a capture and x _ forbids one', () => {
    expect(when(['finish: 22 x *'], exchange)).toEqual(['black@3'])
    expect(when(['finish: 22 x _'], exchange)).toEqual([])
    expect(when(['finish: 76 x _'], '7g7f')).toEqual(['black@1'])
  })

  test('drop matches only a drop', () => {
    expect(when(['finish: 55 drop'], '7g7f 3c3d 8h2b+ 3a2b B*5e')).toEqual(['black@5'])
    expect(when(['finish: 55 drop'], '7g7f 3c3d 8h5e')).toEqual([])
  })

  test('a list is any one of the moves', () => {
    expect(when(['finish: 28 > 68, 28 > 58'], '2h5h')).toEqual(['black@1'])
  })
})

describe('variant:', () => {
  const two = [
    '=== name: 甲',
    '',
    '--- variant: 四間',
    'where: R in file 6',
    '--- variant: 中飛車',
    'where: R in file 5',
    '',
  ].join('\n')

  test('any variant establishes, and the event names which', () => {
    const engine = engineFor([two])
    expect(scan(engine, '2h6h').strategies.events.map((e) => e.variantIndex)).toEqual([0])
    expect(scan(engine, '2h5h').strategies.events.map((e) => e.variantIndex)).toEqual([1])
    expect(scan(engine, '2h3h').strategies.events).toEqual([])
    engine.dispose()
  })

  test('a definition establishes once, at the first variant to hold', () => {
    const engine = engineFor([two])
    const result = scan(engine, '2h6h 3c3d 6h5h')
    expect(result.strategies.events.map((e) => [e.ply, e.variantIndex])).toEqual([[1, 0]])
    engine.dispose()
  })

  test('shared constraints apply to every variant', () => {
    const shared = two.replace('=== name: 甲\n', '=== name: 甲\nply: min 3\n')
    expect(run([shared], '2h6h 3c3d 7g7f')).toEqual([['甲', 'black', 3]])
  })

  test('variant ply windows are separate', () => {
    const text = [
      '=== name: 甲',
      '',
      '--- variant: 早い',
      'ply: max 1',
      'where: R in file 6',
      '--- variant: 遅い',
      'ply: min 5',
      'where: R in file 6',
      '',
    ].join('\n')
    expect(run([text], '7g7f 3c3d 2h6h 8c8d 2g2f')).toEqual([['甲', 'black', 5]])
  })
})

describe('requires: and excludes:', () => {
  const parent = def('親', ['where: R in files 5..9'])
  const child = def('子', ['requires: 親'], { '76': 'P' })

  test('a shape that appears before its prerequisite establishes when the prerequisite does', () => {
    // events は (手数, 役割, 詳しさ, id) の順
    expect(run([child, parent], '7g7f 3c3d 2h6h')).toEqual([
      ['子', 'black', 3],
      ['親', 'black', 3],
    ])
    expect(run([child, parent], '7g7f 3c3d 2g2f')).toEqual([])
  })

  test('the prerequisite stays established after its shape is gone', () => {
    const late = def('子', ['requires: 親', 'ply: min 5'], { '76': 'P' })
    expect(run([parent, late], '2h6h 3c3d 6h2h 8c8d 7g7f')).toEqual([
      ['親', 'black', 1],
      ['子', 'black', 5],
    ])
  })

  test('a chain written in reverse order establishes within one ply', () => {
    const chain = [
      def('丙', ['requires: 乙']),
      def('乙', ['requires: 甲']),
      def('甲', ['where: R in file 6']),
    ]
    expect(run(chain, '2h6h').map(([name, , ply]) => `${name}@${ply}`).sort()).toEqual([
      '丙@1',
      '乙@1',
      '甲@1',
    ])
  })

  test('opponent. looks at the other side', () => {
    const counter = def('対', ['requires: opponent.親', 'where: R in files 1..4'])
    expect(run([parent, counter], '7g7f 8b4b 2g2f')).toEqual([
      ['親', 'white', 2],
      ['対', 'black', 3],
    ])
  })

  test('any. accepts either side', () => {
    const either = def('両', ['requires: any.親'])
    const found = run([parent, either], '7g7f 8b4b 2g2f')
    expect(found).toContainEqual(['両', 'black', 3])
    expect(found).toContainEqual(['両', 'white', 2])
  })

  test('a requirement across catalogs', () => {
    const guarded = def('戦', ['requires: castle:囲', 'where: R in files 5..9'])
    const wall = def('囲', ['where: G in file 7'])
    const engine = engineFor([guarded], [wall])
    expect(hits(scan(engine, '2h6h 3c3d'))).toEqual([])
    expect(hits(scan(engine, '2h6h 3c3d 6i7h'))).toEqual([
      ['戦', 'black', 3],
      ['囲', 'black', 3],
    ])
    engine.dispose()
  })

  test('a castle may require the opponent strategy', () => {
    const wall = def('対振り', ['requires: opponent.strategy:親', 'where: K in file 5'])
    const engine = engineFor([parent], [wall])
    expect(hits(scan(engine, '7g7f 8b4b 2g2f'))).toEqual([
      ['親', 'white', 2],
      ['対振り', 'black', 3],
    ])
    engine.dispose()
  })

  test('excludes: blocks once the target has established, even in the same ply', () => {
    const other = def('非', ['excludes: 親'], { '76': 'P' })
    // 後手は飛車を振っていないので、後手の「非」は成立する
    expect(run([other, parent], '2h6h 3c3d 7g7f')).toEqual([
      ['親', 'black', 1],
      ['非', 'white', 2],
    ])
    const same = def('非', ['excludes: 親', 'where: R in file 6'])
    expect(run([same, parent], '2h6h')).toEqual([['親', 'black', 1]])
  })

  test('excludes: does not undo what established earlier', () => {
    const other = def('非', ['excludes: 親'], { '76': 'P' })
    expect(run([other, parent], '7g7f 3c3d 2h6h')).toEqual([
      ['非', 'black', 1],
      ['非', 'white', 2],
      ['親', 'black', 3],
    ])
  })

  test('game_end definitions see the live prerequisites', () => {
    const end = def('終', ['requires: 親', 'evaluate: game_end'])
    expect(run([end, parent], '2h6h 3c3d 7g7f')).toContainEqual(['終', 'black', 3])
  })
})

describe('refines, role and selectMainTag', () => {
  /** 先手の代表の札と、events の名前の並びと、rankedTags */
  function tags(definitions: readonly string[], game: string, kind: CatalogKind = 'strategy') {
    const engine =
      kind === 'strategy' ? engineFor(definitions) : engineFor([], definitions)
    const result = scan(engine, game, { ranked: true })
    const catalog = kind === 'strategy' ? result.strategies : result.castles
    engine.dispose()
    return {
      main: catalog.mainTags.black?.name,
      events: catalog.events.filter((e) => e.side === 'black').map((e) => e.name),
      ranked: catalog.rankedTags?.black.map((e) => e.name),
    }
  }

  const rook = 'where: R in file 6'

  test('a refinement supersedes its target but the event log keeps both', () => {
    expect(tags([def('A', [rook]), def('B', [rook, 'refines: A'])], '2h6h')).toEqual({
      main: 'B',
      events: ['B', 'A'],
      ranked: ['B'],
    })
  })

  test('supersession is transitive across an unestablished middle', () => {
    const found = tags(
      [
        def('A', [rook]),
        def('B', ['refines: A', 'where: R in file 5']),
        def('C', [rook, 'refines: B']),
      ],
      '2h6h',
    )
    expect(found.ranked).toEqual(['C'])
    expect(found.events).toEqual(['C', 'A'])
  })

  test('refines: neither gates nor requires', () => {
    const found = tags(
      [def('親', ['where: R in file 5']), def('子', [rook, 'refines: 親'])],
      '2h6h',
    )
    expect(found.events).toEqual(['子'])
  })

  test('role beats refines depth', () => {
    const found = tags(
      [
        def('基', ['role: motif', rook]),
        def('深', ['role: motif', 'refines: 基', rook]),
        def('戦', [rook]),
      ],
      '2h6h',
    )
    expect(found.ranked).toEqual(['戦', '深'])
  })

  test('refines depth beats an earlier ply', () => {
    const found = tags(
      [
        def('早', ['ply: max 1'], { '28': 'R' }),
        def('基', [rook]),
        def('深', [rook, 'refines: 基']),
      ],
      '7g7f 3c3d 2h6h',
    )
    expect(found.ranked).toEqual(['深', '早'])
  })

  test('an earlier ply beats a later one at the same rank', () => {
    const found = tags([def('後', [rook]), def('先', [], { '76': 'P' })], '7g7f 3c3d 2h6h')
    expect(found.main).toBe('先')
    expect(found.events).toEqual(['先', '後'])
  })

  test('the id breaks a full tie, whatever the file order', () => {
    const found = tags(
      [def('一', ['id: b-second', rook]), def('二', ['id: a-first', rook])],
      '2h6h',
    )
    expect(found.ranked).toEqual(['二', '一'])
  })

  test('castle roles rank complete over transitional over fallback', () => {
    const wall = 'where: G in file 7'
    const found = tags(
      [
        def('代', ['role: fallback', wall]),
        def('途', ['role: transitional', wall]),
        def('完', [wall]),
      ],
      '6i7h',
      'castle',
    )
    expect(found.ranked).toEqual(['完', '途', '代'])
    expect(found.main).toBe('完')
  })

  test('belongs_to neither gates nor ranks, and groups never establish', () => {
    const found = tags(
      [
        def('分類', ['group: true']),
        def('A', [rook, 'belongs_to: 分類']),
        def('B', [rook]),
      ],
      '2h6h',
    )
    expect(found.events).toEqual(['A', 'B'])
    expect(found.ranked).toEqual(['A', 'B'])
  })

  test('both catalogs pick their own main tag', () => {
    const engine = engineFor([def('戦', [rook])], [def('囲', ['where: K in file 5'])])
    const result = scan(engine, '2h6h')
    expect(result.strategies.mainTags.black?.name).toBe('戦')
    expect(result.castles.mainTags.black?.name).toBe('囲')
    engine.dispose()
  })
})

describe('inspectProgress', () => {
  function inspect(
    definitions: readonly string[],
    game: string,
    side: V2Side = 'black',
    exclude?: number[],
  ): readonly ProgressReport[] {
    const engine = engineFor(definitions)
    const list = moves(game)
    const reports = engine.inspectProgress(list, list.length, side, exclude)
    engine.dispose()
    return reports
  }

  const only = (definition: string, game: string, side: V2Side = 'black') => {
    const [report] = inspect([definition], game, side)
    if (report === undefined) throw new Error('no report')
    return report
  }

  test('one missing region that a single move fills is one_away', () => {
    expect(only(def('甲', ['where: R in file 6']), '')).toEqual({
      defId: 0,
      kind: 'strategy',
      id: '甲',
      name: '甲',
      variantIndex: 0,
      matchedCount: 0,
      totalCount: 1,
      oneAway: true,
      missing: [{ kind: 'region', regionIndex: 0 }],
    })
  })

  test('a satisfied variant misses nothing and is not one_away', () => {
    const report = only(def('甲', ['where: R in file 6']), '2h6h')
    expect(report).toMatchObject({ matchedCount: 1, totalCount: 1, oneAway: false, missing: [] })
  })

  test('two changes that need two moves are not one_away', () => {
    const report = only(def('甲', [], { '76': 'P', '26': 'P' }), '')
    expect(report).toMatchObject({ matchedCount: 0, totalCount: 2, oneAway: false })
    expect(report.missing).toHaveLength(2)
  })

  test('a missing cell carries the board square and the expectation', () => {
    const report = only(def('甲', [], { '76': 'P' }), '')
    expect(report.oneAway).toBe(true)
    expect(report.missing).toEqual([
      {
        kind: 'cell',
        square: { file: 7, rank: 6 },
        expected: { kind: 'pieces', owner: 'self', pieces: ['P'], negated: false },
        notDropped: false,
      },
    ])
  })

  test('for white the square is rotated onto the board', () => {
    const report = only(def('甲', [], { '76': 'P' }), '7g7f', 'white')
    expect(report.oneAway).toBe(true)
    expect(report.missing[0]).toMatchObject({ kind: 'cell', square: { file: 3, rank: 4 } })
  })

  test('the side not to move is asked as if the opponent passed', () => {
    expect(only(def('甲', ['where: R in file 4']), '', 'white').oneAway).toBe(true)
  })

  test('missing hand pieces report need and have', () => {
    const report = only(def('甲', ['hand: P*2']), '')
    expect(report.missing).toEqual([
      { kind: 'hand', owner: 'self', piece: 'P', need: 2, have: 0 },
    ])
    expect(report.oneAway).toBe(false)
  })

  test('a capture that fills the hand is one_away', () => {
    expect(only(def('甲', ['hand: B']), '7g7f 3c3d').oneAway).toBe(true)
  })

  test('missing prerequisites name the target and the side', () => {
    const reports = inspect(
      [def('親', ['where: R in file 6']), def('子', ['requires: 親, opponent.親, any.親'])],
      '',
    )
    expect(reports[1]?.missing).toEqual([
      { kind: 'prerequisite', targetDefId: 0, side: 'black' },
      { kind: 'prerequisite', targetDefId: 0, side: 'white' },
      { kind: 'prerequisite', targetDefId: 0, side: 'any' },
    ])
  })

  test('one_away counts a prerequisite that the same move establishes', () => {
    const reports = inspect(
      [def('親', ['where: R in file 6']), def('子', ['requires: 親'])],
      '',
    )
    expect(reports.map((r) => r.oneAway)).toEqual([true, true])
  })

  test('an established exclusion is reported and can no longer be one_away', () => {
    const reports = inspect(
      [def('親', ['where: R in file 6']), def('非', ['excludes: 親'], { '76': 'P' })],
      '2h6h 3c3d',
    )
    expect(reports[1]).toMatchObject({
      oneAway: false,
      missing: [{ kind: 'cell' }, { kind: 'excluded', targetDefId: 0, side: 'black' }],
    })
  })

  test('history conditions are reported one by one', () => {
    const report = only(
      def('甲', [
        'ply: min 9',
        'igyoku: false',
        'bishop_exchange: any',
        'unmoved: R 28',
        'path: R 58',
        'finish: 58 > 68',
      ]),
      '2h6h',
    )
    expect(report.missing).toEqual([
      { kind: 'ply', min: 9, max: null },
      { kind: 'finish' },
      { kind: 'unmoved', index: 0 },
      { kind: 'path', index: 0 },
      { kind: 'igyoku', expected: false },
      { kind: 'bishop_exchange' },
    ])
    expect(report).toMatchObject({ matchedCount: 0, totalCount: 6, oneAway: false })
  })

  test('no_drop marks the cell expectation', () => {
    const report = only(def('甲', ['no_drop: true'], { '55': 'B' }), '')
    expect(report.missing[0]).toMatchObject({ kind: 'cell', notDropped: true })
  })

  test('every variant is reported separately', () => {
    const two = [
      '=== name: 甲',
      '',
      '--- variant: 四間',
      'where: R in file 6',
      '--- variant: 袖',
      'where: R in file 3',
      '',
    ].join('\n')
    expect(inspect([two], '').map((r) => [r.variantIndex, r.oneAway])).toEqual([
      [0, true],
      [1, true],
    ])
  })

  test('excludeIds skips definitions', () => {
    const definitions = [def('甲', ['where: R in file 6']), def('乙', ['where: R in file 5'])]
    expect(inspect(definitions, '', 'black', [0]).map((r) => r.name)).toEqual(['乙'])
    expect(inspect(definitions, '', 'black', [0, 1])).toEqual([])
  })

  test('an earlier ply of a longer game can be inspected', () => {
    const engine = engineFor([def('甲', ['where: R in file 6'])])
    const game = moves('2h6h 3c3d')
    expect(engine.inspectProgress(game, 0, 'black')[0]?.matchedCount).toBe(0)
    expect(engine.inspectProgress(game, 1, 'black')[0]?.matchedCount).toBe(1)
    engine.dispose()
  })

  test('a ply beyond the game, a bad ply or a bad side throws', () => {
    const engine = engineFor([def('甲', ['where: R in file 6'])])
    expect(() => engine.inspectProgress(['2h6h'], 2, 'black')).toThrow('only 1 legal plies')
    for (const ply of [-1, 1.5, 0x10000, Number.NaN]) {
      expect(() => engine.inspectProgress(['2h6h'], ply, 'black')).toThrow(V2Error)
    }
    expect(() => engine.inspectProgress([], 0, 'gote' as V2Side)).toThrow(V2Error)
    expect(() => engine.inspectProgress([], 0, 'black', [-1])).toThrow(V2Error)
    engine.dispose()
  })
})

describe('diagnostics', () => {
  /** カタログの本文を読み、指摘の番号を返す */
  const codes = (definitions: readonly string[], kind: CatalogKind = 'strategy') =>
    runtime
      .parseAndValidateCatalog(source(kind, definitions) as string)
      .diagnostics.map((d) => d.code)

  const R6 = 'where: R in file 6'

  const CASES: ReadonlyArray<readonly [DiagnosticCode, string, readonly string[]]> = [
    ['E000', 'an unknown header', [def('甲', ['nonsense: 1', R6])]],
    ['E001', 'three rooks', [def('甲', [], { '28': 'R', '38': 'R', '48': 'R' })]],
    ['E002', 'two pawns on a file', [def('甲', [], { '75': 'P', '76': 'P' })]],
    ['E003', 'a pawn on the last rank', [def('甲', [], { '71': 'P' })]],
    ['E004', 'an empty ply window', [def('甲', ['ply: min 5, max 3', R6])]],
    ['E005', 'a king in hand', [def('甲', ['hand: K'])]],
    ['E006', 'a dangling reference', [def('甲', ['refines: 居ない', R6])]],
    [
      'E007',
      'a cycle',
      [def('甲', ['refines: 乙', R6]), def('乙', ['refines: 甲', R6])],
    ],
    [
      'E008',
      'a group as a prerequisite',
      [def('分', ['group: true']), def('甲', ['requires: 分', R6])],
    ],
    ['E009', 'a finish that empties a required square', [def('甲', ['finish: 28 > 68'], { '28': 'R' })]],
    ['E010', 'an all-dot grid', [def('甲', [R6], {})]],
    ['E011', 'a group with a condition', [def('分', ['group: true', R6])]],
    ['E012', 'a duplicate scalar header', [def('甲', ['ply: 3', 'ply: 4', R6])]],
    ['E013', 'an inconsistent OR group', [def('甲', [], { '78': '?1:G', '68': '?1:S' })]],
    ['E014', 'a single-square OR group', [def('甲', [], { '78': '?1:G' })]],
    ['E015', 'a mixed-case alternation', [def('甲', [], { '78': '[Gs]' })]],
    [
      'E016',
      'a prerequisite that comes too late',
      [def('親', ['ply: min 12', R6]), def('子', ['ply: max 10', 'requires: 親', R6])],
    ],
    ['W001', 'a path that always holds', [def('甲', ['path: R 28'])]],
    ['W002', 'unmoved: on a square the piece never starts on', [def('甲', ['unmoved: R 55'])]],
    ['W003', 'a lone variant block', [`=== name: 甲\n\n--- variant: 唯一\n${R6}\n`]],
    ['W004', 'a region the grid already implies', [def('甲', [R6], { '68': 'R' })]],
    ['W005', 'no constraint at all', [def('甲', [])]],
  ]

  for (const [code, label, definitions] of CASES) {
    test(`${code}: ${label}`, () => {
      const found = runtime.parseAndValidateCatalog(source('strategy', definitions) as string)
      const matching = found.diagnostics.filter((d) => d.code === code)
      expect(found.diagnostics.map((d) => d.code)).toContain(code)
      const severity = code.startsWith('W') ? 'warning' : 'error'
      for (const diagnostic of matching) {
        expect(diagnostic.severity).toBe(severity)
        expect(diagnostic.message).not.toBe('')
        expect(diagnostic.definition).not.toBeNull()
        expect(diagnostic.span?.line).toBeGreaterThan(3)
      }
      if (severity === 'warning') {
        expect(found.diagnostics.every((d) => d.severity === 'warning')).toBe(true)
        expect(found.ir).not.toBeNull()
        engineFor(definitions).dispose()
      } else {
        expect(() => engineFor(definitions)).toThrow(code)
      }
    })
  }

  test('every documented code has a case', () => {
    const covered = new Set(CASES.map(([code]) => code))
    expect(covered.size).toBe(22)
  })

  test('a clean definition has no diagnostics', () => {
    expect(codes([def('甲', [R6])])).toEqual([])
  })

  test('the span points at the offending header', () => {
    const [found] = runtime.parseAndValidateCatalog(
      source('strategy', [def('甲', [R6, 'ply: min 5, max 3'])]) as string,
    ).diagnostics
    expect(found).toMatchObject({
      code: 'E004',
      catalog: 'strategy',
      definition: '甲',
      variant: null,
      span: { line: 6, column: 6, length: 12 },
    })
  })

  test('a diagnostic inside a variant names it', () => {
    const text = `=== name: 甲\n\n--- variant: 良\n${R6}\n--- variant: 悪\nply: min 5, max 3\n`
    const [found] = runtime.parseAndValidateCatalog(
      source('strategy', [text]) as string,
    ).diagnostics
    expect(found).toMatchObject({ code: 'E004', variant: '悪' })
  })

  test('several problems are all reported at once', () => {
    const found = codes([
      def('甲', ['ply: min 5, max 3', R6]),
      def('乙', ['hand: K']),
      def('丙', ['refines: 居ない', R6]),
    ])
    expect(new Set(found)).toEqual(new Set<DiagnosticCode>(['E004', 'E005', 'E006']))
  })

  test('E009: a drop finish cannot satisfy a no_drop square', () => {
    expect(codes([def('甲', ['no_drop: true', 'finish: 33 drop'], { '33': 'S' })])).toContain(
      'E009',
    )
  })

  test('E015: role of the wrong catalog, unpromotable + and unmoved conflicts', () => {
    expect(codes([def('甲', ['role: complete', R6])])).toContain('E015')
    expect(codes([def('甲', ['path: G 69 -> 33+'])])).toContain('E015')
    expect(codes([def('甲', ['unmoved: R 28'], { '28': 'G' })])).toContain('E015')
  })

  test('v1-only headers are refused with a hint', () => {
    for (const header of ['parent: 甲', 'side: ibisha', 'visited: R 2 8', 'priority: 1']) {
      const found = runtime.parseAndValidateCatalog(
        source('strategy', [def('甲', [header, R6])]) as string,
      )
      expect(found.ir).toBeNull()
      expect(found.diagnostics[0]?.message).toContain('removed in v2')
    }
  })

  test('IR input is validated the same way, without spans', () => {
    const { ir } = runtime.parseAndValidateCatalog(
      source('strategy', [def('甲', ['ply: min 5, max 3', R6])]) as string,
    )
    const found = runtime.parseAndValidateCatalog(JSON.stringify(ir))
    expect(found.diagnostics.map((d) => [d.code, d.span])).toEqual([['E004', null]])
    expect(found.ir).toEqual(ir)
  })

  test('a single definition cannot report cross-definition errors', () => {
    const found = runtime.parseAndValidateSingle(def('甲', ['requires: 居ない']), 'strategy')
    expect(found.diagnostics).toEqual([])
  })
})
