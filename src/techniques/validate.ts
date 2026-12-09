import type { CallExpr, Expr } from './ast.ts'
import {
  type CallSpan,
  type ParsedExpression,
  parseExpressionWithSpans,
  type TextSpan,
} from './parser.ts'
import { type ExprParamKind, type PredicateDefinition, predicateRegistry } from './predicates.ts'
import {
  CAMP_SYMBOLS,
  COLOR_SYMBOLS,
  DIRECTION_SYMBOL_DOCS,
  PIECE_CLASS_SYMBOL_DOCS,
  PIECE_SYMBOL_DOCS,
  POSITION_SYMBOLS,
  SQUARE_SYMBOL_DOCS,
} from './symbols.ts'
import { ExpressionSyntaxError } from './tokenizer.ts'

/** ソース上の位置つきの検証エラー。 */
export interface ExpressionIssue extends TextSpan {
  message: string
}

export const symbolsForParam = (kind: ExprParamKind): Record<string, string> | null => {
  switch (kind) {
    case 'position':
      return POSITION_SYMBOLS
    case 'color':
      return COLOR_SYMBOLS
    case 'camp':
      return CAMP_SYMBOLS
    case 'square':
      return SQUARE_SYMBOL_DOCS
    case 'direction':
      return DIRECTION_SYMBOL_DOCS
    case 'piece':
      return PIECE_SYMBOL_DOCS
    case 'pieceSet':
      return { ...PIECE_SYMBOL_DOCS, ...PIECE_CLASS_SYMBOL_DOCS }
    case 'integer':
    case 'techniqueName':
      return null
  }
}

export const signatureOf = (name: string, definition: PredicateDefinition): string =>
  `${name}(${definition.params.join(', ')})`

const listCalls = (expr: Expr): CallExpr[] => {
  switch (expr.type) {
    case 'call':
      return [expr]
    case 'not':
      return listCalls(expr.operand)
    case 'and':
    case 'or':
      return expr.operands.flatMap(listCalls)
  }
}

const argIssue = (
  kind: ExprParamKind,
  value: string | number,
  span: TextSpan,
): ExpressionIssue | null => {
  const symbols = symbolsForParam(kind)
  if (kind === 'integer') {
    return typeof value === 'number'
      ? null
      : { ...span, message: `expected an integer but got symbol ${value}` }
  }
  if (typeof value === 'number') {
    return { ...span, message: `expected a ${kind} symbol but got integer ${value}` }
  }
  if (symbols === null || value in symbols) return null
  return { ...span, message: `unknown ${kind} symbol: ${value}` }
}

const callIssues = (expr: CallExpr, span: CallSpan): ExpressionIssue[] => {
  const definition = predicateRegistry[expr.name]
  if (definition === undefined) {
    return [{ ...span.name, message: `unknown predicate: ${expr.name}` }]
  }
  const { params } = definition
  if (expr.args.length !== params.length) {
    const at = span.args[params.length] ?? span.close
    return [
      {
        ...at,
        message: `${expr.name} expects ${params.length} argument(s) but got ${expr.args.length}`,
      },
    ]
  }
  return params.flatMap((kind, index) => {
    const value = expr.args[index]
    const argSpan = span.args[index]
    if (value === undefined || argSpan === undefined) return []
    const issue = argIssue(kind, value, argSpan)
    return issue === null ? [] : [issue]
  })
}

export const collectExpressionIssues = (parsed: ParsedExpression): ExpressionIssue[] =>
  listCalls(parsed.expr).flatMap((call) => {
    const span = parsed.spans.get(call)
    return span === undefined ? [] : callIssues(call, span)
  })

export const validateExpressionSource = (source: string): ExpressionIssue[] => {
  const parsed = ((): ParsedExpression | ExpressionIssue => {
    try {
      return parseExpressionWithSpans(source)
    } catch (error) {
      if (error instanceof ExpressionSyntaxError) {
        const from = Math.min(error.offset, Math.max(source.length - 1, 0))
        return { from, to: Math.min(from + 1, source.length), message: error.message }
      }
      throw error
    }
  })()
  return 'message' in parsed ? [parsed] : collectExpressionIssues(parsed)
}
