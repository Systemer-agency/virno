//! The role of a VAT entry: what an entry on 641 «Розрахунки за податками» (subconto «ПДВ»), 643
//! «Податкові зобов'язання» or 644 «Податковий кредит» is for the VAT return. It is a closed enum
//! ([`VatPostingRole`]) that every reader matches exhaustively, instead of guessing the meaning
//! from the account on the other side.
//!
//! The reconciliation of the return with the books (`vat.declaration_matches_ledger` of `mod-vat`)
//! sums only the roles that are lines of the return (the liabilities, with the adjustments of the
//! current period, and the tax credit), **by the period of the return the entry belongs to**
//! ([`VatPosting::declared`]: the credit of a tax invoice of type 14 registered in time belongs to
//! the month it was drawn up; a decreasing adjustment registered after its month belongs to its
//! month). The controls of 643 / 644 take the waiting VAT ([`VatPostingRole::Pending`]) the same
//! way whatever document booked it.
//!
//! **The role is not stored** (by design: a new column of `led_core_gl_entries` would mean an epoch
//! for nothing). It is derived from the entry, in this order ([`RoleReader::role`]):
//!
//! 1. for a manual operation, the role that its row names (the field «Роль ПДВ» of a row,
//!    [`crate::accounting::docs::manual_operation`]: «ручна операція — з виду операції»);
//! 2. the module that owns the document (or the calculator) of the entry, when the shape of the
//!    entry alone does not tell its role or its period (the port
//!    [`crate::accounting::ports::VatPostingRoles`]: a tax invoice of type 14 books its liability
//!    Дт 644 Кт 641, which has the shape of a decrease of the credit; a decreasing adjustment
//!    belongs to the period of its month);
//! 3. the core registry of shapes ([`of_shape`]): the templates that the core constructors build
//!    ([`VatEntry`]; `liability::{supply, direct, advance}`), one exhaustive `match` over the kinds
//!    of the two sides ([`SideKind`]), so a new kind of account does not compile without its role.
//!
//! The roles: the liabilities; the tax credit; the adjustments of the current period (of the
//! liabilities, of the credit); the corrections of past periods (a clarifying calculation, an act
//! of an audit: not in the lines of the current return); a fine and a penalty; the payment; the
//! refund from the budget (the budget refund); an offset between taxes; a technical transfer (643 /
//! 644 ↔ 641); an opening balance; and the VAT waiting on 643 / 644 without 641 (the advance, the
//! decrease waiting for its adjustment, the credit waiting for the tax invoice of the supplier),
//! which is no line of the return until it moves to 641.

use std::collections::HashMap;

use kernel::{Amount, Date, Id, Period};

use crate::accounting::chart::acc;
use crate::error::Result;
use crate::gl::GlEntry;
use crate::platform::document::Document;
use crate::platform::ledger::gl::StoredGlEntry;
use crate::posting::PostingReads;
use crate::typed::Account;

/// The role of an entry of VAT (see the module documentation). The codes are the values of the
/// field «Роль ПДВ» of a row of a manual operation.
#[derive(crate::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VatPostingRole {
    /// The tax liabilities of the period (lines 1–7 of the return): Кт 641 (ПДВ) of the first-event
    /// document (ПКУ п. 187.1). Дт 641 against the revenue or the customer decreases them.
    #[value(code = "LIABILITY", label = "Податкові зобов'язання")]
    Liability,
    /// The tax credit of the period (lines 10–15): Дт 641 (ПДВ) against 644, 377, 372 … (ПКУ
    /// п. 198.2, 198.6, 201.11, 201.12).
    #[value(code = "CREDIT", label = "Податковий кредит")]
    Credit,
    /// An adjustment of the liabilities in the return of the current period: a registered
    /// decreasing adjustment, Дт 641 Кт 643 (ПКУ п. 192.1).
    #[value(
        code = "LIABILITY_ADJUSTMENT",
        label = "Коригування податкових зобов'язань поточного періоду"
    )]
    LiabilityAdjustment,
    /// An adjustment of the credit in the return of the current period: an adjustment from the
    /// supplier, line 15 of the accountant's statement (ПКУ п. 192.1, 198.5).
    #[value(
        code = "CREDIT_ADJUSTMENT",
        label = "Коригування податкового кредиту поточного періоду"
    )]
    CreditAdjustment,
    /// A correction of a past period (a clarifying calculation, ПКУ п. 50.1; an act of an audit):
    /// not in the lines of the current return.
    #[value(
        code = "PAST_CORRECTION",
        label = "Виправлення минулого періоду (уточнюючий розрахунок)"
    )]
    PastCorrection,
    /// A fine or a penalty (ПКУ п. 50.1, 123.1, ст. 129): Дт 948 Кт 641.
    #[value(code = "PENALTY", label = "Штраф, пеня")]
    Penalty,
    /// The payment of the tax to the budget (ПКУ п. 200.1, 203.2): Дт 641 Кт 31x.
    #[value(code = "PAYMENT", label = "Сплата до бюджету")]
    Payment,
    /// The refund from the budget, the budget refund (ПКУ п. 200.4 «а»): Дт 31x Кт 641.
    #[value(
        code = "REFUND",
        label = "Повернення з бюджету, бюджетне відшкодування"
    )]
    Refund,
    /// An offset between taxes (ПКУ п. 200.4 «б»): Дт 641 (another tax) Кт 641 (ПДВ).
    #[value(code = "OFFSET", label = "Залік між податками")]
    Offset,
    /// A technical transfer of a balance between 643 / 644 and 641 without a tax document.
    #[value(code = "TRANSFER", label = "Технічне перенесення між 643, 644 і 641")]
    Transfer,
    /// An opening balance (against 00).
    #[value(code = "OPENING", label = "Вступний залишок")]
    Opening,
    /// VAT waiting on 643 / 644 without 641 (the VAT of an advance closed by a shipment, a decrease
    /// waiting for its adjustment, the credit waiting for the tax invoice of the supplier): not yet
    /// a line of the return.
    #[value(
        code = "PENDING",
        label = "ПДВ, що чекає на 643, 644 (не в декларації)"
    )]
    Pending,
}

/// The part of the VAT return a role is a line of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeclarationPart {
    /// The liabilities (lines 1–7, summed into line 9).
    Liabilities,
    /// The tax credit (lines 10–15, summed into line 17 without line 16).
    Credit,
}

impl VatPostingRole {
    /// The part of the current period's return that the role is a line of; `None` if it is no line
    /// of the current return.
    pub fn part(self) -> Option<DeclarationPart> {
        match self {
            VatPostingRole::Liability | VatPostingRole::LiabilityAdjustment => {
                Some(DeclarationPart::Liabilities)
            }
            VatPostingRole::Credit | VatPostingRole::CreditAdjustment => {
                Some(DeclarationPart::Credit)
            }
            VatPostingRole::PastCorrection
            | VatPostingRole::Penalty
            | VatPostingRole::Payment
            | VatPostingRole::Refund
            | VatPostingRole::Offset
            | VatPostingRole::Transfer
            | VatPostingRole::Opening
            | VatPostingRole::Pending => None,
        }
    }

    /// Whether the role moves a balance that the controls of 643 / 644 accept as it is, without
    /// expecting it from the first event or the tax documents: an opening balance, a technical
    /// transfer.
    pub fn is_given(self) -> bool {
        match self {
            VatPostingRole::Opening | VatPostingRole::Transfer => true,
            VatPostingRole::Liability
            | VatPostingRole::Credit
            | VatPostingRole::LiabilityAdjustment
            | VatPostingRole::CreditAdjustment
            | VatPostingRole::PastCorrection
            | VatPostingRole::Penalty
            | VatPostingRole::Payment
            | VatPostingRole::Refund
            | VatPostingRole::Offset
            | VatPostingRole::Pending => false,
        }
    }
}

/// Where the role of an entry comes from ([`RoleReader::role`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleSource {
    /// The row of a manual operation names it (the field «Роль ПДВ»).
    Named,
    /// The module that owns the document gives it (the port
    /// [`crate::accounting::ports::VatPostingRoles`]).
    Owner,
    /// The core registry of shapes ([`of_shape`]): a document of a module.
    Shape,
    /// A row of a manual operation that names no role: the role comes from its shape, but a control
    /// must not guess the meaning of a manual entry from the account on the other side («ручна Дт
    /// 644 без ролі — попередження „роль ПДВ не вказана“»).
    Unnamed,
}

/// The role of an entry, with the date that determines the return period it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VatPosting {
    pub role: VatPostingRole,
    /// The day that determines the return period the entry belongs to (the date of the entry unless
    /// the owner of the document says otherwise).
    pub declared: Date,
    /// Where the role comes from.
    pub source: RoleSource,
}

impl VatPosting {
    /// A role the module that owns the document of the entry tells (the port
    /// [`crate::accounting::ports::VatPostingRoles`]).
    pub fn new(role: VatPostingRole, declared: Date) -> Self {
        VatPosting {
            role,
            declared,
            source: RoleSource::Owner,
        }
    }

    fn from(role: VatPostingRole, declared: Date, source: RoleSource) -> Self {
        VatPosting {
            role,
            declared,
            source,
        }
    }

    /// The part of the `period` return that the entry is a line of: the part of its role, if the
    /// entry belongs to the period.
    pub fn part_in(&self, period: Period) -> Option<DeclarationPart> {
        self.role.part().filter(|_| period.contains(self.declared))
    }
}

/// The kinds of an entry side that the registry of shapes distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideKind {
    /// 641 with the subconto «ПДВ».
    Vat641,
    /// 641 with another tax, 642, 65 — a payment to the budget other than VAT.
    OtherTax,
    /// 643 «Податкові зобов'язання».
    Liabilities643,
    /// 644 «Податковий кредит».
    Credit644,
    /// The money: 30, 31, 33 ([`acc::MONEY`]).
    Money,
    /// 00 — the opening balances.
    Opening,
    /// 948 «Визнані штрафи, пені, неустойки».
    Fines,
    /// The revenue (70, 71) and the customers (36): a decrease of the liabilities without an
    /// adjustment is booked against them.
    RevenueOrCustomer,
    /// The accounts that a credit without 644 comes from: 377 (the customs declaration, п. 201.12),
    /// 372 (an advance report, п. 201.11).
    CreditSource,
    /// Any other account.
    Other,
}

impl SideKind {
    /// Determines the kind of a side from its account and first subconto (`vat_tax` is the id of
    /// the tax «ПДВ»).
    pub fn of(account: &Account, sub0: Option<&str>, vat_tax: Option<&str>) -> SideKind {
        if acc::TAXES.covers(account) {
            return if vat_tax.is_some() && sub0 == vat_tax {
                SideKind::Vat641
            } else {
                SideKind::OtherTax
            };
        }
        if acc::TAX_LIABILITIES.covers(account) {
            SideKind::Liabilities643
        } else if acc::TAX_CREDIT.covers(account) {
            SideKind::Credit644
        } else if acc::MANDATORY_PAYMENTS.covers(account)
            || acc::INSURANCE_SETTLEMENTS.covers(account)
        {
            SideKind::OtherTax
        } else if acc::MONEY.covers(account) {
            SideKind::Money
        } else if acc::OPENING_BALANCES.covers(account) {
            SideKind::Opening
        } else if acc::FINES_RECOGNIZED.covers(account) {
            SideKind::Fines
        } else if acc::SALES_REVENUE.covers(account)
            || acc::OTHER_OPERATING_INCOME.covers(account)
            || acc::CUSTOMERS.covers(account)
        {
            SideKind::RevenueOrCustomer
        } else if acc::OTHER_DEBTORS.covers(account) || acc::ACCOUNTABLE_PERSONS.covers(account) {
            SideKind::CreditSource
        } else {
            SideKind::Other
        }
    }

    fn is_vat(self) -> bool {
        matches!(
            self,
            SideKind::Vat641 | SideKind::Liabilities643 | SideKind::Credit644
        )
    }
}

/// The role of an entry by its shape alone, from the core registry of templates (see the module
/// documentation). `None` if it is not a VAT entry (no side on 641 «ПДВ», 643 or 644).
pub fn of_shape(e: &GlEntry, vat_tax: Option<&str>) -> Option<VatPostingRole> {
    let dr = SideKind::of(&e.dr, e.dr_sub[0].as_deref(), vat_tax);
    let cr = SideKind::of(&e.cr, e.cr_sub[0].as_deref(), vat_tax);
    by_kinds(dr, cr)
}

/// [`of_shape`] over the kinds of the two sides.
pub fn by_kinds(dr: SideKind, cr: SideKind) -> Option<VatPostingRole> {
    use SideKind as K;
    use VatPostingRole as R;
    if !dr.is_vat() && !cr.is_vat() {
        return None;
    }
    Some(match (dr, cr) {
        // A move between the subaccounts of 641 «ПДВ».
        (K::Vat641, K::Vat641) => R::Transfer,
        // Дт 641 «ПДВ»: what decreases the debt to the budget
        (K::Vat641, K::Money) => R::Payment,
        (K::Vat641, K::Opening) => R::Opening,
        (K::Vat641, K::Fines) => R::Penalty,
        (K::Vat641, K::OtherTax) => R::Offset,
        // A registered decreasing adjustment closes the decrease waiting on 643 (п. 192.1).
        (K::Vat641, K::Liabilities643) => R::LiabilityAdjustment,
        // This decreases the liabilities without an adjustment.
        (K::Vat641, K::RevenueOrCustomer) => R::Liability,
        (K::Vat641, K::Credit644 | K::CreditSource | K::Other) => R::Credit,
        // Кт 641 «ПДВ»: what increases the debt to the budget
        (K::Money, K::Vat641) => R::Refund,
        (K::Opening, K::Vat641) => R::Opening,
        (K::Fines, K::Vat641) => R::Penalty,
        (K::OtherTax, K::Vat641) => R::Offset,
        // A decrease of the credit (an adjustment of the supplier, line 15, the credit not covered
        // by the first event taken back; a tax invoice of type 14 is its module's).
        (K::Credit644 | K::CreditSource, K::Vat641) => R::Credit,
        (K::Liabilities643 | K::RevenueOrCustomer | K::Other, K::Vat641) => R::Liability,
        // 643 / 644 without 641 «ПДВ»
        (K::Opening, _) | (_, K::Opening) => R::Opening,
        (
            K::Liabilities643 | K::Credit644,
            K::Liabilities643
            | K::Credit644
            | K::OtherTax
            | K::Money
            | K::Fines
            | K::RevenueOrCustomer
            | K::CreditSource
            | K::Other,
        )
        | (
            K::OtherTax | K::Money | K::Fines | K::RevenueOrCustomer | K::CreditSource | K::Other,
            K::Liabilities643 | K::Credit644,
        ) => R::Pending,
        // Neither side is a VAT account; the function has already returned above.
        (
            K::OtherTax | K::Money | K::Fines | K::RevenueOrCustomer | K::CreditSource | K::Other,
            K::OtherTax | K::Money | K::Fines | K::RevenueOrCustomer | K::CreditSource | K::Other,
        ) => return None,
    })
}

/// The effect of an entry on a part of the return. Кт 641 «ПДВ» increases the liabilities and Дт
/// 641 «ПДВ» decreases them; for the credit it is the other way round. An entry that is not on 641
/// «ПДВ» (or is on both sides) changes neither.
pub fn effect(e: &GlEntry, vat_tax: Option<&str>, part: DeclarationPart) -> Amount {
    let dr = SideKind::of(&e.dr, e.dr_sub[0].as_deref(), vat_tax) == SideKind::Vat641;
    let cr = SideKind::of(&e.cr, e.cr_sub[0].as_deref(), vat_tax) == SideKind::Vat641;
    let on_credit_side = match (dr, cr) {
        (true, false) => false,
        (false, true) => true,
        (true, true) | (false, false) => return Amount::ZERO,
    };
    match (part, on_credit_side) {
        (DeclarationPart::Liabilities, true) | (DeclarationPart::Credit, false) => e.amount,
        (DeclarationPart::Liabilities, false) | (DeclarationPart::Credit, true) => -e.amount,
    }
}

/// The code of the field «Роль ПДВ» of a row of a manual operation.
pub const MANUAL_ROLE_FIELD: &str = "vatRole";

/// Reads the roles of stored entries (see the module documentation), with the documents of the
/// entries and the id of the tax «ПДВ» read once.
pub struct RoleReader<'a> {
    ctx: &'a dyn PostingReads,
    vat_tax: Option<String>,
    docs: HashMap<Id, Option<Document>>,
}

impl<'a> RoleReader<'a> {
    pub fn new(ctx: &'a dyn PostingReads) -> Result<Self> {
        Ok(RoleReader {
            ctx,
            vat_tax: super::liability::vat_tax_id(ctx)?,
            docs: HashMap::new(),
        })
    }

    /// The id of the tax «ПДВ» (the subconto of 641).
    pub fn vat_tax(&self) -> Option<&str> {
        self.vat_tax.as_deref()
    }

    /// The document of an entry (read once).
    pub fn document(&mut self, id: &Id) -> Result<Option<&Document>> {
        if !self.docs.contains_key(id) {
            let d = self.ctx.document_opt(id)?;
            self.docs.insert(*id, d);
        }
        Ok(self.docs.get(id).and_then(Option::as_ref))
    }

    /// The role of a stored entry with its period; `None` if it is not a VAT entry.
    pub fn role(&mut self, e: &StoredGlEntry) -> Result<Option<VatPosting>> {
        let Some(shape) = of_shape(&e.entry, self.vat_tax.as_deref()) else {
            return Ok(None);
        };
        let date = e.moment.date;
        let ctx = self.ctx;
        let doc = self.document(&e.recorder_id)?;
        if let Some(d) = doc
            && let Some(named) = manual_role(d, e)?
        {
            return Ok(Some(match named {
                Some(role) => VatPosting::from(role, date, RoleSource::Named),
                None => VatPosting::from(shape, date, RoleSource::Unnamed),
            }));
        }
        for port in ctx
            .app()
            .contributions::<dyn crate::accounting::ports::VatPostingRoles>()
        {
            if let Some(p) = port.item().role(ctx, doc, e)? {
                return Ok(Some(p));
            }
        }
        Ok(Some(VatPosting::from(shape, date, RoleSource::Shape)))
    }

    /// The effect of an entry on a part of the return ([`effect`]).
    pub fn effect(&self, e: &GlEntry, part: DeclarationPart) -> Amount {
        effect(e, self.vat_tax.as_deref(), part)
    }
}

/// The role that a row of a manual operation names for its entry. The entries of a manual operation
/// are its rows in their order: the row is the line of the entry − 1. `None` if it is not an entry
/// of a row of a manual operation; `Some(None)` if the row names no role.
fn manual_role(doc: &Document, e: &StoredGlEntry) -> Result<Option<Option<VatPostingRole>>> {
    use crate::typed::Kind;
    if doc.doc_type != crate::accounting::docs::ManualOperation::CODE || e.source != "primary" {
        return Ok(None);
    }
    let row = usize::try_from(e.line_no - 1).map_err(|_| {
        crate::error::Error::internal(format!(
            "проводка ручної операції з номером рядка {}",
            e.line_no
        ))
    })?;
    // An entry past the rows is one the program added itself (the VAT of an advance moved between
    // contracts), so its shape gives the role.
    let entries = crate::accounting::docs::ManualOperationTables::F
        .entries
        .name();
    let Some(row) = doc.tables.get(entries).and_then(|rows| rows.get(row)) else {
        return Ok(None);
    };
    let named = row
        .get(MANUAL_ROLE_FIELD)
        .and_then(|v| v.as_str())
        .filter(|code| !code.is_empty())
        .and_then(VatPostingRole::parse);
    Ok(Some(named))
}

/// A VAT entry built with its role: a template of the core registry. Reading its shape gives back
/// the same role ([`of_shape`], the test `every_template_reads_back_its_role`).
#[derive(Debug, Clone, PartialEq)]
pub struct VatEntry {
    role: VatPostingRole,
    entry: GlEntry,
}

impl VatEntry {
    pub fn role(&self) -> VatPostingRole {
        self.role
    }

    /// The entry, for the movements of a document.
    pub fn into_entry(self) -> GlEntry {
        self.entry
    }

    /// The entry, to read.
    pub fn entry(&self) -> &GlEntry {
        &self.entry
    }

    fn on_vat(role: VatPostingRole, dr: Account, cr: Account, amount: Amount) -> Self {
        VatEntry {
            role,
            entry: GlEntry::between(dr, cr, amount),
        }
    }

    /// The liability of a document of the first event: Дт `debit` (the revenue, 949, 643 …) Кт 641
    /// «ПДВ» (ПКУ п. 187.1).
    pub fn liability(debit: Account, vat: Amount, tax: Option<&str>) -> Self {
        let mut v = Self::on_vat(VatPostingRole::Liability, debit, acc::TAXES.account(), vat);
        v.entry.cr_sub = [tax.map(str::to_string), None, None];
        v
    }

    /// The tax credit: Дт 641 «ПДВ» Кт `source` (644 on the registration of a tax invoice, 377 of
    /// a customs declaration, 372 of an advance report; ПКУ п. 198.6, 201.11, 201.12).
    pub fn credit(source: Account, vat: Amount, tax: Option<&str>) -> Self {
        let mut v = Self::on_vat(VatPostingRole::Credit, acc::TAXES.account(), source, vat);
        v.entry.dr_sub = [tax.map(str::to_string), None, None];
        v
    }

    /// The payment of VAT to the budget: Дт 641 «ПДВ» Кт `money` (ПКУ п. 200.1, 203.2).
    pub fn payment(money: Account, amount: Amount, tax: Option<&str>) -> Self {
        let mut v = Self::on_vat(VatPostingRole::Payment, acc::TAXES.account(), money, amount);
        v.entry.dr_sub = [tax.map(str::to_string), None, None];
        v
    }

    /// The refund from the budget: Дт `money` Кт 641 «ПДВ» (ПКУ п. 200.4 «а»).
    pub fn refund(money: Account, amount: Amount, tax: Option<&str>) -> Self {
        let mut v = Self::on_vat(VatPostingRole::Refund, money, acc::TAXES.account(), amount);
        v.entry.cr_sub = [tax.map(str::to_string), None, None];
        v
    }

    /// A fine or a penalty: Дт 948 Кт 641 «ПДВ» (ПКУ п. 50.1, 123.1).
    pub fn penalty(amount: Amount, tax: Option<&str>) -> Self {
        let mut v = Self::on_vat(
            VatPostingRole::Penalty,
            acc::FINES_RECOGNIZED.account(),
            acc::TAXES.account(),
            amount,
        );
        v.entry.cr_sub = [tax.map(str::to_string), None, None];
        v
    }

    /// The credit waiting for the tax invoice of the supplier: Дт 644 Кт `source` (631, 372 …).
    pub fn pending_credit(source: Account, vat: Amount) -> Self {
        Self::on_vat(
            VatPostingRole::Pending,
            acc::TAX_CREDIT.account(),
            source,
            vat,
        )
    }
}

impl From<VatEntry> for GlEntry {
    fn from(v: VatEntry) -> GlEntry {
        v.entry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAX: Option<&str> = Some("vat-id");

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn role(dr: &str, dr0: Option<&str>, cr: &str, cr0: Option<&str>) -> Option<VatPostingRole> {
        let mut e = GlEntry::new(dr, cr, a("1"));
        e.dr_sub[0] = dr0.map(str::to_string);
        e.cr_sub[0] = cr0.map(str::to_string);
        of_shape(&e, TAX)
    }

    #[test]
    fn every_template_reads_back_its_role() {
        let templates = [
            VatEntry::liability(acc::REVENUE_GOODS.account(), a("200"), TAX),
            VatEntry::liability(acc::TAX_LIABILITIES.account(), a("200"), TAX),
            VatEntry::credit(acc::TAX_CREDIT.account(), a("100"), TAX),
            VatEntry::credit(acc::ACCOUNTABLE_PERSONS.account(), a("100"), TAX),
            VatEntry::payment(acc::BANK_UAH.account(), a("50"), TAX),
            VatEntry::refund(acc::BANK_UAH.account(), a("50"), TAX),
            VatEntry::penalty(a("51"), TAX),
            VatEntry::pending_credit(acc::SUPPLIERS.account(), a("10")),
        ];
        for t in templates {
            assert_eq!(of_shape(t.entry(), TAX), Some(t.role()), "{:?}", t.entry());
        }
        // These are the liability constructors of `liability.rs`.
        let shipment = GlEntry::new(
            acc::REVENUE_GOODS.code(),
            acc::TAX_LIABILITIES.code(),
            a("3"),
        );
        for e in super::super::liability::supply(shipment, a("1"), TAX) {
            let r = of_shape(&e, TAX);
            assert!(matches!(
                r,
                Some(VatPostingRole::Liability | VatPostingRole::Pending)
            ));
        }
        let adv = super::super::liability::advance(["cp"], a("1"), TAX, String::new()).unwrap();
        assert_eq!(of_shape(&adv, TAX), Some(VatPostingRole::Liability));
    }

    #[test]
    fn the_shapes_of_every_role() {
        use VatPostingRole as R;
        assert_eq!(role("948", None, "641", TAX), Some(R::Penalty));
        assert_eq!(role("311", None, "641", TAX), Some(R::Refund));
        assert_eq!(role("641", TAX, "311", None), Some(R::Payment));
        assert_eq!(role("641", Some("pnp"), "641", TAX), Some(R::Offset));
        assert_eq!(role("641", TAX, "642", None), Some(R::Offset));
        assert_eq!(role("641", TAX, "641", TAX), Some(R::Transfer));
        assert_eq!(role("641", TAX, "643", None), Some(R::LiabilityAdjustment));
        assert_eq!(role("641", TAX, "361", None), Some(R::Liability));
        assert_eq!(role("641", TAX, "372", None), Some(R::Credit));
        assert_eq!(role("641", TAX, "644", None), Some(R::Credit));
        assert_eq!(role("644", None, "641", TAX), Some(R::Credit));
        assert_eq!(role("949", None, "641", TAX), Some(R::Liability));
        assert_eq!(role("631", None, "641", TAX), Some(R::Liability));
        assert_eq!(role("641", TAX, "00", None), Some(R::Opening));
        assert_eq!(role("644", None, "631", None), Some(R::Pending));
        assert_eq!(role("702", None, "643", None), Some(R::Pending));
        assert_eq!(role("643", None, "00", None), Some(R::Opening));
        // Another tax on 641 is not an entry of VAT.
        assert_eq!(role("641", Some("pdfo"), "311", None), None);
        assert_eq!(role("92", None, "631", None), None);
    }

    fn entry(dr: &str, cr: &str, amount: &str) -> GlEntry {
        GlEntry::new(dr, cr, a(amount))
    }

    #[test]
    fn the_effect_on_the_parts_of_the_return() {
        let mut e = entry("702", "641", "200");
        e.cr_sub[0] = TAX.map(str::to_string);
        assert_eq!(effect(&e, TAX, DeclarationPart::Liabilities), a("200"));
        assert_eq!(effect(&e, TAX, DeclarationPart::Credit), a("-200"));
        let mut c = entry("641", "644", "100");
        c.dr_sub[0] = TAX.map(str::to_string);
        assert_eq!(effect(&c, TAX, DeclarationPart::Credit), a("100"));
        assert_eq!(
            effect(&entry("644", "631", "1"), TAX, DeclarationPart::Credit),
            Amount::ZERO
        );
        for &r in VatPostingRole::ALL {
            assert_eq!(VatPostingRole::parse(r.code()), Some(r));
        }
    }
}
