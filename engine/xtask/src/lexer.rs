//! A small Rust lexer: just enough to see identifiers, punctuation and string literals outside
//! comments, and to drop `#[cfg(test)]` items. It does not build a syntax tree (no `syn`): the
//! checks look at short token patterns (`impl X for`, `crate::accounting`, a literal).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    /// A string literal (also `b"…"`, `c"…"`, raw `r#"…"#`): the source text between the
    /// quotes, escapes not processed.
    Str(String),
    Punct(char),
    /// A number literal: its source text (`2021`, `0.5`, `2000i64`, `1_000`).
    Num(String),
    /// Char literals and lifetimes: only separators for the checks.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub tok: Tok,
    /// 1-based line where the token starts.
    pub line: u32,
}

impl Token {
    pub fn is_punct(&self, c: char) -> bool {
        self.tok == Tok::Punct(c)
    }

    pub fn is_ident(&self, name: &str) -> bool {
        matches!(&self.tok, Tok::Ident(s) if s == name)
    }

    pub fn ident(&self) -> Option<&str> {
        match &self.tok {
            Tok::Ident(s) => Some(s),
            _ => None,
        }
    }
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Splits Rust source into tokens; comments and whitespace are dropped.
pub fn tokenize(src: &str) -> Vec<Token> {
    let c: Vec<char> = src.chars().collect();
    let n = c.len();
    let mut out = Vec::new();
    let mut line = 1u32;
    let mut i = 0;
    while i < n {
        let ch = c[i];
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < n && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 0usize;
            while i < n {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if c[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
        } else if ch == '"' {
            let start = line;
            let (text, next) = quoted(&c, i, &mut line);
            out.push(Token {
                tok: Tok::Str(text),
                line: start,
            });
            i = next;
        } else if ch == '\'' {
            i = char_or_lifetime(&c, i);
            out.push(Token {
                tok: Tok::Other,
                line,
            });
        } else if ch.is_ascii_digit() {
            let s = i;
            while i < n
                && (is_ident_continue(c[i])
                    || (c[i] == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)))
            {
                i += 1;
            }
            out.push(Token {
                tok: Tok::Num(c[s..i].iter().collect()),
                line,
            });
        } else if is_ident_start(ch) {
            let s = i;
            while i < n && is_ident_continue(c[i]) {
                i += 1;
            }
            let word: String = c[s..i].iter().collect();
            let next = c.get(i).copied();
            let raw_prefix = matches!(word.as_str(), "r" | "br" | "cr");
            if raw_prefix && matches!(next, Some('"') | Some('#')) {
                let mut k = i;
                while k < n && c[k] == '#' {
                    k += 1;
                }
                let hashes = k - i;
                if c.get(k) == Some(&'"') {
                    let start = line;
                    let body = k + 1;
                    let mut m = body;
                    while m < n
                        && !(c[m] == '"' && (1..=hashes).all(|h| c.get(m + h) == Some(&'#')))
                    {
                        if c[m] == '\n' {
                            line += 1;
                        }
                        m += 1;
                    }
                    out.push(Token {
                        tok: Tok::Str(c[body..m.min(n)].iter().collect()),
                        line: start,
                    });
                    i = (m + 1 + hashes).min(n);
                    continue;
                }
                if word == "r" && hashes == 1 && c.get(k).is_some_and(|&x| is_ident_start(x)) {
                    // raw identifier r#type
                    let s = k;
                    let mut e = k;
                    while e < n && is_ident_continue(c[e]) {
                        e += 1;
                    }
                    out.push(Token {
                        tok: Tok::Ident(c[s..e].iter().collect()),
                        line,
                    });
                    i = e;
                    continue;
                }
            }
            if matches!(word.as_str(), "b" | "c") && next == Some('"') {
                let start = line;
                let (text, after) = quoted(&c, i, &mut line);
                out.push(Token {
                    tok: Tok::Str(text),
                    line: start,
                });
                i = after;
                continue;
            }
            if word == "b" && next == Some('\'') {
                i = char_or_lifetime(&c, i);
                out.push(Token {
                    tok: Tok::Other,
                    line,
                });
                continue;
            }
            out.push(Token {
                tok: Tok::Ident(word),
                line,
            });
        } else {
            out.push(Token {
                tok: Tok::Punct(ch),
                line,
            });
            i += 1;
        }
    }
    out
}

/// A `"…"` literal starting at `q`: its raw text and the index after the closing quote.
fn quoted(c: &[char], q: usize, line: &mut u32) -> (String, usize) {
    let n = c.len();
    let mut m = q + 1;
    while m < n && c[m] != '"' {
        if c[m] == '\\' {
            if c.get(m + 1) == Some(&'\n') {
                *line += 1;
            }
            m += 2;
            continue;
        }
        if c[m] == '\n' {
            *line += 1;
        }
        m += 1;
    }
    let end = m.min(n);
    (c[q + 1..end].iter().collect(), (m + 1).min(n))
}

/// A char literal (`'a'`, `'\''`, `'\u{1F600}'`) or a lifetime/label (`'a`) starting at `q`:
/// the index after it.
fn char_or_lifetime(c: &[char], q: usize) -> usize {
    let n = c.len();
    if c.get(q + 1) == Some(&'\\') {
        let mut m = q + 3;
        while m < n && c[m] != '\'' && c[m] != '\n' {
            m += 1;
        }
        return (m + 1).min(n);
    }
    if c.get(q + 2) == Some(&'\'') {
        return q + 3;
    }
    let mut m = q + 1;
    while m < n && is_ident_continue(c[m]) {
        m += 1;
    }
    m
}

/// Processes the common escapes of a (non-raw) literal, for text searches such as SQL keywords.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\n') => {
                // Line continuation: the newline and the leading whitespace are dropped.
                while it.peek().is_some_and(|c| c.is_whitespace()) {
                    it.next();
                }
                out.push(' ');
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The length in tokens of the attribute `#[cfg(test)]` (or the inner `#![cfg(test)]`) if
/// `toks[i..]` starts with it.
fn cfg_test_attr(toks: &[Token], i: usize) -> Option<(usize, bool)> {
    if !toks.get(i)?.is_punct('#') {
        return None;
    }
    let (inner, j) = if toks.get(i + 1)?.is_punct('!') {
        (true, i + 2)
    } else {
        (false, i + 1)
    };
    let ok = toks.get(j)?.is_punct('[')
        && toks.get(j + 1)?.is_ident("cfg")
        && toks.get(j + 2)?.is_punct('(')
        && toks.get(j + 3)?.is_ident("test")
        && toks.get(j + 4)?.is_punct(')')
        && toks.get(j + 5)?.is_punct(']');
    ok.then_some((j + 6 - i, inner))
}

/// The index after the bracket group that opens at `toks[i]`.
pub fn skip_group(toks: &[Token], i: usize) -> usize {
    let mut depth = 0usize;
    let mut j = i;
    while j < toks.len() {
        match toks[j].tok {
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return j + 1;
                }
            }
            _ => {}
        }
        j += 1;
    }
    toks.len()
}

const ITEM_KEYWORDS: &[&str] = &[
    "fn",
    "mod",
    "impl",
    "struct",
    "enum",
    "union",
    "const",
    "static",
    "use",
    "type",
    "trait",
    "macro_rules",
    "pub",
    "unsafe",
    "async",
    "extern",
];

/// The index after the item (or statement, field, arm) that starts at `toks[i]`. It ends with a
/// `{…}` body, with a `;` or, for something that is not an item, with a `,`; the scan stops before
/// the closing bracket of the enclosing group.
pub fn skip_item(toks: &[Token], i: usize) -> usize {
    let is_item = toks
        .get(i)
        .and_then(Token::ident)
        .is_some_and(|w| ITEM_KEYWORDS.contains(&w));
    let mut depth = 0usize;
    let mut j = i;
    while j < toks.len() {
        match toks[j].tok {
            Tok::Punct('{') if depth == 0 => {
                let after = skip_group(toks, j);
                return if toks.get(after).is_some_and(|t| t.is_punct(';')) {
                    after + 1
                } else {
                    after
                };
            }
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') => {
                if depth == 0 {
                    return j;
                }
                depth -= 1;
            }
            Tok::Punct(';') if depth == 0 => return j + 1,
            Tok::Punct(',') if depth == 0 && !is_item => return j + 1,
            _ => {}
        }
        j += 1;
    }
    toks.len()
}

/// The tokens of the code compiled outside tests: drops the items under `#[cfg(test)]` and returns
/// nothing for a file with the inner `#![cfg(test)]`.
pub fn strip_cfg_test(toks: Vec<Token>) -> Vec<Token> {
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        if let Some((len, inner)) = cfg_test_attr(&toks, i) {
            if inner {
                return Vec::new();
            }
            let mut j = i + len;
            while toks.get(j).is_some_and(|t| t.is_punct('#'))
                && toks.get(j + 1).is_some_and(|t| t.is_punct('['))
            {
                j = skip_group(&toks, j + 1);
            }
            i = skip_item(&toks, j);
            continue;
        }
        out.push(toks[i].clone());
        i += 1;
    }
    out
}

/// Names of the out-of-line modules declared under `#[cfg(test)]` (`#[cfg(test)] mod tests;`):
/// their files hold test code only.
pub fn cfg_test_mod_decls(toks: &[Token]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if let Some((len, false)) = cfg_test_attr(toks, i) {
            let mut j = i + len;
            while toks.get(j).is_some_and(|t| t.is_punct('#'))
                && toks.get(j + 1).is_some_and(|t| t.is_punct('['))
            {
                j = skip_group(toks, j + 1);
            }
            if toks.get(j).is_some_and(|t| t.is_ident("pub")) {
                j += 1;
                if toks.get(j).is_some_and(|t| t.is_punct('(')) {
                    j = skip_group(toks, j);
                }
            }
            if toks.get(j).is_some_and(|t| t.is_ident("mod"))
                && let (Some(name), Some(semi)) =
                    (toks.get(j + 1).and_then(Token::ident), toks.get(j + 2))
                && semi.is_punct(';')
            {
                out.push(name.to_string());
            }
            i = j.max(i + 1);
            continue;
        }
        i += 1;
    }
    out
}

/// The top-level items of a token list (each with its outer attributes), as index ranges. An inner
/// attribute `#![…]` counts as a separate item.
pub fn items(toks: &[Token]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let start = i;
        if toks[i].is_punct('#') && toks.get(i + 1).is_some_and(|t| t.is_punct('!')) {
            i = skip_group(toks, i + 2);
            out.push(start..i);
            continue;
        }
        i = after_attrs(toks, i);
        if i < toks.len() {
            i = skip_item(toks, i).max(i + 1);
        }
        out.push(start..i);
    }
    out
}

/// The index after the outer attributes `#[…]` that start at `toks[i]`.
pub fn after_attrs(toks: &[Token], mut i: usize) -> usize {
    while toks.get(i).is_some_and(|t| t.is_punct('#'))
        && toks.get(i + 1).is_some_and(|t| t.is_punct('['))
    {
        i = skip_group(toks, i + 1);
    }
    i
}

/// What a top-level item is, for the files that may hold only declarations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemClass {
    /// `pub use …;` (any visibility restriction).
    ReExport,
    /// `mod x;`, `pub mod x;`, `extern crate …;`.
    ModDecl,
    /// `[pub] mod x { … }`: the range of the body inside the braces.
    InlineMod(std::ops::Range<usize>),
    /// Only attributes (an inner attribute, a stray `;`).
    Attr,
    /// Anything else: code.
    Other,
}

pub fn classify(toks: &[Token], item: std::ops::Range<usize>) -> ItemClass {
    let mut i = after_attrs(toks, item.start);
    if item.start + 1 < item.end
        && toks[item.start].is_punct('#')
        && toks[item.start + 1].is_punct('!')
    {
        return ItemClass::Attr;
    }
    if i >= item.end || toks[i].is_punct(';') {
        return ItemClass::Attr;
    }
    let public = toks[i].is_ident("pub");
    if public {
        i += 1;
        if toks.get(i).is_some_and(|t| t.is_punct('(')) {
            i = skip_group(toks, i);
        }
    }
    let Some(word) = toks.get(i).and_then(Token::ident) else {
        return ItemClass::Other;
    };
    let next = toks.get(i + 2);
    match word {
        "use" if public => ItemClass::ReExport,
        "extern" if toks.get(i + 1).is_some_and(|t| t.is_ident("crate")) => ItemClass::ModDecl,
        "mod" if next.is_some_and(|t| t.is_punct(';')) => ItemClass::ModDecl,
        "mod" if next.is_some_and(|t| t.is_punct('{')) => {
            ItemClass::InlineMod(i + 3..item.end.saturating_sub(1).max(i + 3))
        }
        _ => ItemClass::Other,
    }
}

/// The string literals among the tokens, with their lines (the tests of the lexer; the checks
/// walk the tokens themselves).
#[cfg(test)]
pub fn literals(toks: &[Token]) -> impl Iterator<Item = (&str, u32)> {
    toks.iter().filter_map(|t| match &t.tok {
        Tok::Str(s) => Some((s.as_str(), t.line)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(src: &str) -> Vec<String> {
        literals(&tokenize(src))
            .map(|(s, _)| s.to_string())
            .collect()
    }

    #[test]
    fn literals_skip_comments_chars_and_lifetimes() {
        let src = r####"
            // "in a comment"
            /* "block" /* "nested" */ "still comment" */
            fn f<'a>(x: &'a str) -> char { let q = '"'; let e = '\''; let b = b'"'; 'x' }
            let s = "plain \"quoted\" text";
            let r = r#"raw "with" quotes"#;
            let bs = b"bytes";
            let id = r#type;
            let t = "after";
        "####;
        assert_eq!(
            strs(src),
            vec![
                r#"plain \"quoted\" text"#,
                r#"raw "with" quotes"#,
                "bytes",
                "after"
            ]
        );
        let toks = tokenize(src);
        assert!(toks.iter().any(|t| t.is_ident("type")));
    }

    #[test]
    fn lines_are_counted_across_multiline_literals() {
        let src = "let a = \"one\ntwo\";\nlet b = \"three\";";
        let lits: Vec<(String, u32)> = literals(&tokenize(src))
            .map(|(s, l)| (s.to_string(), l))
            .collect();
        assert_eq!(
            lits,
            vec![("one\ntwo".to_string(), 1), ("three".to_string(), 3)]
        );
    }

    #[test]
    fn cfg_test_items_are_dropped() {
        let src = r#"
            fn real() { "kept" }
            #[cfg(test)]
            mod tests { fn t() { "dropped"; } }
            #[cfg(test)]
            #[allow(dead_code)]
            const X: [u8; 2] = [1, 2]; fn after() { "kept too" }
            struct S {
                #[cfg(test)]
                probe: &'static str,
                name: String,
            }
            #[cfg(not(test))]
            fn prod() { "not test" }
        "#;
        let toks = strip_cfg_test(tokenize(src));
        let lits: Vec<&str> = literals(&toks).map(|(s, _)| s).collect();
        assert_eq!(lits, vec!["kept", "kept too", "not test"]);
        assert!(toks.iter().any(|t| t.is_ident("name")));
        assert!(!toks.iter().any(|t| t.is_ident("probe")));
    }

    #[test]
    fn inner_cfg_test_drops_the_file() {
        assert!(strip_cfg_test(tokenize("#![cfg(test)]\nfn f() { \"x\" }")).is_empty());
    }

    #[test]
    fn out_of_line_test_modules_are_found() {
        let toks =
            tokenize("#[cfg(test)]\nmod tests;\n#[cfg(test)] pub(crate) mod support;\nmod real;");
        assert_eq!(cfg_test_mod_decls(&toks), vec!["tests", "support"]);
    }

    #[test]
    fn unescape_handles_continuations() {
        assert_eq!(
            unescape("SELECT *\\n FROM \\\n      pri_core_documents"),
            "SELECT *\n FROM  pri_core_documents"
        );
    }
}
