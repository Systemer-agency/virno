//! The program's part of translating LIVR errors: the common labels of parameter names, what a
//! metadata field means for the texts, and the texts the program refines. `rpc-kit` does the
//! translation itself (the table of the standard codes, the labels and the rows of lists); the
//! texts of the model's rules are declared with the rules ([`super::rules::MODEL`]).

use livr::Errors;
use serde_json::Value;

use crate::error::FieldError;
use crate::meta::FieldKind;

pub use rpc_kit::{Seg, path_text};

/// How a field is named in messages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldLabel {
    /// Human label (`Сума`); `None` → the message names the path.
    pub label: Option<String>,
    /// Row prefix for items of lists and table rows (`Товари, рядок 3`).
    pub row: Option<String>,
    /// The kind of the metadata field: for some problems the message reads like the engine's own
    /// check (`некоректне посилання` for references).
    pub kind: Option<FieldKind>,
}

impl FieldLabel {
    /// The kit's label, with the field kind turned into a hint that changes the texts.
    fn into_kit(self) -> rpc_kit::FieldLabel {
        rpc_kit::FieldLabel {
            label: self.label,
            row: self.row,
            hint: self.kind.and_then(hint),
        }
    }
}

/// What a kind of field changes in the texts of the kit.
fn hint(kind: FieldKind) -> Option<rpc_kit::FieldHint> {
    match kind {
        FieldKind::String | FieldKind::Text => Some(rpc_kit::FieldHint::Text),
        FieldKind::Enum => Some(rpc_kit::FieldHint::Choice),
        FieldKind::Ref => Some(rpc_kit::FieldHint::Reference),
        FieldKind::Bool => Some(rpc_kit::FieldHint::Flag),
        FieldKind::Int
        | FieldKind::Decimal
        | FieldKind::Amount
        | FieldKind::Qty
        | FieldKind::Price
        | FieldKind::Rate
        | FieldKind::Date
        | FieldKind::Period
        | FieldKind::Account
        | FieldKind::Composite
        | FieldKind::Analytics
        | FieldKind::CostAddress
        | FieldKind::AnalyticsSplit => None,
    }
}

/// The common labels of parameter names (the last segment of the path).
pub fn common_label(name: &str) -> Option<&'static str> {
    Some(match name {
        "org" => "Організація",
        "date" => "Дата",
        "from" => "Початок періоду",
        "to" => "Кінець періоду",
        "period" => "Місяць",
        "year" => "Рік",
        "quarter" => "Квартал",
        "id" => "Ідентифікатор",
        "docId" => "Документ",
        "doc" => "Документ",
        "type" => "Тип",
        "types" => "Типи документів",
        "code" => "Код",
        "name" => "Найменування",
        "currency" => "Валюта",
        "rate" => "Курс",
        "version" => "Версія",
        "validFrom" => "Дата початку дії",
        "validTo" => "Дата закінчення дії",
        "policy" => "Облікова політика",
        "counterparty" => "Контрагент",
        "contract" => "Договір",
        "side" => "Сторона розрахунків",
        "employee" => "Працівник",
        "asset" => "Необоротний актив",
        "amount" => "Сума",
        "qty" => "Кількість",
        "price" => "Ціна",
        "text" => "Текст",
        "search" => "Рядок пошуку",
        "limit" => "Кількість рядків",
        "offset" => "Зсув",
        "mark" => "Позначка на вилучення",
        "post" => "Провести",
        "save" => "Записати",
        "lock" => "Встановити дату заборони змін",
        "bankAccount" => "Банківський рахунок",
        "content" => "Вміст файлу",
        "format" => "Формат",
        "codes" => "Коди",
        "kind" => "Вид",
        "form" => "Друкована форма",
        "report" => "Звіт",
        "params" => "Параметри",
        "timeSeq" => "Позиція в хронології",
        "basedOn" => "Документ-підстава",
        "item" => "Елемент довідника",
        "parent" => "Група",
        "isGroup" => "Група (ознака)",
        "firstHalf" => "Перша половина місяця",
        "status" => "Стан",
        "value" => "Значення",
        "legalRef" => "Підстава (норма)",
        "includeDeleted" => "Показувати позначені на вилучення",
        "groupsOnly" => "Лише групи",
        "ascending" => "За зростанням дати",
        "where" => "Відбір за ключами пошуку",
        "seedDemo" => "Демо-дані",
        "createDrafts" => "Створювати чернетки",
        "createCounterparties" => "Створювати контрагентів",
        "comment" => "Коментар",
        // The number of a document (`doc.number.set`, the field of `doc.save`).
        "number" => crate::meta::NUMBER_LABEL,
        _ => return None,
    })
}

/// The texts the program uses instead of the kit's ([`rpc_kit::Refine`]):
///
/// * an IBAN (`WRONG_IBAN`, or `WRONG_FORMAT` from the `like` after `iban`, which holds the length
///   of a Ukrainian IBAN, `meta_schema`) gets the message of the single IBAN policy of the kernel,
///   which names the value;
/// * `WRONG_FORMAT` from the pattern of a time of day (`FieldSemantic::Time`).
pub(crate) fn refine(p: &rpc_kit::Problem<'_>) -> Option<String> {
    use rpc_kit::LivrCode;
    // A code of one of the service's rules has that rule's text.
    let code = p.livr()?;
    let format = code == LivrCode::WrongFormat;
    if code == LivrCode::WrongIban || (format && p.rule(&["iban"]).is_some()) {
        return Some(
            match p
                .value()
                .and_then(Value::as_str)
                .and_then(kernel::requisites::iban_problem)
            {
                Some(problem) => problem,
                None => "некоректний номер рахунку IBAN".into(),
            },
        );
    }
    let time = p
        .rule(&["like"])
        .is_some_and(|(_, args)| args.as_str() == Some(crate::meta::TIME_PATTERN));
    if format && time {
        return Some(format!(
            "некоректний час «{}»: очікується ГГ:ХВ, наприклад 08:30",
            p.value_text()
        ));
    }
    None
}

/// Errors of a LIVR validation as field messages ([`rpc_kit::translate_with`] with the input
/// language of the API).
///
/// `label(path)` names a field by the segments of its full path (`goods[2].qty`).
pub(crate) fn translate_with(
    errors: &Errors,
    schema: &Value,
    data: &Value,
    label: &dyn Fn(&[Seg]) -> FieldLabel,
) -> Vec<FieldError> {
    rpc_kit::translate_with(&super::rules::INPUTS, errors, schema, data, &|path| {
        label(path).into_kit()
    })
}

/// Names a field by its path text and the list and index of its nearest list item.
#[cfg(test)]
pub(crate) type LabelByPath<'a> = dyn Fn(&str, Option<(&str, usize)>) -> FieldLabel + 'a;

/// [`translate_with`] with labels looked up by path text (for the tests of the translation and of
/// the metadata schemas).
#[cfg(test)]
pub(crate) fn translate(
    errors: &Errors,
    schema: &Value,
    data: &Value,
    label: &LabelByPath<'_>,
) -> Vec<FieldError> {
    translate_with(errors, schema, data, &|path| {
        // The nearest list item: the path of the list and the index (`goods`, 2 for
        // `goods[2].qty`).
        let row = path
            .iter()
            .rposition(|s| matches!(s, Seg::Index(_)))
            .and_then(|pos| match path[pos] {
                Seg::Index(i) => Some((path_text(&path[..pos]), i)),
                Seg::Field(_) => None,
            });
        label(
            &path_text(path),
            row.as_ref().map(|(list, i)| (list.as_str(), *i)),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(schema: Value, data: Value) -> Vec<(String, String)> {
        run_with(
            crate::usecase::rules::validator(&schema).unwrap(),
            schema,
            data,
        )
    }

    /// [`run`] with the current time of `today` fixed.
    fn run_at(now: std::time::SystemTime, schema: Value, data: Value) -> Vec<(String, String)> {
        let v = livr::Validator::builder(&schema)
            .registry(crate::usecase::rules::registry().unwrap())
            .now(now)
            .build()
            .unwrap();
        run_with(v, schema, data)
    }

    fn run_with(v: livr::Validator, schema: Value, data: Value) -> Vec<(String, String)> {
        let errors = v.validate(&data).unwrap_err();
        translate(&errors, &schema, &data, &|path, row| FieldLabel {
            label: common_label(path.rsplit('.').next().unwrap_or(path)).map(str::to_string),
            row: row.map(|(l, i)| format!("{l}, рядок {}", i + 1)),
            kind: None,
        })
        .into_iter()
        .map(|e| (e.field, e.message))
        .collect()
    }

    #[test]
    fn messages_follow_the_order_of_the_schema() {
        let errors = run(
            json!({
                "zeta": ["required", "string"],
                "org": ["required", "uuid"],
                "limit": ["integer", {"number_between": [1, 100]}],
                "kind": {"one_of": ["a", "b"]},
                "goods": {"list_of_objects": {"qty": ["required", "qty"], "price": "price"}},
                "tags": {"list_of": [{"max_length": 3}]},
            }),
            json!({"org": "1", "limit": 500, "kind": "c", "goods": [{"qty": 1}, {"price": "x"}],
                   "tags": ["ab", "abcd"]}),
        );
        assert_eq!(
            errors,
            vec![
                ("zeta".into(), "Не заповнено параметр «zeta»".into()),
                (
                    "org".into(),
                    "Поле «Організація»: некоректний ідентифікатор".into()
                ),
                (
                    "limit".into(),
                    "Поле «Кількість рядків»: значення має бути не більше 100".into()
                ),
                (
                    "kind".into(),
                    "Поле «Вид»: недопустиме значення «c» (допустимі: a, b)".into()
                ),
                (
                    "goods[1].qty".into(),
                    "goods, рядок 2: не заповнено поле «Кількість»".into()
                ),
                (
                    "goods[1].price".into(),
                    "goods, рядок 2: поле «Ціна»: некоректна ціна".into()
                ),
                (
                    "tags[1]".into(),
                    "tags, рядок 2: параметр «tags[1]»: має бути не більше 3 символів".into()
                ),
            ]
        );
    }

    #[test]
    fn format_errors_name_the_expected_type() {
        let errors = run(
            json!({"name": "string", "doc": "any_object", "rows": {"list_of": "string"}}),
            json!({"name": {"a": 1}, "doc": 5, "rows": 7}),
        );
        assert_eq!(errors[0].1, "Поле «Найменування»: очікується текст");
        assert_eq!(errors[1].1, "Поле «Документ»: очікується об'єкт");
        assert_eq!(errors[2].1, "Параметр «rows»: очікується список");
    }

    #[test]
    fn number_limits_come_from_the_kernel() {
        let errors = run(
            json!({"amount": "amount", "rate": "rate", "from": "date"}),
            json!({"amount": "99999999999999", "rate": "2000000", "from": "1800-01-01"}),
        );
        assert_eq!(
            errors[0].1,
            "Поле «Сума»: значення перевищує допустиму межу ±10 000 000 000 000"
        );
        assert!(
            errors[1]
                .1
                .starts_with("Поле «Курс»: значення перевищує допустиму межу ±")
        );
        assert_eq!(
            errors[2].1,
            "Поле «Початок періоду»: дата «1800-01-01» поза допустимим діапазоном: рік має бути від 1900 до 2200"
        );
    }

    #[test]
    fn livr_2_5_codes_have_ukrainian_texts() {
        // 2026-10-18T00:00:00Z
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_792_281_600);
        let errors = run_at(
            now,
            json!({
                "id": "uuid",
                "amount": {"max_decimals": 2},
                "code": "digits",
                "from": {"iso_date": {"min": "2026-01-01"}},
                "to": {"iso_date": {"max": "today"}},
                "at": {"iso_datetime": {"max": "2026-01-01"}},
                "codes": {"list_length": [1, 3]},
                "tags": "unique",
                "bankAccount": "iban",
                "status": {"not_one_of": ["DELETED"]},
            }),
            json!({"id": "x", "amount": "1.234", "code": "12a", "from": "2025-12-31",
                   "to": "2026-10-19", "at": "2026-01-02T00:00Z", "codes": [],
                   "tags": ["a", "a"], "bankAccount": "UA00", "status": "DELETED"}),
        );
        let messages: Vec<&str> = errors.iter().map(|(_, m)| m.as_str()).collect();
        assert_eq!(
            messages,
            vec![
                "Поле «Ідентифікатор»: некоректний ідентифікатор",
                "Поле «Сума»: має бути не більше 2 знаків після коми",
                "Поле «Код»: очікуються лише цифри",
                "Поле «Початок періоду»: дата має бути не раніше 2026-01-01",
                "Поле «Кінець періоду»: дата має бути не пізніше сьогоднішньої дати",
                "Параметр «at»: дата й час мають бути не пізніше 2026-01-01 (UTC)",
                "Поле «Коди»: кількість елементів має бути не менше 1",
                "Параметр «tags»: елементи списку повторюються",
                "Поле «Банківський рахунок»: IBAN «UA00» містить 4 знаки, а IBAN українського \
                 банку — 29 знаків (UA і 27 цифр)",
                "Поле «Стан»: недопустиме значення «DELETED»",
            ]
        );
    }

    #[test]
    fn paths_and_indexes() {
        assert_eq!(
            path_text(&[
                Seg::Field("a".into()),
                Seg::Index(2),
                Seg::Field("b".into())
            ]),
            "a[2].b"
        );
    }

    /// The texts the program refines and the kinds of fields of the metadata.
    #[test]
    fn the_program_refines_iban_and_time_texts() {
        let errors = run(
            json!({"bankAccount": ["iban", {"like": "^UA\\d{27}$"}],
                   "iban": ["iban", {"like": "^UA\\d{27}$"}],
                   "at": {"like": crate::meta::TIME_PATTERN}}),
            json!({"bankAccount": "UA213223130000026007233566002",
                   "iban": "PL61109010140000071219812874", "at": "25:00"}),
        );
        // WRONG_IBAN: the problem named by the IBAN policy of the kernel
        let problem = kernel::requisites::iban_problem("UA213223130000026007233566002").unwrap();
        assert_eq!(
            errors[0].1,
            format!("Поле «Банківський рахунок»: {problem}")
        );
        // WRONG_FORMAT of the `like` after `iban`, a valid IBAN of another country
        assert_eq!(
            errors[1].1,
            "Параметр «iban»: некоректний номер рахунку IBAN"
        );
        assert_eq!(
            errors[2].1,
            "Параметр «at»: некоректний час «25:00»: очікується ГГ:ХВ, наприклад 08:30"
        );
        assert_eq!(hint(FieldKind::Enum), Some(rpc_kit::FieldHint::Choice));
        assert_eq!(hint(FieldKind::Amount), None);
    }
}
