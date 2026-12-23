//! The codes and names of the accounts and sub-accounts of Інструкція № 291 (наказ Мінфіну від
//! 30.11.1999 № 291), as kept in `engine/crates/engine/data/chart-291.yaml`, compiled in here; the
//! golden test of the chart names (`terms::`) reads the same table. The program seeds only the
//! accounts it posts to. A code that the Instruction names and the program does not seed (379
//! «Розрахунки за операціями з деривативами» …) is still taken: a new sub-account keeps «коди
//! (номери) субрахунків цього Плану рахунків» (розд. I абз. 3), so the wizard warns when such a
//! code gets another name.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The table (the file's `accounts:`); `program:` lists the program's accounts that the Instruction
/// does not have and is not read here.
const TABLE: &str = include_str!("../../../data/chart-291.yaml");

#[derive(serde::Deserialize)]
struct File {
    accounts: Vec<Row>,
}

#[derive(serde::Deserialize)]
struct Row {
    code: String,
    name: String,
}

fn names() -> crate::Result<&'static BTreeMap<String, String>> {
    static NAMES: OnceLock<Result<BTreeMap<String, String>, String>> = OnceLock::new();
    NAMES
        .get_or_init(|| {
            serde_yaml::from_str::<File>(TABLE)
                .map(|f| f.accounts.into_iter().map(|r| (r.code, r.name)).collect())
                .map_err(|e| format!("engine/crates/engine/data/chart-291.yaml: {e}"))
        })
        .as_ref()
        // A broken table is an error of the build (the test below, `terms::`), never an empty list.
        .map_err(|e| crate::Error::internal(e.clone()))
}

/// 379 «Розрахунки за операціями з деривативами» (Інструкція № 291): a sub-account of 37 that the
/// program does not seed. A company adds it, and its settlements are not part of the doubtful debts
/// provision base (П(С)БО 10, п. 4: financial instruments by П(С)БО 13).
pub const DERIVATIVES: &str = "379";

/// The name of `code` in Інструкція № 291, if the Instruction names it.
pub fn instruction_name(code: &str) -> crate::Result<Option<&'static str>> {
    Ok(names()?.get(code).map(String::as_str))
}

/// The text of the warning for a new sub-account named `name` under a code that the Instruction
/// gives another name (379 in the examples of the wizard).
pub fn taken_code_warning(code: &str, name: &str) -> crate::Result<Option<crate::notice::Notice>> {
    let Some(taken) = instruction_name(code)? else {
        return Ok(None);
    };
    if taken.trim().to_lowercase() == name.trim().to_lowercase() {
        return Ok(None);
    }
    Ok(Some(crate::notice::Notice::new(
        crate::notice::EngineRecordNotice::SetupSubaccountCodeOf291,
        format!(
            "Код {code} в Інструкції № 291 належить субрахунку «{taken}»: новий субрахунок вводять «із збереженням кодів (номерів) субрахунків цього Плану рахунків» (розд. I) — виберіть вільний код"
        ),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_of_the_instruction_is_read() {
        let name = |c| instruction_name(c).ok().flatten();
        assert_eq!(
            name(DERIVATIVES),
            Some("Розрахунки за операціями з деривативами")
        );
        assert_eq!(name("642"), Some("Розрахунки за обов'язковими платежами"));
        assert_eq!(name("370"), None);
    }

    #[test]
    fn a_taken_code_with_another_name_warns() {
        let warn = |c, n| {
            taken_code_warning(c, n)
                .ok()
                .flatten()
                .map(|w| w.message().to_string())
        };
        assert!(
            warn("379", "Розрахунки за договорами комісії")
                .is_some_and(|w| w.contains("«Розрахунки за операціями з деривативами»"))
        );
        assert_eq!(
            warn("379", "розрахунки за операціями з деривативами "),
            None
        );
        assert_eq!(warn("370", "Розрахунки за договорами комісії"), None);
    }
}
