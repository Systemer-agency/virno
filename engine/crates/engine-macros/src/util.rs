//! Names and types.

use syn::{GenericArgument, PathArguments, Type};

/// The JSON name of a Rust field: `expense_item` → `expenseItem`, `corr_sub1` → `corrSub1`
/// (field names are camelCase).
pub fn camel(ident: &str) -> String {
    let ident = ident.strip_prefix("r#").unwrap_or(ident);
    let mut out = String::new();
    let mut upper = false;
    for (i, c) in ident.chars().enumerate() {
        if c == '_' {
            upper = i > 0;
            continue;
        }
        if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// `T` of `Option<T>`.
pub fn option_inner(ty: &Type) -> Option<&Type> {
    let Type::Path(p) = ty else { return None };
    if p.qself.is_some() {
        return None;
    }
    let last = p.path.segments.last()?;
    if last.ident != "Option" {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return None;
    };
    match args.args.first() {
        Some(GenericArgument::Type(t)) if args.args.len() == 1 => Some(t),
        _ => None,
    }
}

/// The tokens of a type without spaces (to compare two declarations of one field).
pub fn type_key(ty: &Type) -> String {
    quote::quote!(#ty)
        .to_string()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camel_case_of_rust_names() {
        assert_eq!(camel("amount"), "amount");
        assert_eq!(camel("expense_item"), "expenseItem");
        assert_eq!(camel("corr_sub1"), "corrSub1");
        assert_eq!(camel("amount_uah"), "amountUah");
        assert_eq!(camel("counterparty_iban_auto"), "counterpartyIbanAuto");
        assert_eq!(camel("r#type"), "type");
    }
}
