//! Names in the messages of the module: quotes and contracts in a sentence.

/// Wraps a name in «» unless it already contains quotes (`ТОВ «Альфа»`, `ТОВ "Альфа"`).
pub fn quoted(name: &str) -> String {
    let name = name.trim();
    if name.contains(['«', '»', '"', '“', '”', '„']) {
        name.to_string()
    } else {
        format!("«{name}»")
    }
}

/// A contract in a sentence: `Договір поставки № П-1` → `договір поставки № П-1`;
/// `П-1` → `договір «П-1»`. The sign № is kept on one line with its number (a no-break space).
pub fn contract_label(name: &str) -> String {
    let name = name.trim().replace("№ ", "№\u{a0}");
    let name = name.as_str();
    match name
        .strip_prefix("Договір")
        .or_else(|| name.strip_prefix("договір"))
    {
        Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => {
            format!("договір{rest}")
        }
        _ => format!("договір {}", quoted(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_quoted_once() {
        assert_eq!(quoted("ТОВ «Альфа-Маркет»"), "ТОВ «Альфа-Маркет»");
        assert_eq!(quoted("ТОВ \"Альфа\""), "ТОВ \"Альфа\"");
        assert_eq!(quoted("Коваль Ігор Петрович"), "«Коваль Ігор Петрович»");
    }

    #[test]
    fn contracts_named_dogovir_are_not_wrapped() {
        assert_eq!(
            contract_label("Договір поставки № П-1"),
            "договір поставки №\u{a0}П-1"
        );
        assert_eq!(contract_label("Договір"), "договір");
        assert_eq!(
            contract_label("П-1 від 15.12.2025"),
            "договір «П-1 від 15.12.2025»"
        );
        assert_eq!(contract_label("Договірна ціна"), "договір «Договірна ціна»");
    }
}
