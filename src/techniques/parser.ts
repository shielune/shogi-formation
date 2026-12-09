import type { CallExpr, Expr, ExprArg } from './ast.ts'
import {
  ExpressionSyntaxError,
  type Token,
  type TokenType,
  tokenizeExpressionSource,
} from './tokenizer.ts'

/** ソース上の範囲。エディタの下線・補完の置換範囲に使う。 */
export interface TextSpan {
  from: number
  to: number
}

/** predicate呼び出し1つ分の位置。ASTには載せず、必要なときだけ引けるようにしている。 */
export interface CallSpan {
  name: TextSpan
  args: TextSpan[]
  /** 引数リストの閉じ括弧。引数が足りないときの下線に使う。 */
  close: TextSpan
}

interface ParserState {
  readonly tokens: Token[]
  readonly sourceLength: number
  readonly spans: Map<CallExpr, CallSpan>
  index: number
}

const spanOf = (token: Token): TextSpan => ({
  from: token.offset,
  to: token.offset + token.text.length,
})

const peek = (state: ParserState): Token | undefined => state.tokens[state.index]

const expect = (state: ParserState, type: TokenType, label: string): Token => {
  const token = peek(state)
  if (token === undefined) {
    throw new ExpressionSyntaxError(
      `expected ${label} but reached end of input`,
      state.sourceLength,
    )
  }
  if (token.type !== type) {
    throw new ExpressionSyntaxError(`expected ${label} but found "${token.text}"`, token.offset)
  }
  state.index += 1
  return token
}

const consumeIf = (state: ParserState, type: TokenType): boolean => {
  if (peek(state)?.type !== type) return false
  state.index += 1
  return true
}

interface ArgList {
  args: ExprArg[]
  spans: TextSpan[]
  close: TextSpan
}

const parseArgs = (state: ParserState): ArgList => {
  expect(state, 'lparen', '"("')
  const args: ExprArg[] = []
  const spans: TextSpan[] = []
  if (peek(state)?.type === 'rparen') {
    return { args, spans, close: spanOf(expect(state, 'rparen', '")"')) }
  }
  const readArg = (): void => {
    const token = peek(state)
    if (token?.type === 'integer') {
      state.index += 1
      args.push(Number.parseInt(token.text, 10))
      spans.push(spanOf(token))
      return
    }
    const ident = expect(state, 'ident', 'an argument')
    args.push(ident.text)
    spans.push(spanOf(ident))
  }
  readArg()
  const readRest = (): void => {
    if (!consumeIf(state, 'comma')) return
    readArg()
    readRest()
  }
  readRest()
  return { args, spans, close: spanOf(expect(state, 'rparen', '")"')) }
}

const parseUnary = (state: ParserState): Expr => {
  if (consumeIf(state, 'not')) {
    return { type: 'not', operand: parseUnary(state) }
  }
  if (consumeIf(state, 'lparen')) {
    const inner = parseOr(state)
    expect(state, 'rparen', '")"')
    return inner
  }
  const name = expect(state, 'ident', 'a predicate call')
  const argList = parseArgs(state)
  const call: CallExpr = { type: 'call', name: name.text, args: argList.args }
  state.spans.set(call, { name: spanOf(name), args: argList.spans, close: argList.close })
  return call
}

const parseAnd = (state: ParserState): Expr => {
  const first = parseUnary(state)
  const operands: Expr[] = [first]
  const readRest = (): void => {
    if (!consumeIf(state, 'and')) return
    operands.push(parseUnary(state))
    readRest()
  }
  readRest()
  return operands.length === 1 ? first : { type: 'and', operands }
}

const parseOr = (state: ParserState): Expr => {
  const first = parseAnd(state)
  const operands: Expr[] = [first]
  const readRest = (): void => {
    if (!consumeIf(state, 'or')) return
    operands.push(parseAnd(state))
    readRest()
  }
  readRest()
  return operands.length === 1 ? first : { type: 'or', operands }
}

/** parse結果と、predicate呼び出しのソース位置。 */
export interface ParsedExpression {
  expr: Expr
  spans: Map<CallExpr, CallSpan>
}

export const parseExpressionWithSpans = (source: string): ParsedExpression => {
  const state: ParserState = {
    tokens: tokenizeExpressionSource(source),
    sourceLength: source.length,
    spans: new Map(),
    index: 0,
  }
  if (state.tokens.length === 0) {
    throw new ExpressionSyntaxError('expected an expression but input is empty', 0)
  }
  const expr = parseOr(state)
  const trailing = peek(state)
  if (trailing !== undefined) {
    throw new ExpressionSyntaxError(`unexpected token "${trailing.text}"`, trailing.offset)
  }
  return { expr, spans: state.spans }
}

export const parseExpression = (source: string): Expr => parseExpressionWithSpans(source).expr
