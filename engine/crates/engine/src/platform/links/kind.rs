//! The kinds of links between two documents: a closed list in the core, declared once.
//! `rpc.discover` (`components.schemas.LinkKind` with `x-enumLabels` and `x-groupLabels`), the
//! field metadata (`FieldMeta::link`), the tree of related documents and the help all read it from
//! here.
//!
//! A document field that refers to another document states the link kind in its type,
//! [`Link<K, T>`](crate::typed::Link), where `K` is one of the markers below. The marker trait
//! [`LinkKindMarker`] is sealed, so a module cannot declare its own kind, and the client can handle
//! every kind with an exhaustive `switch`.

use crate::platform::api::openrpc::extensions::Ext;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The kind of a link: how the referring document (the child in the tree) relates to the document
/// it refers to (the parent). The variants are ordered by specificity: a pair of documents linked
/// in several ways shows the first of its kinds and lists the rest in `also`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LinkKind {
    /// РК → ПН; коригування реалізації чи надходження; зняття дисциплінарного стягнення.
    #[value(code = "CORRECTS")]
    Corrects,
    /// Повернення від покупця, постачальнику, з доставки; повернення за операцією виведення
    /// капіталу.
    #[value(code = "RETURNS")]
    Returns,
    /// Надходження банку чи каси → рахунок на оплату; виплата → акт ЦПХ.
    #[value(code = "PAYS")]
    Pays,
    /// Зведена ПН → її джерела.
    #[value(code = "CONSOLIDATES")]
    Consolidates,
    /// ПН → документ першої події; РК → підстава коригування; вхідна ПН → надходження.
    #[value(code = "TAX_DOCUMENT")]
    TaxDocument,
    /// Вимога й випуск → виробниче замовлення; списання ПММ → подорожній лист; списання й лишки
    /// → інвентаризація; МД → надходження.
    #[value(code = "EXECUTES")]
    Executes,
    /// Декрет → декрет; поновлення відсторонення; інвентаризація → попередня.
    #[value(code = "CONTINUES")]
    Continues,
    /// Нарахування → лікарняний, аванс, відпустка; табель → наказ.
    #[value(code = "SOURCE")]
    Source,
    /// Ручна операція → партія; скарга → ПН.
    #[value(code = "MENTIONS")]
    Mentions,
    /// «Введення на підставі»: стовпець `based_on_id` документа.
    #[value(code = "BASED_ON")]
    BasedOn,
}

impl LinkKind {
    /// The words in the row of the document that refers («оплачує»).
    pub const fn row_label(self) -> &'static str {
        match self {
            LinkKind::Corrects => "коригує",
            LinkKind::Returns => "повернення за",
            LinkKind::Pays => "оплачує",
            LinkKind::Consolidates => "зведена з",
            LinkKind::TaxDocument => "податковий документ до",
            LinkKind::Executes => "виконує",
            LinkKind::Continues => "продовжує",
            LinkKind::Source => "дані з",
            LinkKind::Mentions => "згадує",
            LinkKind::BasedOn => "на підставі",
        }
    }

    /// The name of the group shown under the referred document («Оплати»).
    pub const fn group_label(self) -> &'static str {
        match self {
            LinkKind::Corrects => "Коригування",
            LinkKind::Returns => "Повернення",
            LinkKind::Pays => "Оплати",
            LinkKind::Consolidates => "Увійшов до зведених ПН",
            LinkKind::TaxDocument => "Податкові документи",
            LinkKind::Executes => "Виконання",
            LinkKind::Continues => "Продовження",
            LinkKind::Source => "Використано в",
            LinkKind::Mentions => "Згадано в",
            LinkKind::BasedOn => "Введено на підставі",
        }
    }

    /// The position in specificity order (0 is the most specific): the index of the kind in
    /// [`LinkKind::ALL`] (a test keeps the two in the same order).
    pub const fn rank(self) -> usize {
        match self {
            LinkKind::Corrects => 0,
            LinkKind::Returns => 1,
            LinkKind::Pays => 2,
            LinkKind::Consolidates => 3,
            LinkKind::TaxDocument => 4,
            LinkKind::Executes => 5,
            LinkKind::Continues => 6,
            LinkKind::Source => 7,
            LinkKind::Mentions => 8,
            LinkKind::BasedOn => 9,
        }
    }

    /// The schema of `components.schemas.LinkKind`: the codes in the order of specificity, the
    /// words of the row (`x-enumLabels`) and of the group (`x-groupLabels`).
    pub fn schema_value() -> Value {
        let rows: Map<String, Value> = LinkKind::ALL
            .iter()
            .map(|k| (k.code().to_string(), json!(k.row_label())))
            .collect();
        let groups: Map<String, Value> = LinkKind::ALL
            .iter()
            .map(|k| (k.code().to_string(), json!(k.group_label())))
            .collect();
        json!({
            "type": "string",
            "enum": LinkKind::ALL.iter().map(|k| k.code()).collect::<Vec<_>>(),
            (Ext::EnumLabels.key()): rows,
            (Ext::GroupLabels.key()): groups,
        })
    }
}

impl std::fmt::Display for LinkKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl JsonSchema for LinkKind {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "LinkKind".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::Schema::try_from(LinkKind::schema_value())
            .unwrap_or_else(|_| schemars::Schema::default())
    }
}

mod sealed {
    pub trait Sealed {}
}

/// A marker of a link kind: the `K` of [`Link<K, T>`](crate::typed::Link). Sealed: the ten markers
/// in this module are all the kinds there are (a module cannot add one: `engine-seal`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a kind of link of the core",
    label = "a kind of link: `engine::links::{{Pays, Corrects, Returns, …}}`"
)]
pub trait LinkKindMarker: sealed::Sealed + 'static {
    /// The kind.
    const KIND: LinkKind;
}

macro_rules! kinds {
    ($($(#[$m:meta])* $name:ident = $kind:ident;)*) => {
        $(
            $(#[$m])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $name;
            impl sealed::Sealed for $name {}
            impl LinkKindMarker for $name {
                const KIND: LinkKind = LinkKind::$kind;
            }
        )*
    };
}

kinds! {
    /// «коригує» ([`LinkKind::Corrects`]).
    Corrects = Corrects;
    /// «повернення за» ([`LinkKind::Returns`]).
    Returns = Returns;
    /// «оплачує» ([`LinkKind::Pays`]).
    Pays = Pays;
    /// «зведена з» ([`LinkKind::Consolidates`]).
    Consolidates = Consolidates;
    /// «податковий документ до» ([`LinkKind::TaxDocument`]).
    TaxDocument = TaxDocument;
    /// «виконує» ([`LinkKind::Executes`]).
    Executes = Executes;
    /// «продовжує» ([`LinkKind::Continues`]).
    Continues = Continues;
    /// «дані з» ([`LinkKind::Source`]).
    Source = Source;
    /// «згадує» ([`LinkKind::Mentions`]).
    Mentions = Mentions;
    /// «на підставі» ([`LinkKind::BasedOn`]): the column `based_on_id`. A field of this kind is
    /// also a base that the document was entered from.
    BasedOn = BasedOn;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_are_those_of_serde_and_parse_back() {
        for &k in LinkKind::ALL {
            assert_eq!(serde_json::to_value(k).unwrap(), json!(k.code()));
            assert_eq!(LinkKind::parse(k.code()), Some(k));
        }
        assert_eq!(LinkKind::parse("OTHER"), None);
    }

    #[test]
    fn the_order_of_specificity_is_that_of_the_contract() {
        // The order of `enum` is the specificity order
        let codes: Vec<&str> = LinkKind::ALL.iter().map(|k| k.code()).collect();
        assert_eq!(
            codes,
            [
                "CORRECTS",
                "RETURNS",
                "PAYS",
                "CONSOLIDATES",
                "TAX_DOCUMENT",
                "EXECUTES",
                "CONTINUES",
                "SOURCE",
                "MENTIONS",
                "BASED_ON"
            ]
        );
        let mut sorted = LinkKind::ALL.to_vec();
        sorted.sort();
        assert_eq!(sorted, LinkKind::ALL, "Ord is the order of specificity");
        assert_eq!(LinkKind::Corrects.rank(), 0);
        assert_eq!(LinkKind::BasedOn.rank(), 9);
        for (i, k) in LinkKind::ALL.iter().copied().enumerate() {
            assert_eq!(k.rank(), i, "{k:?}");
        }
    }

    #[test]
    fn the_schema_names_both_labels_of_every_kind() {
        let s = LinkKind::schema_value();
        assert_eq!(s["enum"].as_array().unwrap().len(), 10);
        assert_eq!(s["x-enumLabels"]["PAYS"], "оплачує");
        assert_eq!(s["x-groupLabels"]["PAYS"], "Оплати");
        assert_eq!(s["x-groupLabels"]["BASED_ON"], "Введено на підставі");
    }
}
