import { expect, test } from 'bun:test'
import { Color, PieceType, Position } from 'tsshogi'
import type { FormationDefinition } from '../src/index.ts'
import {
  buildMoves,
  detectDefinitions,
  parseDefinitionFile,
  PiecePlacement,
  recordDefinitions,
} from '../src/index.ts'
import { loadScanner } from '../src/wasm/index.ts'

const definitions = [
  { name: '居', placements: [], opponentStyle: 'ibisha' },
  { name: '振', placements: [], opponentStyle: 'furibisha' },
] as const
const grid = Array(9).fill('. . . . . . . . .').join('\n')
test('opponent_style is independent of side and validated', () => {
  const parse = (headers: string) =>
    parseDefinitionFile('=== name: 例\n' + headers + '\n' + grid)[0]
  expect(parse('side: furibisha\nopponent_style: ibisha')).toMatchObject({
    side: 'furibisha',
    opponentStyle: 'ibisha',
  })
  expect(parse('')?.opponentStyle).toBeNull()
  expect(() => parse('opponent_style: invalid')).toThrow(/opponent_style/)
  expect(() =>
    parseDefinitionFile('=== name: 分類\ncategory: true\nopponent_style: ibisha'),
  ).toThrow(/category/)
})

test('only the opposing rook determines the condition, mirrored for White', async () => {
  const opts = { moverOnly: true }
  const usis = ['7g7f', '3c3d', '2h5h', '8b3b', '2g2f']
  const expected = [
    ['居', Color.BLACK, 1],
    ['居', Color.WHITE, 2],
    ['振', Color.WHITE, 4],
    ['振', Color.BLACK, 5],
  ]
  const labels = (hits: ReturnType<typeof recordDefinitions>) =>
    hits.map((h) => [h.definition.name, h.side, h.ply])
  expect(labels(recordDefinitions(definitions, buildMoves(usis), opts))).toEqual(expected)
  const scan = (await loadScanner()).compile(definitions)
  try {
    expect(labels(scan.record(usis, opts))).toEqual(expected)
  } finally {
    scan.release()
  }
})

test.each(['9', '1+r7'])('no unpromoted opposing rook on the board (%s)', (rank) => {
  const position = Position.newBySFEN(`4k4/${rank}/9/9/9/9/9/7R1/4K4 b - 1`)
  if (position === null) throw new Error('invalid test position')
  expect(detectDefinitions(definitions, position, Color.BLACK)).toEqual([])
  expect(detectDefinitions([{ name: '任意', placements: [] }], position, Color.BLACK)).toHaveLength(
    1,
  )
})

const own = [
  { name: '自居', placements: [], side: 'ibisha' },
  { name: '自振', placements: [], side: 'furibisha' },
] as const

/** TS 版と WASM の両方で走査し、同じ答えになることを確かめてから返す */
async function scanBoth(
  definitions: readonly FormationDefinition[],
  usis: readonly string[],
  opts: { moverOnly: boolean },
): Promise<unknown[]> {
  const labels = (hits: ReturnType<typeof recordDefinitions>) =>
    hits.map((h) => [h.definition.name, h.side, h.ply])
  const moves = buildMoves(usis)
  expect(moves).toHaveLength(usis.length)
  const expected = labels(recordDefinitions(definitions, moves, opts))
  const scan = (await loadScanner()).compile(definitions)
  try {
    expect(labels(scan.record(usis, opts))).toEqual(expected)
  } finally {
    scan.release()
  }
  return expected
}

test('side looks only at the own rook, mirrored for White', async () => {
  const usis = ['7g7f', '3c3d', '2h5h', '8b3b', '2g2f', '3b6b']
  expect(await scanBoth(own, usis, { moverOnly: true })).toEqual([
    ['自居', Color.BLACK, 1],
    ['自居', Color.WHITE, 2],
    ['自振', Color.BLACK, 3],
    ['自振', Color.WHITE, 4],
  ])
  await scanBoth(own, usis, { moverOnly: false })
})

test.each([
  ['5R3', ['自居']],
  ['4R4', ['自振']],
  ['5+R3', []],
  ['4+R4', []],
  ['9', []],
] as const)('an own dragon does not satisfy side (%s)', (rank, expected) => {
  const position = Position.newBySFEN(`4k4/9/9/9/${rank}/9/9/9/4K4 b - 1`)
  if (position === null) throw new Error('invalid test position')
  expect(detectDefinitions(own, position, Color.BLACK).map((d) => d.definition.name)).toEqual([
    ...expected,
  ])
})

test('no_drop ignores pieces dropped on the half board that side allows', async () => {
  // 角を換えてから、先手は 4 五 (居飛車側) に、後手は 6 五 (後手の居飛車側) に角を打つ
  const usis = ['7g7f', '3c3d', '8h2b+', '3a2b', 'B*4e', 'B*6e']
  const king = new PiecePlacement(5, 9, PieceType.KING)
  const dropped = new PiecePlacement(4, 5, PieceType.BISHOP)
  const definitions: FormationDefinition[] = [
    { name: '玉', side: 'ibisha', noDrop: true, plyMin: 5, placements: [king] },
    { name: '打', side: 'ibisha', noDrop: true, plyMin: 5, placements: [king, dropped] },
  ]
  for (const moverOnly of [true, false]) {
    const found = await scanBoth(definitions, usis, { moverOnly })
    expect(found).toContainEqual(['玉', Color.BLACK, 5])
    expect(found.map((hit) => (hit as string[])[0])).not.toContain('打')
  }
})

test('finish with side fires only for the mover even when both sides are scanned', async () => {
  // 定義の着地升 3 四と、そこに居る相手の歩は、後手から見ると 7 六の先手の歩。先手の初手
  // ▲7六歩で形も着地升も揃うが、指したのは先手なので後手の成立にはならない
  const definitions: FormationDefinition[] = [
    {
      name: '着',
      side: 'ibisha',
      finishMoves: [{ to: { file: 3, rank: 4 } }],
      placements: [new PiecePlacement(3, 4, PieceType.PAWN, Color.WHITE)],
    },
  ]
  expect(await scanBoth(definitions, ['7g7f', '8c8d', '2g2f'], { moverOnly: false })).toEqual([])
})
