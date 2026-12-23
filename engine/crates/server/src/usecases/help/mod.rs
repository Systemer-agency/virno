//! `help.*`: the help «Можливості програми» (`engine/docs/help/`) and the book of accounting rules
//! (`docs/accounting/`) for any API client, as pages embedded into the program binary
//! (`crate::help::library`). The methods only read and are open to any logged-in user or agent
//! token, «Лише читання» included (`ServerAccess::Base(Access::Public)`). The book is not served
//! without a login: it was never served over HTTP, and it names development tickets and unchecked
//! norms. The help of the login screen stays at `GET /help/*`. The methods work in every server
//! mode and wait in a separate small queue ([`crate::usecases::Queue::Help`]), so a search that is
//! building its index does not hold up the login and the other server methods.

pub mod page_get;
pub mod page_list;
pub mod search;

use schemars::JsonSchema;
use serde::Serialize;

use crate::help::library::{Page, PageStatus, Part};

/// The labels of the input fields.
pub const LABELS: &[(&str, &str)] = &[
    ("id", "Сторінка"),
    ("anchor", "Розділ сторінки"),
    ("from", "З рядка"),
    ("part", "Частина довідки"),
    ("query", "Запит"),
    ("limit", "Скільки сторінок"),
];

/// The hint of `part`.
pub const PART_HINT: (&str, &str) = (
    "part",
    "FEATURES — «Можливості програми», BOOK — книга облікових правил; без нього — обидві",
);

/// A page of the help.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageItem {
    /// `sales` (FEATURES); `book`, `book/trade`, `book/trade/trade-1` (BOOK).
    pub id: String,
    pub part: Part,
    pub title: String,
    /// The section in the FEATURES table of contents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// The book page that this one is a part of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// FEATURES only; `PLANNED` means not written yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<PageStatus>,
    /// For a part of a book area, its number (2 for `trade-2`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_number: Option<u32>,
    /// The total number of parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_count: Option<u32>,
}

impl PageItem {
    pub fn of(p: &Page) -> PageItem {
        PageItem {
            id: p.id.clone(),
            part: p.part,
            title: p.title.clone(),
            section: p.section.clone(),
            parent: p.parent.clone(),
            status: p.status,
            part_number: p.part_of.map(|(n, _)| n),
            part_count: p.part_of.map(|(_, c)| c),
        }
    }
}
