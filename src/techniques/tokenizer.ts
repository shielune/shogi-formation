export type TokenType = 'and' | 'or' | 'not' | 'ident' | 'integer' | 'lparen' | 'rparen' | 'comma'

export interface Token {
  type: TokenType
  text: string
  offset: number
}

export class ExpressionSyntaxError extends Error {
  readonly offset: number

  constructor(message: string, offset: number) {
    super(`${message} (offset ${offset})`)
    this.name = 'ExpressionSyntaxError'
    this.offset = offset
  }
}

const KEYWORDS: Record<string, TokenType> = {
  AND: 'and',
  OR: 'or',
  NOT: 'not',
}

const PUNCTUATION: Record<string, TokenType> = {
  '(': 'lparen',
  ')': 'rparen',
  ',': 'comma',
}

const TOKEN_PATTERN = /(\s+)|(-?\d+)|([\p{L}_][\p{L}\p{N}_]*)|([(),])/gu

const toToken = (match: RegExpExecArray): Token | null => {
  const [text, whitespace, integer, ident] = match
  if (whitespace !== undefined) return null
  if (integer !== undefined) return { type: 'integer', text, offset: match.index }
  if (ident !== undefined) {
    return { type: KEYWORDS[ident] ?? 'ident', text, offset: match.index }
  }
  return { type: PUNCTUATION[text] ?? 'ident', text, offset: match.index }
}

export const tokenizeExpressionSource = (source: string): Token[] => {
  const matches = [...source.matchAll(TOKEN_PATTERN)]
  const tokens: Token[] = []
  const consumed = matches.reduce((cursor, match) => {
    if (match.index !== cursor) {
      throw new ExpressionSyntaxError(`unexpected character: ${source[cursor]}`, cursor)
    }
    const token = toToken(match)
    if (token !== null) tokens.push(token)
    return match.index + match[0].length
  }, 0)
  if (consumed !== source.length) {
    throw new ExpressionSyntaxError(`unexpected character: ${source[consumed]}`, consumed)
  }
  return tokens
}
