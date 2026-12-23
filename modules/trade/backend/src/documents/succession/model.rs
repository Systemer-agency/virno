//! «Правонаступництво» as a structure: the header [`SuccessionHeader`], the table of the
//! settlements that pass ([`SuccessionTables`]) and the totals [`SuccessionTotals`].

use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::settlements::{CUSTOMER_SIDE, SUPPLIER_SIDE, Side};
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Ref};

use crate::documents::fields;

engine::document_kind!(
    /// «Правонаступництво».
    pub Succession = "trade.succession"
);
engine::typed_document!(
    Succession => header = SuccessionHeader, tables = SuccessionTables, totals = SuccessionTotals
);

/// The form of the predecessor's reorganization (ЦКУ ст. 104 ч. 1).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reorganization {
    /// Злиття (ЦКУ ст. 107): the successor is a new person, by the act of transfer.
    #[value(code = "MERGER", label = "Злиття")]
    Merger,
    /// Приєднання: the successor is the person the predecessor joins, by the act of transfer.
    #[value(code = "ACCESSION", label = "Приєднання")]
    Accession,
    /// Поділ (ст. 109): several successors by the distribution balance.
    #[value(code = "DIVISION", label = "Поділ")]
    Division,
    /// Виділ (ст. 109): the predecessor continues to exist; a part passes by the distribution
    /// balance.
    #[value(code = "SPIN_OFF", label = "Виділ")]
    SpinOff,
    /// Перетворення (ст. 108): the successor takes everything.
    #[value(code = "TRANSFORMATION", label = "Перетворення")]
    Transformation,
}

/// The header of «Правонаступництво»: the predecessor; the successor of the whole (a merger, an
/// accession, a transformation) or of the rows that name none; the form of reorganization and the
/// act.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SuccessionHeader {
    /// The reorganized counterparty whose settlements pass.
    #[field(
        label = "Контрагент",
        party(settles),
        hint = "Попередник — реорганізований контрагент, розрахунки якого переходять"
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Правонаступник",
        party(role = crate::model::roles::SUCCESSOR),
        hint = "Особа, до якої переходять права й обов'язки (ЦКУ ст. 104 ч. 1); за поділу — правонаступник рядків без власного"
    )]
    pub successor: Ref<Counterparty>,
    #[field(
        label = "Форма реорганізації",
        default_value(json!(Reorganization::Accession.code()))
    )]
    pub reorganization: Reorganization,
    #[field(
        label = "Підстава",
        hint = "Документ, за яким переходять права й обов'язки (ЦКУ ст. 107 ч. 2, ст. 109), і дата запису в ЄДР про припинення попередника (ст. 104 ч. 5)"
    )]
    pub basis: Option<String>,
}

/// A row of «Розрахунки»: the balance of the predecessor under its contract and the contract of
/// the successor it passes to.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SuccessionRow {
    #[field(
        label = "Сторона",
        hint = "Сторона розрахунків: покупець (361, 681) чи постачальник (631, 371)"
    )]
    pub side: Side,
    #[field(
        label = "Договір",
        ctor = fields::party_contract(
            SuccessionHeader::F.counterparty.name(),
            Self::F.side.name(),
            &[
                (Side::Customer.code(), CUSTOMER_SIDE),
                (Side::Supplier.code(), SUPPLIER_SIDE),
            ]
        ),
        hint = "Договір попередника"
    )]
    pub contract: Ref<Contract>,
    /// The successor of the row when it differs from that of the header (a division by the
    /// distribution balance).
    #[field(
        label = "Правонаступник",
        party(role = crate::model::roles::SUCCESSOR),
        hint = "Лише за поділу чи виділу, коли розрахунок переходить не до правонаступника з шапки"
    )]
    pub successor: Option<Ref<Counterparty>>,
    #[field(
        label = "Договір правонаступника",
        ctor = fields::party_contract(
            SuccessionHeader::F.successor.name(),
            Self::F.side.name(),
            &[
                (Side::Customer.code(), CUSTOMER_SIDE),
                (Side::Supplier.code(), SUPPLIER_SIDE),
            ]
        )
    )]
    pub successor_contract: Ref<Contract>,
    /// The balance of the predecessor's contract on the date: a debt positive, an advance
    /// negative (filled).
    #[field(
        label = "Залишок на дату",
        read_only,
        hint = "Борг — зі знаком «+», аванс — зі знаком «−»"
    )]
    pub rest: Option<Amount>,
    #[field(label = "Сума", hint = "Сума, що переходить до правонаступника")]
    pub amount: Amount,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct SuccessionTables {
    #[table(label = "Рядки")]
    pub rows: Vec<SuccessionRow>,
}

/// The totals: the amounts that pass.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct SuccessionTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}
