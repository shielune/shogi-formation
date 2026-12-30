/**
 * 戦法定義 (data/strategies.txt) の回帰テスト。締めた条件が、実戦の手順で狙いどおりに
 * 効くかを見る。棋譜はほとんどが実戦の途中まで。どれも TS 版と WASM の両方で走査し、
 * 同じ答えになることも併せて確かめる。
 */
import { describe, expect, test } from 'bun:test'
import { Color, PieceType, Position } from 'tsshogi'
import type { FormationDefinition } from '../src/definition.ts'
import { orderDetections } from '../src/order.ts'
import { PieceInSquares, PiecePlacement } from '../src/requirements.ts'
import { buildMoves } from '../src/scan.ts'
import { detectStrategies, findStrategy, KNOWN_STRATEGIES, recordStrategies } from '../src/strategy.ts'
import { loadScanner } from '../src/wasm/index.ts'

const compiled = (await loadScanner()).compile(KNOWN_STRATEGIES)

type Side = 'black' | 'white'

/** 片側の成立を `名前@手数` で、主タグから順に返す。 */
function tags(usi: string, side: Side): string[] {
  const list = usi.split(' ')
  const moves = buildMoves(list)
  expect(moves).toHaveLength(list.length)
  const found = recordStrategies(moves)
  const show = (all: typeof found): string[] =>
    all.map((d) => `${d.definition.name}/${d.side}@${d.ply}`)
  expect(show(compiled.record(list, { moverOnly: true, requireParent: true }))).toEqual(show(found))
  const color = side === 'black' ? Color.BLACK : Color.WHITE
  return orderDetections(
    found.filter((d) => d.side === color),
    KNOWN_STRATEGIES,
  ).map((d) => `${d.definition.name}@${d.ply}`)
}

const names = (usi: string, side: Side): string[] =>
  tags(usi, side).map((tag) => tag.slice(0, tag.lastIndexOf('@')))

/** 手順の後ろに手待ち (後手・先手の順) を足して、手数だけを進める。 */
const wait = (usi: string, pairs: number, cycle: readonly string[]): string =>
  [usi, ...Array.from({ length: pairs * 2 }, (_, k) => cycle[k % cycle.length])].join(' ')

describe('矢倉', () => {
  test('5 手目▲7七銀から 6 七の歩を保留する現代矢倉は、先後とも成立する', () => {
    const game =
      '7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 2g2f 3a4b 2f2e 4b3c 3i3h 4a3b 3h2g 5c5d 2g2f 2b3a 5g5f 6b5c 6i7h'
    expect(tags(game, 'black')).toContain('矢倉@19')
    expect(tags(game, 'white')).toContain('矢倉@14')
  })

  test.each([
    [
      '金矢倉',
      '7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a4b 6i7h 4a3b 5i6i 5a4a 4i5h 6a5b 6h7g 4b3c 8h7i 2b3a 3g3f 4c4d 5h6g',
    ],
    [
      '土居矢倉',
      '7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 2g2f 3a4b 2f2e 4b3c 3i4h 4a3b 4i5h 5a4a 6g6f 6a5b 8h7i 7c7d 6i7h 5c5d 5i6i 2b3a 5g5f 3a6d 7h6g 4c4d 6i7h',
    ],
    [
      '天野矢倉',
      '7g7f 3c3d 6g6f 8c8d 7i6h 8d8e 6h7g 7a6b 3i4h 5c5d 5g5f 3a4b 4i5h 4a3b 5i6h 5a4a 6h7h 7c7d 5h6g 6b5c 8h7i 6c6d 3g3f 8a7c 3f3e 3d3e 7i3e 4a3a 3e4f 6a6b 6i6h',
    ],
  ])('%s でも成立する', (_, game) => {
    expect(names(game, 'black')).toContain('矢倉')
  })

  test('銀矢倉は矢倉で、▲6七銀と上がっても雁木にはならない', () => {
    const found = names(
      '7g7f 3c3d 6g6f 8c8d 7i6h 7a6b 2g2f 3a4b 3i4h 4a3b 4i5h 6a5b 6i7h 4c4d 2f2e 2b3c 5g5f 4b4c 5i6i 7c7d 8h7i 6c6d 6h7g 6b6c 3g3f 8a7c 7i4f 8d8e 4h5g 5c5d 6i7i 5a4a 9g9f 9c9d 1g1f 1c1d 5g6h 3c4b 4f3g 8b8a 6h6g',
      'black',
    )
    expect(found).toContain('矢倉')
    expect(found).not.toContain('雁木戦法')
  })

  test('角換わりの銀 (▲7七銀 / △3三銀) では成立しない', () => {
    const game =
      '2g2f 8c8d 7g7f 8d8e 8h7g 3c3d 7i8h 2b7g+ 8h7g 3a2b 3i3h 2b3c 6i7h 4a3b 4g4f 4c4d 6g6f'
    expect(names(game, 'white')).toContain('角換わり')
    for (const side of ['black', 'white'] as const) {
      expect(names(game, side)).not.toContain('矢倉')
    }
  })

  test('四間飛車の▲7七銀では成立しない', () => {
    const found = names('7g7f 3c3d 6g6f 8c8d 2h6h 7a6b 7i7h 5a4b 7h7g 4b3b 6i7h', 'black')
    expect(found).toContain('四間飛車')
    expect(found).not.toContain('矢倉')
    expect(found).not.toContain('雁木戦法')
  })
})

describe('雁木戦法', () => {
  test('四間飛車の▲6七銀では、▲7八金を添えても成立しない', () => {
    const found = names('7g7f 3c3d 6g6f 8c8d 2h6h 8d8e 8h7g 7a6b 7i7h 5a4b 7h6g 4b3b 6i7h', 'black')
    expect(found).toContain('四間飛車')
    expect(found).not.toContain('雁木戦法')
    expect(found).not.toContain('矢倉')
  })

  test('浮き飛車 (2 六) の雁木でも成立する', () => {
    const game =
      '7g7f 8c8d 2g2f 4a3b 2f2e 8d8e 8h7g 7a6b 6i7h 6a5b 7i6h 5c5d 2e2d 2c2d 2h2d P*2c 2d5d 6b5c 5d5f 3a4b 5f2f 4c4d 3i4h 4b4c 6g6f 5a4a 4i5h 7c7d 6h6g'
    expect(tags(game, 'black')).toContain('雁木戦法@29')
  })

  test('▲4八飛と回った雁木でも成立する', () => {
    expect(names('7g7f 8c8d 6g6f 3c3d 7i6h 7a6b 6h6g 5c5d 2h4h 5d5e 6i7h', 'black')).toContain(
      '雁木戦法',
    )
  })
})

describe('ウソ矢倉', () => {
  test('矢倉に見せてから飛車を振った手で成立し、主タグになる', () => {
    expect(tags('7g7f 8c8d 6g6f 8d8e 7i6h 3c3d 6h7g 7a6b 2h6h', 'black')).toEqual([
      'ウソ矢倉@9',
      '四間飛車@9',
    ])
  })

  test('▲2六歩まで突いてから振っても成立する', () => {
    expect(
      tags('7g7f 8c8d 6g6f 3c3d 2g2f 8d8e 7i6h 7a6b 6h7g 4a3b 2h6h', 'black'),
    ).toEqual(['ウソ矢倉@11', '四間飛車@11'])
  })

  test('飛車を振らない普通の矢倉では成立しない', () => {
    const found = names(
      '7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a4b 6i7h 4a3b 5i6i 5a4a 4i5h 6a5b 6h7g',
      'black',
    )
    expect(found).toContain('矢倉')
    expect(found).not.toContain('ウソ矢倉')
  })
})

describe('腰掛け銀', () => {
  test.each([
    [
      '角換わり腰掛け銀',
      '7g7f 3c3d 2g2f 2b8h+ 7i8h 3a4b 5i6h 4b3c 3i4h 8b2b 6h7h 5a6b 9g9f 2c2d 4g4f 5c5d 4h4g 3c4d 8g8f 2a3c 3g3f 4a4b 2i3g 2b2a 2h2i 7c7d 4i4h 7a7b 8h8g 8c8d 7h8h 7b8c 6i7h 6a7b 4g5f',
      35,
    ],
    [
      '角換わり腰掛け銀旧型',
      '7g7f 3c3d 2g2f 2b8h+ 7i8h 3a4b 3i4h 4b3c 4g4f 5a4b 4h4g 4b3b 3g3f 7a7b 2i3g 6c6d 4i5h 7b6c 4g5f',
      19,
    ],
  ])('同じ手で立っても、主タグは %s のまま', (name, game, ply) => {
    const found = tags(game, 'black')
    expect(found[0]).toBe(`${name}@${ply}`)
    expect(found).toContain(`腰掛け銀@${ply}`)
  })

  test('角を換えていなければ、同じ形でも角換わり腰掛け銀旧型ではない', () => {
    const game =
      '2g2f 3c3d 7g7f 4c4d 3i4h 6a5b 4g4f 5b4c 4h4g 5c5d 5i6h 7a6b 4i5h 4a3b 2f2e 2b3c 3g3f 5a4a 2i3g 3a4b 4g5f'
    expect(tags(game, 'black')).toEqual(['腰掛け銀@21'])
  })

  test.each([
    [
      '右四間飛車@11',
      13,
      '7g7f 3c3d 6g6f 8c8d 3i4h 7a6b 4g4f 5a4b 4h4g 4b3b 2h4h 6a5b 4g5f',
    ],
    [
      '対振り持久戦@15',
      17,
      '7g7f 3c3d 2g2f 4c4d 3i4h 8b4b 5i6h 5a6b 6h7h 6b7b 4g4f 7b8b 4h4g 7a7b 8h7g 3a3b 4g5f',
    ],
  ] as const)('%s と両方立てば、系統のあるそちらが主タグになる', (main, ply, game) => {
    expect(tags(game, 'black')).toEqual([main, `腰掛け銀@${ply}`])
  })

  test('ほかに何も立たなければ主タグになる', () => {
    expect(tags('7g7f 3c3d 2g2f 4c4d 3i4h 3a4b 4g4f 4b4c 4h4g 8b4b 4g5f', 'black')).toEqual([
      '腰掛け銀@11',
    ])
  })

  test('飛車を振っていれば成立しない', () => {
    expect(
      names('7g7f 3c3d 2h6h 4c4d 3i4h 3a4b 4g4f 4b4c 4h4g 8c8d 4g5f', 'black'),
    ).not.toContain('腰掛け銀')
  })
})

describe('急戦矢倉と対振り持久戦の飛車', () => {
  test('阿久津流急戦矢倉は右四間 (△6二飛) でも成立する', () => {
    const game =
      '7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a4b 4i5h 4a3b 6i7h 5a4a 5i6i 6b5c 5h6g 7c7d 2g2f 6a5b 6h7g 6c6d 2f2e 8b6b 8h7i 5d5e 5f5e 2b5e'
    expect(tags(game, 'white')).toContain('阿久津流急戦矢倉@28')
  })

  test('阿久津流急戦矢倉は、3 四 (7 六) の歩が消えた形では成立しない', () => {
    const game =
      '7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 6i7h 3a4b 3i4h 4a3b 5i6i 5a4a 4i5h 7c7d 6g6f 5c5d 5g5f 6a5b 5h6g 6b5c 8h7i 6c6d 3g3f 8b6b 3f3e 3d3e 7i3e 5d5e 5f5e 2b5e'
    expect(names(game, 'white')).not.toContain('阿久津流急戦矢倉')
  })

  test('中原流急戦矢倉は飛車が 2 筋を離れていても成立する', () => {
    const game =
      '7g7f 8c8d 7i6h 8d8e 6h7g 7a6b 6i7h 4a3b 2g2f 5c5d 2f2e 6b5c 4i5h 6a5b 3i4h 5a4a 6g6f 7c7d 5g5f 6c6d 5i6i 3c3d 8h7i'
    expect(tags(`${game} 5b6c`, 'white')).toContain('中原流急戦矢倉@24')
    // △6二飛と回ってから△6三金でも同じ形になる
    expect(tags(`${game} 8b6b 3g3f 5b6c`, 'white')).toContain('中原流急戦矢倉@26')
  })

  test('対振り持久戦は飛車が 6 二 (4 八) に居ても成立する', () => {
    const game = '7g7f 3c3d 6g6f 6c6d 2h6h 8b6b 7i7h 7a7b 5i4h 5a4b 4h3h 4b3b 3h2h 2b3c'
    expect(tags(game, 'white')).toContain('対振り持久戦@14')
  })
})

describe('角交換振り飛車', () => {
  test.each([
    ['四間飛車', '7g7f 3c3d 2h6h 2b8h+ 7i8h', 'black', 5],
    ['ダイレクト向かい飛車', '7g7f 3c3d 8h2b+ 3a2b 7i8h 2b3c 8h7g 8b2b', 'white', 8],
    [
      '向かい飛車',
      '7g7f 3c3d 6g6f 8b3b 7i7h 5a6b 7h6g 6b7b 8h7g 7b8b 2h8h 9a9b 8g8f 8b9a 8f8e 7a8b 3i3h 3a4b 5i4h 6a7b 6i5h 4a5b 9g9f 4b3c 4h3i 5b6b 9f9e 3d3e 6f6e 3c2d 7g2b+ 3b2b 8e8d',
      'black',
      33,
    ],
  ] as const)('%s から角を換えると成立する', (name, game, side, ply) => {
    const found = tags(game, side)
    expect(found).toContain(`角交換振り飛車@${ply}`)
    expect(names(game, side)).toContain(name)
  })

  // 四間飛車に組んで手待ちをし、角交換だけを遅らせる
  const SHIKEN = '7g7f 3c3d 6g6f 8c8d 2h6h'
  const WAIT = ['5a5b', '5i5h', '5b5a', '5h5i']

  test('40 手目までは成立し、41 手目からは成立しない', () => {
    // 5 手 + 手待ち + ▲6五歩 (後手の角道が通る) + △8八角成。後手が換えて先手が取り返す
    const late = (pairs: number): string =>
      `${wait(SHIKEN, pairs, WAIT)} 8d8e 6f6e 2b8h+ 7i8h`
    const at39 = late(15)
    expect(at39.split(' ')).toHaveLength(39)
    expect(tags(at39, 'black')).toContain('角交換振り飛車@39')
    const at41 = late(16)
    expect(at41.split(' ')).toHaveLength(41)
    expect(names(at41, 'black')).toContain('四間飛車')
    expect(names(at41, 'black')).not.toContain('角交換振り飛車')
  })

  test('後手も 40 手目ちょうどまで成立する', () => {
    // 後手は 4 二に振り、同じく手待ちのあとで角を換えられて取り返す
    const start = '7g7f 3c3d 2g2f 8b4b'
    const cycle = ['5i5h', '5a5b', '5h5i', '5b5a']
    const at40 = `${wait(start, 17, cycle)} 8h2b+ 3a2b`
    expect(at40.split(' ')).toHaveLength(40)
    expect(tags(at40, 'white')).toContain('角交換振り飛車@40')
    const at42 = `${wait(start, 18, cycle)} 8h2b+ 3a2b`
    expect(names(at42, 'white')).not.toContain('角交換振り飛車')
  })

  test('居飛車の一手損角換わりでは、どちらにも成立しない', () => {
    const game =
      '7g7f 3c3d 2g2f 4a3b 2f2e 2b8h+ 7i8h 3a2b 3i4h 2b3c 8h7g 7a6b 4g4f 6c6d 4h4g 6b6c 6i7h 6c5d 4g5f'
    for (const side of ['black', 'white'] as const) {
      expect(names(game, side)).not.toContain('角交換振り飛車')
      expect(names(game, side)).not.toContain('向かい飛車')
    }
  })

  test('横歩取りの浮き飛車 (7 六・8 六) では成立しない', () => {
    const game =
      '7g7f 3c3d 2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d 5a4a 8h2b+ 3a2b'
    expect(names(game, 'black')).toContain('横歩取り')
    for (const side of ['black', 'white'] as const) {
      expect(names(game, side)).not.toContain('角交換振り飛車')
    }
    // 角交換のあと、3 四の飛車が 8 六まで回る実戦
    const twisted =
      '6i7h 3c3d 7g7f 8c8d 2g2f 8d8e 2f2e 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d 2b8h+ 7i8h 8f7f P*7g 7f7d 3d3f 2a3c 3f2f P*2e 2f5f 3a4b 5f8f'
    expect(names(twisted, 'black')).toEqual(['横歩取り'])
  })
})

describe('向かい飛車', () => {
  test('四間飛車からの二段階でも、阪田流でも成立する', () => {
    expect(
      tags('7g7f 3c3d 7f7e 8b4b 2h7h 2b8h+ 7i8h 6a7b 4i3h 4b2b', 'white'),
    ).toContain('向かい飛車@10')
    const sakata = tags('7g7f 3c3d 2g2f 4a3b 2f2e 2b3c 8h3c+ 3b3c 7i7h 8b2b', 'white')
    expect(sakata[0]).toBe('阪田流向かい飛車@10')
    expect(sakata).toContain('向かい飛車@10')
  })

  test('8 八 (2 二) に打った飛車では成立しない', () => {
    const black =
      '7g7f 3c3d 2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f 8g8f 8b8f 2d3d 2b3c 5i5h 3a4b 3g3f 8f7f 8h3c+ 4b3c 3d8d P*8b 7h7g 7f7d 8d7d 7c7d B*3g R*2g 3i3h 2g2e+ P*8c 2e8e R*8h'
    expect(names(black, 'black')).not.toContain('向かい飛車')
    const white =
      '2g2f 3c3d 7g7f 8b4b 5i6h 5a6b 6h7h 6b7b 3i4h 3d3e 2f2e 4b3b 4g4f 3b3d 8h2b+ 3a2b 7i6h 7b8b 4h4g 7a7b 6h7g 4a3b 1g1f 9c9d 9g9f 2b3c 1f1e 2c2d B*5f 3d4d 2e2d 4d2d 2h2d 3c2d R*4a R*2b'
    expect(names(white, 'white')).not.toContain('向かい飛車')
  })

  test('61 手目からの 8 八への転回では成立しない', () => {
    const game =
      '7g7f 3c3d 7f7e 5a4b 6g6f 7a6b 2h7h 8c8d 5i4h 8d8e 7h7f 4b3b 3i3h 2b3c 4h3i 3b2b 1g1f 1c1d 7i6h 3a3b 6h6g 2c2d 6g5f 6a5b 8h7g 3b2c 6i5h 4a3b 3g3f 5c5d 4g4f 5d5e 5f4g 6b5c 7e7d 7c7d 7f7d P*7c 7d7f 5c6d 3i2h 4c4d 7g5i 5b4c 8i7g 3c4b 7g6e 6d7e 7f7i 8e8f 8g8f 7c7d P*7f 7e8f 4f4e 6c6d 4e4d 4c4d 7i8i P*8h 8i8h'
    expect(names(game, 'black')).toEqual(['早石田', '三間飛車'])
  })
})

test('基本の振り飛車は、居飛車が 41 手目以降に回した飛車では成立しない', () => {
  const nakabisha =
    '7g7f 3c3d 5i6h 4c4d 2g2f 8b3b 2f2e 2b3c 3i4h 3a4b 6h7h 5a6b 5g5f 7a7b 8h7g 6b7a 7h8h 4b4c 4h5g 4a5b 4i5h 7a8b 6g6f 9c9d 5h6g 9d9e 6i7h 5c5d 6f6e 3d3e 5g6f 3c4b 5f5e 3e3f 3g3f 3b3f P*3g 3f3d 5e5d 4c5d 2h5h'
  expect(names(nakabisha, 'black')).not.toContain('中飛車')
  const shiken =
    '2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 3i3h 7a7b 9g9f 5a4b 4g4f 3c3d 2e2d 2c2d 2h2d 6c6d 3h4g 7b6c 2d2h P*2c 4g3f 6d6e 3f2e 6e6f 6g6f 2b6f 7g7f 6f8h+ 7i8h 3a2b 8h7g 2a3c 2e3f 7c7d 3f4g 8a7c 4g5f 6a7b P*6e 6c5d 2h6h'
  expect(names(shiken, 'black')).not.toContain('四間飛車')
  const sanken =
    '2g2f 3c3d 7g7f 4c4d 3i4h 9c9d 5i6h 9d9e 6h7h 8b4b 5g5f 7a7b 4i5h 4a5b 4h5g 3a3b 8h7g 5a6b 7h8h 6c6d 6g6f 7c7d 9i9h 8a7c 8h9i 6b7a 7i8h 5b6c 2f2e 2b3c 5h6g 8c8d 3g3f 7a8b 6i7i 3b4c 1g1f 1c1d 7g5i 4d4e 2h7h'
  expect(names(sanken, 'black')).not.toContain('三間飛車')
})

describe('小さい戦法', () => {
  /** 終盤でたまたま同じ形になった実戦。以前の定義ではどれも最後の手で成立していた。 */
  const NOISE: readonly (readonly [string, Side, string])[] = [
    [
      '袖飛車',
      'black',
      '7g7f 3c3d 2g2f 4a3b 2f2e 8c8d 6i7h 2b8h+ 7i8h 3a2b 3i3h 2b3c 5i6h 7a6b 8h7g 6c6d 3h2g 6b6c 2g2f 1c1d 3g3f 4c4d 3f3e 6a5b 6h7i 6d6e 3e3d 3c3d 4i5h 9c9d 9g9f 6c5d 5g5f 8b6b 1g1f 8a9c 7g6h 6e6f 6g6f B*3i 2h3h',
    ],
    [
      '右四間飛車',
      'black',
      '7g7f 8c8d 2g2f 8d8e 8h7g 3c3d 7i8h 4a3b 3i3h 7a6b 6i7h 2b7g+ 8h7g 3a4b 4g4f 6c6d 1g1f 1c1d 9g9f 9c9d 5i6h 6b6c 3h4g 5a4a 4g5f 4a3a 6h7i 6c5d 4i5h 4c4d 3g3f 7c7d 6g6f 8a7c 2f2e 4b3c 2i3g 8b4b 7i8h 3a2b 2h4h',
    ],
    [
      '棒玉',
      'black',
      '2g2f 3c3d 7g7f 4c4d 3i4h 8c8d 2f2e 2b3c 3g3f 4a3b 5i6h 3a4b 4i5h 8d8e 8h7g 7a6b 4h3g 7c7d 7i8h 6b7c 3f3e 3d3e 3g2f 4d4e 2e2d 2c2d 2f3e 3c7g+ 8i7g 8e8f 8g8f 7d7e B*6f 7e7f 7g8e B*9e 8e7c 8a7c S*7e 7c6e 9g9f 9e7c P*3g P*8g P*7d 7c3g+ 2i3g 8g8h+ 6f1a+ N*3f 2h2f 7f7g+ 6h5i 8h7h 5i4i 7h6i 4i3h G*2h 2f2h S*4i 3h2g',
    ],
    [
      '端棒銀',
      'white',
      '7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a4b 4i5h 4a3b 6i7h 5a4a 5i6i 6a5b 6h7g 4b3c 8h7i 2b3a 3g3f 4c4d 4h3g 3a6d 5h6g 5b4c 7i6h 4a3a 6i7i 7c7d 7i8h 6b5c 1g1f 9c9d 1f1e 9d9e 1i1f 3a2b 2h1h 3c2d 3g2f 4d4e 2i3g 5c4d 3g2e 8d8e 6f6e 6d7c 6h5g 6c6d 2e1c+ 2d1c 2f2e 6d6e 1e1d 1c2d',
    ],
    [
      'GAVA角',
      'white',
      '2g2f 3c3d 7g7f 9c9d 2f2e 9d9e 5i6h 2b8h+ 7i8h 3a2b 3i4h 2b3c 6h7h 8b4b 4g4f 6a7b 3g3f 7a6b 2i3g 4c4d 4h4g 7c7d 4i5h 1c1d 4g5f 5a6a B*6f 5c5d 4f4e B*7c 2h2g 4d4e 2e2d 2c2d 3g4e 5d5e 4e3c+ 2a3c 5f6e 3c2e 6e7d 7c8b',
    ],
    [
      '暴銀',
      'black',
      '7g7f 8c8d 7i6h 3c3d 6h7g 7a6b 5g5f 5c5d 3i4h 3a4b 2g2f 6a5b 4i5h 4a3b 6g6f 5a4a 5h6g 7c7d 2f2e 4b3c 3g3f 2b3a 8h7i 4c4d 4h3g 3a6d 5i6h 4a3a 6h7h 3a2b 1g1f 6b5c 9g9f 9c9d 7i4f 8b6b 6i6h 8a7c 3g2f 4d4e 4f3g 5c4d 2f1e 1c1d 1e1d',
    ],
    [
      '魔界四間飛車',
      'white',
      '7g7f 3c3d 9g9f 3d3e 5i6h 9c9d 2g2f 8b4b 2f2e 5a6b 6h7h 6b7b 3i4h 7b8b 5g5f 4b3b 2e2d 2c2d 2h2d 2b8h+ 7i8h 3b2b P*2c 2b4b 4h5g 4a3b 5g4f 7a7b 4f3e P*2e 4i3h 2a3c B*4f 8b7a 3g3f 1c1d 2i3g B*1c 2d3d 3b2c P*2d 2c3d',
    ],
    [
      'たこ金戦法',
      'black',
      '2g2f 3c3d 7g7f 4c4d 3i4h 8b4b 5i6h 5a6b 6h7h 6b7b 5g5f 3a3b 2f2e 2b3c 8h7g 3b4c 4h5g 7b8b 7h8h 4c5d 5g6f 6c6d 6i7h 7c7d 9i9h 6a7b 8h9i 4d4e 6f5g 3c7g+ 7h7g 8a7c 6g6f B*3c 4i5h 6d6e B*8h 4a5b 7g6g 6e6f 6g6f',
    ],
  ]

  test.each(NOISE)('%s は終盤の偶然では成立しない', (name, side, game) => {
    expect(names(game, side)).not.toContain(name)
  })

  test('腰掛け金は打った金では成立しない', () => {
    const game =
      '6g6f 8c8d 6i7h 8d8e 2h6h 7a6b 6f6e 6a5b 5i4h 5a4b 4h3h 4b3b 7g7f 7c7d 6e6d 6c6d 6h6d 5b6c 6d6i P*6d 8h5e 6b7c 8i7g 3c3d 5e4f 8e8f 8g8f 8b8f 7i8h 7d7e P*8g 8f8d 7h6g 6c5d'
    expect(names(game, 'white')).toEqual([])
  })

  test.each([
    ['袖飛車@5', 'black', '3g3f 3a4b 7g7f 5c5d 2h3h'],
    ['右四間飛車@6', 'white', '7g7f 3c3d 6g6f 6c6d 2h6h 8b6b'],
    [
      '端棒銀@40',
      'white',
      '7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a4b 6i7h 6a5b 5i6i 4c4d 4i5h 4b3c 6h7g 2b3a 8h7i 4a3b 3g3f 5a4a 1g1f 7c7d 1f1e 5b4c 1i1g 6b7c 2h1h 7c6d 7i4f 8a7c 2i3g 5d5e 3g2e 3c2d 2e1c 2d1c 1e1d 1c2d',
    ],
    [
      'GAVA角@22',
      'white',
      '7g7f 3c3d 2h6h 3d3e 8h2b+ 3a2b 7i8h 8b3b B*6e B*5d 6e5d 5c5d 8h7g 6a7b 4i4h 7a6b 5i4i B*6d 6g6f 7c7d 6f6e 6d8b',
    ],
    [
      '暴銀@39',
      'black',
      '7g7f 3c3d 2g2f 4c4d 3i4h 8c8d 2f2e 2b3c 7i7h 4a3b 3g3f 3a4b 8h5e 4b4c 7h7g 3c4b 5e4f 3b3c 5g5f 5a4a 5i6h 4a3b 6h7h 5c5d 4i5h 6a5b 4h3g 8d8e 3g2f 6c6d 2e2d 2c2d 2f1e 3b2c 2i3g 7a6b 1g1f 1c1d 1e1d',
    ],
    [
      '魔界四間飛車@22',
      'white',
      '7g7f 3c3d 2g2f 2b3c 8h3c+ 2a3c 5i6h 4a3b 3i4h 4c4d 2f2e 4d4e 5g5f 8b4b 4h5g 3d3e B*7g 6a5b 6h7h 5b4c 4i5h 4c3d',
    ],
    [
      '腰掛け金@27',
      'black',
      '7g7f 3c3d 6g6f 8b3b 7i6h 3d3e 6h6g 5a6b 8h7g 3a4b 2h8h 3e3f 3g3f 3b3f 8g8f 7a7b 8f8e 6b7a 3i3h 4b3c 6i5h 3c4d 4g4f 3f3d 5h4g 4d3e 4g5f',
    ],
    [
      'たこ金戦法@20',
      'white',
      '2g2f 3c3d 7g7f 3d3e 5i6h 4a3b 3i4h 3b3c 6h7h 8b3b 5g5f 5a6b 4h5g 6b7b 4i5h 7b8b 8h7g 7a7b 7h8h 3c4d',
    ],
  ] as const)('序盤の %s はこれまでどおり成立する', (tag, side, game) => {
    expect(tags(game, side)).toContain(tag)
  })

  test('逆棒銀は向かい飛車の子で、振り飛車の側に置く', () => {
    expect(findStrategy('逆棒銀')?.side).toBe('furibisha')
    const game =
      '7g7f 8c8d 5g5f 8d8e 8h7g 5c5d 2h8h 3c3d 7i6h 5a4b 4i4h 7a6b 8g8f 2b7g+ 6h7g 8e8f 7g8f'
    expect(tags(game, 'black')).toContain('逆棒銀@17')
    expect(names(game, 'black')).toContain('向かい飛車')
  })
})

describe('局面 1 枚での検出 (detectStrategies)', () => {
  /** 定義がその局面照合で見てもらえるか。手数や履歴の条件を持つと飛ばされる。 */
  const positional = (name: string): boolean => {
    const definition = findStrategy(name)
    if (definition === undefined) throw new Error(`${name} が無い`)
    return (
      definition.plyEq === undefined &&
      definition.plyMin === undefined &&
      definition.plyMax === undefined &&
      definition.noDrop !== true &&
      definition.bishopExchange === undefined &&
      (definition.finishMoves ?? []).length === 0
    )
  }

  test('対象から外れた戦法と、残る戦法', () => {
    for (const name of [
      '矢倉',
      '雁木戦法',
      '阿久津流急戦矢倉',
      '角交換振り飛車',
      '向かい飛車',
    ]) {
      expect(positional(name)).toBe(false)
    }
    for (const name of ['中原流急戦矢倉', '一直線穴熊']) {
      expect(positional(name)).toBe(true)
    }
  })

  test('矢倉の組み上がった局面でも、矢倉は返らない', () => {
    const position = new Position()
    const game =
      '7g7f 8c8d 7i6h 3c3d 6g6f 7a6b 5g5f 5c5d 3i4h 3a4b 6i7h 4a3b 5i6i 5a4a 4i5h 6a5b 6h7g'
    for (const move of buildMoves(game.split(' '))) position.doMove(move)
    expect(names(game, 'black')).toContain('矢倉')
    expect(detectStrategies(position, Color.BLACK).map((d) => d.definition.name)).not.toContain(
      '矢倉',
    )
  })
})

describe('全件の約束', () => {
  const strategies = KNOWN_STRATEGIES.filter((definition) => definition.category !== true)

  test('priority: は使わない', () => {
    expect(KNOWN_STRATEGIES.filter((d) => d.priority !== undefined).map((d) => d.name)).toEqual([])
  })

  test('分類の節を除く全件が side: を書いている', () => {
    const count = (side: FormationDefinition['side']): number =>
      strategies.filter((definition) => definition.side === side).length
    expect(strategies).toHaveLength(241)
    expect({
      ibisha: count('ibisha'),
      furibisha: count('furibisha'),
      either: count('either'),
    }).toEqual({ ibisha: 117, furibisha: 77, either: 47 })
  })

  /** 盤に描いた自分の飛車が `side:` と両立しない (= 決して成立しない) 理由。無ければ undefined */
  function contradiction(definition: FormationDefinition): string | undefined {
    if (definition.side !== 'ibisha' && definition.side !== 'furibisha') return undefined
    const wrong = (file: number): boolean => (definition.side === 'ibisha') !== file <= 4
    let rook = false
    let dragon = false
    for (const req of definition.placements) {
      if (req instanceof PiecePlacement && req.color === Color.BLACK) {
        if (req.pieceType === PieceType.ROOK) {
          rook = true
          if (wrong(req.file)) return `${req.file}${req.rank} の飛車`
        }
        if (req.pieceType === PieceType.DRAGON) dragon = true
      }
      if (
        req instanceof PieceInSquares &&
        req.color === Color.BLACK &&
        req.options.length === 1 &&
        req.options[0] === PieceType.ROOK
      ) {
        rook = true
        if (req.squares.every((square) => wrong(square.file))) return '?R の升が全部反対側'
      }
    }
    // 龍しか描いていない形は、成っていない飛車を求める side: と両立しない
    return dragon && !rook ? '龍だけの形' : undefined
  }

  test('盤に描いた飛車と side: が食い違わない', () => {
    const found = strategies.flatMap((definition) => {
      const reason = contradiction(definition)
      return reason === undefined ? [] : [`${definition.name}: ${reason}`]
    })
    expect(found).toEqual([])
  })

  test('食い違いの検査が、食い違う定義を見つける', () => {
    const at = (file: number, type = PieceType.ROOK) => new PiecePlacement(file, 8, type)
    const anyOf = (...files: number[]) =>
      new PieceInSquares(
        files.map((file) => ({ file, rank: 8 })),
        [PieceType.ROOK],
      )
    const check = (side: 'ibisha' | 'furibisha', placement: PiecePlacement | PieceInSquares) =>
      contradiction({ name: '例', side, placements: [placement] }) !== undefined
    expect(check('ibisha', at(4))).toBe(false)
    expect(check('ibisha', at(5))).toBe(true)
    expect(check('furibisha', at(5))).toBe(false)
    expect(check('furibisha', at(4))).toBe(true)
    expect(check('ibisha', anyOf(8, 4))).toBe(false)
    expect(check('ibisha', anyOf(8, 5))).toBe(true)
    expect(check('furibisha', anyOf(1, 4))).toBe(true)
    expect(check('ibisha', at(2, PieceType.DRAGON))).toBe(true)
    expect(check('furibisha', at(8, PieceType.DRAGON))).toBe(true)
  })
})
