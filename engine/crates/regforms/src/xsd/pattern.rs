//! `xs:pattern` → [`regex::Regex`].
//!
//! XML Schema regular expressions (XML Schema Part 2, appendix F) differ from the `regex` crate
//! syntax in a few places that matter for the DPS schemas:
//! * a pattern always matches the **whole** value (implicit anchors);
//! * `^` and `$` are ordinary characters outside character classes;
//! * `.` matches any character except `\n` and `\r`;
//! * inside a class `&&`, `--` and `~~` are plain characters (the `regex` crate reads them as set
//!   operations), and `[` must be escaped in `regex`;
//! * multi-character escapes `\i`, `\c` (name characters) exist only in XSD;
//! * class subtraction is written `[a-z-[aeiou]]`.

use regex::Regex;

/// Translates an XSD pattern into an anchored `regex` pattern.
pub fn translate(xsd: &str) -> Result<String, String> {
    let chars: Vec<char> = xsd.chars().collect();
    let mut out = String::with_capacity(xsd.len() + 16);
    out.push_str("^(?:");
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let (esc, next) = translate_escape(&chars, i, false)?;
                out.push_str(&esc);
                i = next;
            }
            '[' => {
                let (class, next) = translate_class(&chars, i)?;
                out.push_str(&class);
                i = next;
            }
            '.' => {
                out.push_str("[^\\n\\r]");
                i += 1;
            }
            '^' | '$' => {
                out.push('\\');
                out.push(c);
                i += 1;
            }
            '(' => {
                // XSD has no `(?` syntax: a `?` right after `(` is an error in XSD as well
                out.push_str("(?:");
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out.push_str(")$");
    Ok(out)
}

/// Compiles an XSD pattern.
pub fn compile(xsd: &str) -> Result<Regex, String> {
    let translated = translate(xsd)?;
    Regex::new(&translated).map_err(|e| format!("шаблон «{xsd}»: {e}"))
}

/// Translates the escape starting at `chars[i] == '\\'`; returns the replacement and the index
/// after the escape.
fn translate_escape(chars: &[char], i: usize, in_class: bool) -> Result<(String, usize), String> {
    let Some(&e) = chars.get(i + 1) else {
        return Err("шаблон закінчується символом «\\»".into());
    };
    let s = match e {
        'n' => "\\n".to_string(),
        'r' => "\\r".to_string(),
        't' => "\\t".to_string(),
        'd' | 'D' | 's' | 'S' | 'w' | 'W' => format!("\\{e}"),
        // XML name characters (approximation of the XML 1.0 productions with Unicode classes)
        'i' if in_class => "\\p{L}_:".to_string(),
        'i' => "[\\p{L}_:]".to_string(),
        'I' => "[^\\p{L}_:]".to_string(),
        'c' if in_class => "\\p{L}\\p{Nd}\\p{Mn}\\p{Mc}._:\\-".to_string(),
        'c' => "[\\p{L}\\p{Nd}\\p{Mn}\\p{Mc}._:\\-]".to_string(),
        'C' => "[^\\p{L}\\p{Nd}\\p{Mn}\\p{Mc}._:\\-]".to_string(),
        'p' | 'P' => {
            // \p{Lu}, \p{IsBasicLatin}: categories pass through, blocks are not supported
            let close = chars[i..]
                .iter()
                .position(|&c| c == '}')
                .ok_or("незакритий \\p{…}")?;
            let name: String = chars[i + 3..i + close].iter().collect();
            if name.starts_with("Is") {
                return Err(format!("блок Unicode «{name}» не підтримується"));
            }
            return Ok((format!("\\{e}{{{name}}}"), i + close + 1));
        }
        // Single-character escapes of XSD: \\ \| \. \- \^ \? \* \+ \{ \} \( \) \[ \].
        '\\' | '|' | '.' | '-' | '^' | '?' | '*' | '+' | '{' | '}' | '(' | ')' | '[' | ']' => {
            format!("\\{e}")
        }
        other => return Err(format!("невідома послідовність «\\{other}»")),
    };
    Ok((s, i + 2))
}

/// Translates a character class starting at `chars[i] == '['`.
fn translate_class(chars: &[char], start: usize) -> Result<(String, usize), String> {
    let mut out = String::from("[");
    let mut i = start + 1;
    if chars.get(i) == Some(&'^') {
        out.push('^');
        i += 1;
    }
    let mut first = true;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ']' if !first => {
                out.push(']');
                return Ok((out, i + 1));
            }
            '\\' => {
                let (esc, next) = translate_escape(chars, i, true)?;
                out.push_str(&esc);
                i = next;
            }
            '-' if chars.get(i + 1) == Some(&'[') => {
                // Class subtraction: [a-z-[aeiou]] → [a-z--[aeiou]].
                let (sub, next) = translate_class(chars, i + 1)?;
                out.push_str("--");
                out.push_str(&sub);
                i = next;
            }
            '[' | '&' | '~' => {
                out.push('\\');
                out.push(c);
                i += 1;
            }
            '-' if out.ends_with('-') => {
                out.push_str("\\-");
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
        first = false;
    }
    Err("незакритий клас символів «[»".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(p: &str, v: &str) -> bool {
        compile(p).unwrap().is_match(v)
    }

    #[test]
    fn anchors_and_literals() {
        assert!(m("[0-9]{2}", "12"));
        assert!(!m("[0-9]{2}", "123"));
        assert!(m("a$b", "a$b"));
        assert!(m("^x", "^x"));
        assert!(!m(".", "\n"));
        assert!(m("a|b", "b"));
    }

    #[test]
    fn dps_number_patterns() {
        let d0 = r"-?[0-9]+(\.0{1,2})?";
        assert!(m(d0, "12") && m(d0, "12.0") && m(d0, "12.00") && m(d0, "-48"));
        assert!(!m(d0, "12.34") && !m(d0, "20024.69"));
        let d1 = r"-?[0-9]+\.[0-9]{1,2}";
        assert!(m(d1, "850.5") && !m(d1, "850"));
        let date = r"((((0[1-9]|[1-2][0-9])(0(1|[3-9])|1[0-2]))|(30(0(1|[3-9])|1[0-2]))|(31(01|03|05|07|08|10|12)))(19|20)\d{2})|((0[1-9]|[1-2][0-9])02(19|20)(([0|2|4|6|8][0|4|8])|([1|3|5|7|9][2|6]))|(0[1-9]|[1-2][0-8]|19)02(19|20)(([0|2|4|6|8][1-3|5-7|9])|([1|3|5|7|9][0-1|3-5|7-9])))";
        assert!(m(date, "15102026"));
        assert!(m(date, "29022024"));
        assert!(!m(date, "29022026"));
        assert!(!m(date, "31042026"));
        assert!(!m(date, "2026-10-15"));
    }

    #[test]
    fn class_specials_are_literal() {
        assert!(m("[a&&b]", "&"));
        assert!(m("[a~~b]", "~"));
        assert!(m("[a-z-[aeiou]]", "b"));
        assert!(!m("[a-z-[aeiou]]", "a"));
        assert!(m(r"[\s]*[\S]+[\s]*", " x "));
        assert!(m(r"\i\c*", "R11GB"));
    }
}
