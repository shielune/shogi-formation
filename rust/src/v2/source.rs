//! 本文の断片と、その位置。

use std::ops::Range;

use super::diagnostic::{Code, Diagnostic, Span};

/// 1 行の中の断片。切り出しても元の行と列を覚えている
#[derive(Clone, Copy, Debug)]
pub(super) struct Text<'a> {
    pub text: &'a str,
    pub line: u32,
    /// 1 始まり。文字で数える
    pub column: u32,
}

impl<'a> Text<'a> {
    /// `range` はバイトの範囲
    pub fn slice(self, range: Range<usize>) -> Text<'a> {
        Text {
            text: &self.text[range.clone()],
            line: self.line,
            column: self.column + self.text[..range.start].chars().count() as u32,
        }
    }

    pub fn from(self, start: usize) -> Text<'a> {
        self.slice(start..self.text.len())
    }

    pub fn trim(self) -> Text<'a> {
        let start = self.text.len() - self.text.trim_start().len();
        let end = self.text.trim_end().len().max(start);
        self.slice(start..end)
    }

    pub fn is_empty(self) -> bool {
        self.text.is_empty()
    }

    /// `prefix` で始まれば、その後ろ
    pub fn strip_prefix(self, prefix: &str) -> Option<Text<'a>> {
        self.text
            .starts_with(prefix)
            .then(|| self.from(prefix.len()))
    }

    pub fn strip_suffix(self, suffix: &str) -> Option<Text<'a>> {
        self.text
            .ends_with(suffix)
            .then(|| self.slice(0..self.text.len() - suffix.len()))
    }

    /// 最初の `delimiter` で 2 つに分ける
    pub fn split_once(self, delimiter: &str) -> Option<(Text<'a>, Text<'a>)> {
        let at = self.text.find(delimiter)?;
        Some((self.slice(0..at), self.from(at + delimiter.len())))
    }

    /// `delimiter` で分けて前後の空白を落とす。`[...]` の中では分けない
    pub fn split(self, delimiter: &str) -> Vec<Text<'a>> {
        let mut parts = Vec::new();
        let (mut start, mut depth) = (0, 0u32);
        for (at, c) in self.text.char_indices() {
            match c {
                '[' => depth += 1,
                ']' => depth = depth.saturating_sub(1),
                _ if depth == 0 && at >= start && self.text[at..].starts_with(delimiter) => {
                    parts.push(self.slice(start..at).trim());
                    start = at + delimiter.len();
                }
                _ => {}
            }
        }
        parts.push(self.from(start).trim());
        parts
    }

    /// 空白で分ける
    pub fn words(self) -> Vec<Text<'a>> {
        let mut words = Vec::new();
        let mut rest = self.trim();
        while !rest.is_empty() {
            let end = rest
                .text
                .find(char::is_whitespace)
                .unwrap_or(rest.text.len());
            words.push(rest.slice(0..end));
            rest = rest.from(end).trim();
        }
        words
    }

    pub fn span(self) -> Span {
        Span {
            line: self.line,
            column: self.column,
            length: self.text.chars().count() as u32,
        }
    }

    pub fn error(self, code: Code, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            span: Some(self.span()),
            ..Diagnostic::new(code, message)
        }
    }

    /// 専用の番号の無い文法の誤り
    pub fn syntax(self, message: impl Into<String>) -> Diagnostic {
        self.error(Code::E000, message)
    }

    /// 数字だけの並び
    pub fn number(self) -> Option<u32> {
        (!self.is_empty() && self.text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| self.text.parse().ok())
            .flatten()
    }
}

/// `#` か `//` から後ろを落とす
pub(super) fn strip_comment(line: Text<'_>) -> Text<'_> {
    let cut = [line.text.find('#'), line.text.find("//")]
        .into_iter()
        .flatten()
        .min();
    match cut {
        Some(cut) => line.slice(0..cut),
        None => line,
    }
}

/// 行に切る。先頭の BOM は読み飛ばす
pub(super) fn lines(content: &str) -> impl Iterator<Item = Text<'_>> {
    content
        .strip_prefix('\u{feff}')
        .unwrap_or(content)
        .split('\n')
        .zip(1..)
        .map(|(text, line)| Text {
            text,
            line,
            column: 1,
        })
}
