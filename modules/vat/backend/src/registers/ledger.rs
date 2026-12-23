//! The bookkeeping rules of the register `vat.invoices` (template Т1 with the Т1.1 filter by the
//! correspondence): the VAT that a tax document of the module shows in the register is the VAT its
//! entries put on 641 «Розрахунки за податками» (subconto «Податок» = ПДВ).
//!
//! * `vat.output_ledger_matches_invoices`: the tax liabilities, Кт 641 (ПДВ) Дт 643 − Дт 641 (ПДВ)
//!   Кт 643 of a tax document that books liabilities itself, equal the VAT of its movements `OUT`
//!   (for a decreasing adjustment only once the buyer registered it: until then the liabilities are
//!   not decreased, пп. 192.1.1 ПКУ (the last paragraph), and the document books nothing). A tax
//!   invoice or an increasing adjustment of a first event that the program recorded books nothing
//!   (the document of the event booked the liability on 641, `engine::vat::liability`) and is not
//!   judged here;
//! * `vat.input_ledger_matches_invoices`: the tax credit, Дт 641 (ПДВ) Кт 644 − Дт 644 Кт 641 (ПДВ)
//!   of a registered incoming tax invoice or adjustment (and the credit of a tax invoice of type
//!   14, п. 208.2 ПКУ), equals the VAT of its movements `IN`.
//!
//! The VAT return is built from the register (lines 1–7 and 10–15, Порядок № 21), and the amount
//! payable from the balance of 641 (ПКУ п. 200.1: «різниця між сумою податкового зобов'язання … та
//! сумою податкового кредиту»), so the two must agree for every document (Закон № 996-XIV ст. 9
//! ч. 3 абз. 2). Other entries on 641 (the payment of VAT, the fine of a clarifying calculation (Дт
//! 948 Кт 641), the import VAT (Дт 641 Кт 377, the rule `trade.customs_vat_matches_ledger`), the
//! opening balances) do not correspond with 643 / 644 and are not compared. Documents of other
//! types (a «Ручна операція» Дт 643 Кт 641 is the accountant's bookkeeping certificate, Положення
//! № 88 п. 4.6) are not judged by these rules.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};

use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::{
    INCOMING, INCOMING_ADJUSTMENT, TAX_ADJUSTMENT, TAX_INVOICE, decrease_registered_on,
};
use crate::model::rates::money;
use crate::registers::vat_invoices::{InvoiceDirection, REGISTER, VatInvoiceRecord};
use engine::kinds::{Contract, Counterparty, Tax};
use engine::typed::{Kind, TypedRow};

/// The code of the tax liability rule.
pub const OUTPUT_LEDGER: &str = "vat.output_ledger_matches_invoices";
/// The code of the tax credit rule.
pub const INPUT_LEDGER: &str = "vat.input_ledger_matches_invoices";

const PKU: &str = "Податковий кодекс України";
/// The redaction of the ПКУ the norms were checked against.
const PKU_REDACTION: kernel::trace::Redaction = (2026, 11, 1);
/// The redaction of Закон № 996-XIV.
const LAW_996_REDACTION: kernel::trace::Redaction = (2026, 4, 1);

/// The settlement side of the VAT entries of a direction: 643 «Податкові зобов'язання» for the
/// liabilities, 644 «Податковий кредит» for the credit (Інструкція № 291, субрах. 643, 644).
const LIABILITIES: &str = engine::acc::TAX_LIABILITIES.code();
const CREDIT: &str = engine::acc::TAX_CREDIT.code();
const TAXES: &str = engine::acc::TAXES.code();

/// Which entries of a direction [`ledger_by_key`] takes: both directions netted, or only the
/// entries of that direction (a tax invoice of type 14 books both on 644).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ways {
    Both,
    OneWay,
}

/// `(counterparty, contract)` of a movement or of the 643 / 644 side of an entry.
type Key = (Option<String>, Option<String>);

/// The subconto «Контрагент» and «Договір» of a side of an entry, by kind (the position of a
/// kind is taken from the chart, never assumed).
fn side_key(ctx: &CheckCtx<'_>, account: &str, sub: &[Option<String>; 3]) -> Key {
    let kinds = ctx
        .chart
        .get(account)
        .map(|a| a.subconto.clone())
        // saturate: an entry without the subconto gets a blank key
        .unwrap_or_default();
    let of = |kind: &str| {
        kinds
            .iter()
            .position(|k| k == kind)
            .and_then(|i| sub.get(i).cloned().flatten())
            .filter(|s| !s.is_empty())
    };
    (of(Counterparty::CODE), of(Contract::CODE))
}

/// Whether the subconto «Податок» of a side of 641 is the VAT.
fn is_vat(sub: &[Option<String>; 3], vat: Option<&str>) -> bool {
    match vat {
        Some(v) => sub[0].as_deref() == Some(v),
        // Without the seeded tax, every 641 side of these documents counts as VAT.
        None => true,
    }
}

/// The id of the seeded tax «ПДВ», looked up once per check.
fn vat_tax_id(ctx: &CheckCtx<'_>) -> Result<Option<String>> {
    Ok(ctx
        .read
        .catalog_by_code(Tax::CODE, Tax::VAT.code())?
        .map(|t| t.id.to_string()))
}

/// The net of the VAT entries of a document between 641 (VAT) and `side`, by the key of the side.
/// `+` is Кт 641 Дт side for the liabilities ([`InvoiceDirection::Out`]) and Дт 641 Кт side for the
/// credit. [`Ways::OneWay`] takes only the entries of that direction (a tax invoice of type 14
/// books both on 644: the liability Дт 644 Кт 641 and its credit Дт 641 Кт 644).
fn ledger_by_key(
    ctx: &CheckCtx<'_>,
    doc: &RecorderData,
    side: &str,
    direction: InvoiceDirection,
    ways: Ways,
    vat: Option<&str>,
) -> BTreeMap<Key, Amount> {
    let mut out: BTreeMap<Key, Amount> = BTreeMap::new();
    for e in &doc.entries {
        // This is the red storno of a decreasing adjustment whose decrease line 15 of an earlier
        // month has already made: the line 15 statement booked that credit, and the adjustment's
        // own movement stays the movement of the register (calculator `vat.line15`).
        if e.source == crate::calculators::vat_line15::CODE {
            continue;
        }
        let g = &e.entry;
        let (dr_641, cr_641) = (
            ctx.chart.is_under(&g.dr, TAXES) && is_vat(&g.dr_sub, vat),
            ctx.chart.is_under(&g.cr, TAXES) && is_vat(&g.cr_sub, vat),
        );
        let (dr_side, cr_side) = (
            ctx.chart.is_under(&g.dr, side),
            ctx.chart.is_under(&g.cr, side),
        );
        let (key, liability) = if cr_641 && dr_side {
            (side_key(ctx, &g.dr, &g.dr_sub), true)
        } else if dr_641 && cr_side {
            (side_key(ctx, &g.cr, &g.cr_sub), false)
        } else {
            continue;
        };
        let credit_641 = direction == InvoiceDirection::Out;
        if ways == Ways::OneWay && liability != credit_641 {
            continue;
        }
        let signed = if liability == credit_641 {
            g.amount
        } else {
            -g.amount
        };
        *out.entry(key).or_default() += signed;
    }
    out
}

/// The VAT of the `vat.invoices` movements of a direction, by key; `count` says whether an expense
/// movement (a decrease) counts.
fn register_by_key(
    doc: &RecorderData,
    direction: InvoiceDirection,
    decreases: bool,
) -> Result<BTreeMap<Key, Amount>> {
    let r = VatInvoiceRecord::F;
    let mut out: BTreeMap<Key, Amount> = BTreeMap::new();
    for m in doc.movements.iter().filter(|m| {
        m.register == REGISTER && m.row.dim(r.direction.name()) == Some(direction.code())
    }) {
        if m.sign < 0 && !decreases {
            continue;
        }
        let vat = m.row.amount(r.vat.name())?;
        let key = (
            m.row
                .dim(r.counterparty.name())
                .map(str::to_string)
                .filter(|s| !s.is_empty()),
            m.row
                .dim(r.contract.name())
                .map(str::to_string)
                .filter(|s| !s.is_empty()),
        );
        *out.entry(key).or_default() += if m.sign < 0 { -vat } else { vat };
    }
    Ok(out)
}

/// Whether a document is an adjustment of a tax invoice of type 14 under the scheme that books both
/// its liability and its credit between 641 and 644: only its kind tells its entries apart, so the
/// document rules leave it to `vat.declaration_matches_ledger`.
fn type14_adjustment(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<bool> {
    if doc.doc_type != TAX_ADJUSTMENT || !engine::vat::liability::reverse_charge_on_644() {
        return Ok(false);
    }
    let Some(d) = ctx.read.document_opt(&doc.id)? else {
        return Ok(false);
    };
    Ok(match d.header.read(TaxAdjustmentHeader::F.tax_invoice)? {
        Some(ti) => {
            ctx.read
                .document_opt(&ti.id())?
                .map(|t| crate::invoices::documents::is_reverse_charge(&t))
                .transpose()?
                == Some(true)
        }
        None => false,
    })
}

/// The texts of a finding of [`compare`]: what differs, the accounts and the cause.
struct Mismatch<'a> {
    what: &'a str,
    accounts: &'a str,
    cause: &'a str,
}

/// Findings of the keys where the register and the ledger differ.
fn compare(
    ctx: &CheckCtx<'_>,
    doc: &RecorderData,
    register: BTreeMap<Key, Amount>,
    ledger: BTreeMap<Key, Amount>,
    texts: Mismatch<'_>,
    out: &mut Vec<Finding>,
) {
    let Mismatch {
        what,
        accounts,
        cause,
    } = texts;
    let mut keys: Vec<&Key> = register.keys().chain(ledger.keys()).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        // saturate: a key with no register movement: zero, compared with the ledger right below
        let r = register.get(key).copied().unwrap_or_default();
        // saturate: a key with no ledger entry: zero, compared with the register right above
        let l = ledger.get(key).copied().unwrap_or_default();
        if r == l {
            continue;
        }
        // saturate: a key without the dimension is shown as «—»
        let name = |v: &Option<String>| v.as_deref().map_or("—".to_string(), |s| ctx.name(s));
        let difference = r - l;
        out.push(
            Finding::new(format!(
                "{what} документа в регістрі «Податкові накладні та розрахунки коригування» не відповідає проводкам {accounts} (Контрагент: {}; Договір: {}): регістр {}, проводки {}, різниця {}",
                name(&key.0),
                name(&key.1),
                money(r),
                money(l),
                money(difference),
            ))
            .document(doc.id)
            .key(json!({"counterparty": key.0, "contract": key.1}))
            .magnitude(difference.abs().decimal())
            .details(json!({
                "register": REGISTER,
                "resource": "vat",
                "key": {"counterparty": key.0, "contract": key.1},
                "registerAmount": r,
                "ledgerAmount": l,
                "difference": difference,
            }))
            .cause(cause.to_string())
            .fix("Перепроведіть документ; якщо розбіжність лишається, повідомте про помилку програми (Ctrl+Shift+B)"),
        );
    }
}

/// `vat.output_ledger_matches_invoices`.
pub struct OutputLedgerMatchesInvoices;

impl Invariant for OutputLedgerMatchesInvoices {
    fn code(&self) -> &str {
        OUTPUT_LEDGER
    }

    fn label(&self) -> &str {
        "Податкові зобов'язання з ПДВ (Кт 641) відповідають виданим ПН і РК"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 200.1 (сума до сплати — різниця податкових зобов'язань і податкового кредиту), пп. 192.1.1, останній абзац (зменшення зобов'язань — після реєстрації РК); Закон № 996-XIV ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        let (ly, lm, ld) = LAW_996_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 200.1", y, m, d))
            .also(Basis::verified(PKU, "пп. 192.1.1", y, m, d))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", ly, lm, ld))
            .area("vat")
            .level(Level::L2)
            // This runs before the commit because a finding is a defect of the program (none over
            // every accounting scenario and the 5 demo templates).
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[REGISTER])
            .accounts(&[TAXES, LIABILITIES])
            .legal_paths(&[TAX_INVOICE, TAX_ADJUSTMENT])
            .violation_test(
                "modules/vat/backend/tests/it/rules.rs::a_tax_invoice_with_an_entry_off_its_register_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if doc.doc_type != TAX_INVOICE && doc.doc_type != TAX_ADJUSTMENT {
            return Ok(());
        }
        if type14_adjustment(ctx, doc)? {
            return Ok(());
        }
        // A tax invoice or an increasing adjustment of a first event that the program recorded
        // books nothing, because the document of the event put the liability on 641; the period
        // rule `vat.declaration_matches_ledger` then compares the two.
        let document = ctx.read.document_opt(&doc.id)?;
        if let Some(d) = &document
            && !crate::invoices::documents::tax_invoice::books_liability(d)?
        {
            return Ok(());
        }
        // An adjustment of the annual recalculation of the share (п. 199.4 ПКУ) books nothing,
        // registered or not: the recalculation booked the difference on 641 (Дт 949 Кт 641), and
        // its result belongs to the return of December (п. 199.5). The period rule
        // `vat.declaration_matches_ledger` compares the two.
        if let Some(d) = &document
            && crate::vat_return::share_recalc::is_recalc_adjustment(&ctx.read, d)?
        {
            return Ok(());
        }
        let vat = vat_tax_id(ctx)?;
        // A decreasing adjustment lowers the liabilities when the buyer registers it (пп. 192.1.1
        // ПКУ, the last paragraph); until then its movement waits and the document books nothing.
        let decreases = if doc.doc_type == TAX_ADJUSTMENT {
            match &document {
                Some(d) => decrease_registered_on(&ctx.read, d)?.is_some(),
                None => true,
            }
        } else {
            true
        };
        // A tax invoice of type 14 books its liability on 644.
        let reverse_charge = document
            .as_ref()
            .map(crate::invoices::documents::is_reverse_charge)
            .transpose()?
            == Some(true)
            && engine::vat::liability::reverse_charge_on_644();
        let ledger = if reverse_charge {
            ledger_by_key(
                ctx,
                doc,
                CREDIT,
                InvoiceDirection::Out,
                Ways::OneWay,
                vat.as_deref(),
            )
        } else {
            ledger_by_key(
                ctx,
                doc,
                LIABILITIES,
                InvoiceDirection::Out,
                Ways::Both,
                vat.as_deref(),
            )
        };
        compare(
            ctx,
            doc,
            register_by_key(doc, InvoiceDirection::Out, decreases)?,
            ledger,
            Mismatch {
                what: "ПДВ податкових зобов'язань",
                accounts: "Кт 641 (ПДВ) Дт 643",
                cause: "Податкові зобов'язання в обліку (рахунок 641) розходяться з податковим документом, з якого складається декларація з ПДВ (рядки 1–7)",
            },
            out,
        );
        Ok(())
    }
}

/// `vat.input_ledger_matches_invoices`.
pub struct InputLedgerMatchesInvoices;

impl Invariant for InputLedgerMatchesInvoices {
    fn code(&self) -> &str {
        INPUT_LEDGER
    }

    fn label(&self) -> &str {
        "Податковий кредит з ПДВ (Дт 641) відповідає зареєстрованим вхідним ПН і РК"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 198.2 (дата віднесення до податкового кредиту), п. 198.6 (податковий кредит — за зареєстрованою ПН); Закон № 996-XIV ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        let (ly, lm, ld) = LAW_996_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 198.6", y, m, d))
            .also(Basis::verified(PKU, "п. 198.2", y, m, d))
            .also(Basis::verified(PKU, "п. 200.1", y, m, d))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", ly, lm, ld))
            .area("vat")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[REGISTER])
            .accounts(&[TAXES, CREDIT])
            .legal_paths(&[INCOMING, INCOMING_ADJUSTMENT, TAX_INVOICE, TAX_ADJUSTMENT])
            .violation_test(
                "modules/vat/backend/tests/it/rules.rs::an_incoming_tax_invoice_with_an_entry_off_its_register_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ![INCOMING, INCOMING_ADJUSTMENT, TAX_INVOICE, TAX_ADJUSTMENT]
            .contains(&doc.doc_type.as_str())
        {
            return Ok(());
        }
        if type14_adjustment(ctx, doc)? {
            return Ok(());
        }
        let vat = vat_tax_id(ctx)?;
        // A tax invoice of type 14 also books its liability Дт 644 Кт 641, so only the credit
        // entries count here. So does a registration that charges the liabilities of п. 198.5 ПКУ
        // of an assignment of the right to the goods of its advance in the locked period (Дт 644 Кт
        // 641): its events `NOT_OBJECT_USE` name the assignment.
        let one_way = (doc.doc_type == TAX_INVOICE
            && engine::vat::liability::reverse_charge_on_644())
            || (doc.doc_type == INCOMING
                && doc.movements.iter().any(|m| {
                    m.attrs
                        .as_ref()
                        .is_some_and(|a| a.get(engine::ports::ASSIGNMENT_ATTR).is_some())
                }));
        let ways = if one_way { Ways::OneWay } else { Ways::Both };
        compare(
            ctx,
            doc,
            register_by_key(doc, InvoiceDirection::In, true)?,
            ledger_by_key(ctx, doc, CREDIT, InvoiceDirection::In, ways, vat.as_deref()),
            Mismatch {
                what: "ПДВ податкового кредиту",
                accounts: "Дт 641 (ПДВ) Кт 644",
                cause: "Податковий кредит в обліку (рахунок 641) розходиться із зареєстрованим податковим документом, з якого складається декларація з ПДВ (рядки 10–15)",
            },
            out,
        );
        Ok(())
    }
}

/// Registers the rules of the register.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(OutputLedgerMatchesInvoices);
    m.rule(InputLedgerMatchesInvoices);
}
