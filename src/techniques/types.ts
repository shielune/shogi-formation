import type { Color, ImmutablePosition, Move } from 'tsshogi'
import type { ProverbRelation } from '../proverb.ts'

export type { ProverbRelation }

export type TechniqueKind = 'technique' | 'proverb'

/** 1手分の評価文脈。beforeは指す直前、afterは指した直後の局面。 */
export interface EvaluationContext {
  move: Move
  before: ImmutablePosition
  after: ImmutablePosition
  /**
   * この手より前の指し手。古い順に並べ、現在手は含まない。
   * prev_*系predicateが末尾から数えて参照する (継ぎ歩・連打の歩)。
   */
  history: readonly Move[]
  /** この手で既に検出済みの手筋名。格言定義のtechnique()参照用。 */
  techniqueNames: ReadonlySet<string>
}

/** DSLとして構文は正しいが意味が解決できない場合のエラー。falseへ黙って落とさない。 */
export class ExpressionSemanticError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'ExpressionSemanticError'
  }
}

export type TechniqueRelation = ProverbRelation | null

export interface TechniqueDefinition {
  readonly id: string
  readonly kind: TechniqueKind
  readonly name: string
  readonly aliases: readonly string[]
  readonly expression: string
  readonly relation: TechniqueRelation
  readonly enabled: boolean
  readonly revision: number
}

export interface TechniqueHit {
  readonly techniqueId: string
  readonly name: string
  readonly kind: TechniqueKind
  readonly relation: TechniqueRelation
}

export interface PlyTechniqueDetection {
  readonly ply: number
  readonly color: Color
  readonly hits: readonly TechniqueHit[]
  readonly techniques: readonly string[]
  readonly proverbs: readonly string[]
}
