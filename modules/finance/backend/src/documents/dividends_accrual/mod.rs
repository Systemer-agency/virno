//! «Нарахування дивідендів» (`finance.dividends_accrual`): the decision of the participants (the
//! general meeting, the sole participant) to pay part of the net profit as dividends, listed by
//! participant.
//!
//! **Entries** (Інструкція № 291: 443 «Прибуток, використаний у звітному періоді», 671 «Розрахунки
//! за нарахованими дивідендами», 641, 642), dated the day of the decision:
//! * Дт 443 (рух капіталу «Виплати власникам (дивіденди)») Кт 671 (учасник): the dividends of every
//!   participant;
//! * Дт 671 Кт 641 «ПДФО», Дт 671 Кт 642 «Військовий збір», for a participant who is an individual
//!   (`PERSON`, `FOP`). The company is the tax agent and withholds the taxes **when it accrues**
//!   the dividends (ПКУ пп. 170.5.2, 170.5.4: «остаточно оподатковуються податковим агентом під час
//!   їх нарахування»). ПДФО is 5 % from a payer of the profit tax (пп. 167.5.2; a resident of Дія
//!   Сіті on the special conditions is one, п. 136.5) and 9 % from a non-payer (пп. 167.5.4); the
//!   military levy is 5 % (пп. 1.3 п. 16¹ підрозд. 10 розд. XX). Both are 0 under пп. 170.5.5 (the
//!   resident on the special conditions paid no dividends for two full calendar years in the
//!   status); the option `exemption` overrides what the program finds in the books.
//!
//! Nothing is withheld from a participant that is a legal entity (the dividends a resident company
//! receives are not taxed at the source). A nonresident is not supported: the tax on its income
//! (п. 141.4 ПКУ) and the treaties are other norms.
//!
//! **The payment** is a money document (Дт 671 Кт 311 / 301) of the cash module; the payments
//! settle the decisions FIFO by participant ([`crate::domain::dividends::allocate`]). The 4ДФ
//! (ознака 109) takes the accrual in the month of the decision and the payment in the month of the
//! payment (the port «Доходи фізичних осіб»). For a resident of Дія Сіті on the special conditions,
//! the tax on withdrawn capital is due **on the date of the payment**, from the dividends paid
//! before the taxes (пп. 135.2.1.1, 137.10.4.1, 170.5.4 ПКУ). The closing module enters it «на
//! підставі» the payment through the port `DividendPayments`, not with this document.
//!
//! The print form is «Розрахунок нарахування дивідендів» (the decision and the statement by
//! participant) with the mandatory details of ст. 9 Закону № 996-XIV.

pub mod print {
    pub mod dividends_statement;
}

use engine::app::{ItemRef, Menu};
use engine::core_catalogs::{CounterpartyData, CounterpartyKind, EquityMovement};
use engine::document::Phase;
use engine::kinds::{Counterparty, Tax};
use engine::ports::ProfitPeriod;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldSet, Kind, Ref,
    TypedRow,
};
use kernel::{Percent, Rounding};

use crate::queries::dividends::{
    Rates, exemption_170_5_5, is_individual, kind_of_card, profit_facts_conflicts, profit_warnings,
    rates, same_profit_facts,
};

engine::document_kind!(
    /// «Нарахування дивідендів».
    pub DividendsAccrual = "finance.dividends_accrual"
);
engine::typed_document!(
    DividendsAccrual => header = DividendsHeader, tables = DividendsTables, totals = DividendsTotals
);

/// The option of пп. 170.5.5 ПКУ: by the books, applied, not applied.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExemptionOption {
    #[value(code = "AUTO", label = "Визначити за даними обліку")]
    Auto,
    #[value(code = "APPLY", label = "Застосувати (дивіденди без ПДФО і ВЗ)")]
    Apply,
    #[value(code = "NONE", label = "Не застосовувати")]
    None,
}

/// The values of the option.
pub const EXEMPTION_OPTIONS: &[(&str, &str)] = ExemptionOption::OPTIONS;

const PARTICIPANTS_LABEL: &str = "Учасники";

/// The header of «Нарахування дивідендів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DividendsHeader {
    #[field(
        label = "Рішення учасників",
        hint = "Протокол загальних зборів (рішення єдиного учасника): номер і дата, наприклад «Протокол № 3 від 15.12.2026»"
    )]
    pub decision: String,
    #[field(
        label = "Прибуток року",
        hint = "Рік, з прибутку якого розподіляються дивіденди, наприклад 2025"
    )]
    pub profit_period: Option<ProfitPeriod>,
    #[field(
        label = "Об'єкт оподаткування року прибутку",
        hint = "Рядок 04 декларації з податку на прибуток за рік прибутку (для року переходу — частини року на загальних умовах). Резидент Дія Сіті на особливих умовах сплачує податок на виведений капітал з дивідендів з прибутку року на загальних умовах лише з перевищення над цим об'єктом, один раз за всіма рішеннями й виплатами (п. 60 підрозд. 4 розд. XX ПКУ)"
    )]
    pub profit_object: Option<Amount>,
    #[field(
        label = "Виплачено з прибутку року поза програмою",
        hint = "Дивіденди з прибутку цього року, виплачені до початку обліку в програмі: разом з виплатами в програмі вичерпують об'єкт оподаткування (п. 60 підрозд. 4 розд. XX ПКУ)"
    )]
    pub profit_paid_outside: Option<Amount>,
    #[field(
        label = "З них — з прибутку частини року на загальних умовах",
        hint = "Для року, у якому змінився режим оподаткування резидента Дія Сіті: скільки з дивідендів рішення розподілено з прибутку частини року на загальних умовах (за протоколом; не більше чистого прибутку цієї частини). Лише ця сума зменшується на об'єкт оподаткування; без неї база не зменшується"
    )]
    pub profit_before_transition: Option<Amount>,
    #[field(
        label = "Сума до розподілу",
        hint = "Якщо задано, суму учасника рахує програма: сума до розподілу × частка, %"
    )]
    pub distributed: Option<Amount>,
    #[field(
        label = "Пп. 170.5.5 ПКУ",
        default_value(Value::String(ExemptionOption::Auto.code().into())),
        hint = "Дивіденди резидента Дія Сіті на особливих умовах, який два повні календарні роки в цьому статусі не виплачував дивідендів, — без ПДФО і військового збору. «За даними обліку» — програма перевіряє статус і виплати (Дт 671 Кт 30, 31) за два попередні роки"
    )]
    pub exemption: Option<ExemptionOption>,
    #[field(
        label = "Без ПДФО і ВЗ (пп. 170.5.5 ПКУ)",
        read_only,
        computed,
        hint = "Рахується з опції «Пп. 170.5.5 ПКУ»: за даними обліку — статус резидента Дія Сіті на особливих умовах і виплати дивідендів (Дт 671 Кт 30, 31) за два попередні календарні роки"
    )]
    pub exemption_applied: bool,
    #[field(
        label = "Підстава ставок",
        ctor = text,
        read_only,
        computed,
        hint = "Пояснення програми: чому ПДФО і військовий збір утримуються чи ні (пп. 170.5.5 ПКУ)"
    )]
    pub exemption_reason: Option<String>,
}

/// «Учасник»: a resident, that is, a person, a ФОП or a legal entity.
fn participant(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(
            CounterpartyData::F.kind.name(),
            &[
                CounterpartyKind::Person.code(),
                CounterpartyKind::Fop.code(),
                CounterpartyKind::Legal.code(),
            ],
        )
        .message(
            "Учасник «{value}» — нерезидент: дивіденди нерезиденту (податок на доходи нерезидента, п. 141.4 ПКУ) програма не нараховує",
        ),
    )
}

/// A row of «Учасники»: the dividends of a participant and the taxes withheld from them.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ParticipantRow {
    #[field(label = "Учасник", meta = participant, party(role = PARTICIPANT, settles))]
    pub counterparty: Ref<Counterparty>,
    /// The share in the authorized capital, % (not more than 100 in all).
    #[field(
        label = "Частка, %",
        ctor = decimal,
        hint = "Частка в статутному капіталі; з сумою до розподілу дає суму учасника"
    )]
    pub share: Option<Percent>,
    #[field(label = "Дивіденди")]
    pub amount: Amount,
    #[field(
        label = "Ставка ПДФО, %",
        ctor = decimal,
        read_only,
        computed,
        hint = "5 % — від платника податку на прибуток (пп. 167.5.2 ПКУ), 9 % — від неплатника (пп. 167.5.4), 0 — за пп. 170.5.5 і для юридичної особи"
    )]
    pub pdfo_rate: Option<Percent>,
    #[field(
        label = "ПДФО",
        read_only,
        computed,
        hint = "Утримується під час нарахування (пп. 170.5.4 ПКУ): Дт 671 Кт 641"
    )]
    pub pdfo: Option<Amount>,
    #[field(
        label = "Військовий збір",
        read_only,
        computed,
        hint = "5 % (пп. 1.3 п. 16¹ підрозд. 10 розд. XX ПКУ): Дт 671 Кт 642"
    )]
    pub military_levy: Option<Amount>,
    #[field(
        label = "До виплати",
        read_only,
        computed,
        hint = "Дивіденди мінус утримані податки"
    )]
    pub net: Option<Amount>,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct DividendsTables {
    #[table(label = PARTICIPANTS_LABEL)]
    pub participants: Vec<ParticipantRow>,
}

/// The totals under the form.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct DividendsTotals {
    #[field(label = "Дивіденди")]
    pub amount: Option<Amount>,
    #[field(label = "ПДФО")]
    pub pdfo: Option<Amount>,
    #[field(label = "Військовий збір")]
    pub military_levy: Option<Amount>,
    #[field(label = "До виплати")]
    pub net: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// Registers the document type and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DividendsAccrual)
        .print(print::dividends_statement::DividendsStatement)
        .typed::<DividendsAccrual>()
        .invariants();
    m.menu(Menu::place(
        ItemRef::of::<DividendsAccrual>(),
        Placement::new("closing", "documents", 45).visible(Visibility::legal_entity()),
    ));
}

/// The structural invariants of «Нарахування дивідендів» (`engine::typed::DocInvariants`): the
/// participants are residents, each listed once, with an amount and, for an individual, the РНОКПП
/// (4ДФ), and their shares are not above 100 %. The pipeline runs them on posting with the generic
/// checks and reports all errors together (1001).
impl DocInvariants for DividendsAccrual {
    type Reading = DocDraft<DividendsAccrual>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let table = DividendsTables::F.participants;
        let f = ParticipantRow::F;
        let rows = &doc.tables.participants;
        if rows.is_empty() {
            errors.push(FieldError::new(
                table.name(),
                "Додайте учасників, яким нараховано дивіденди",
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for (i, row) in rows.iter().enumerate() {
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let amount = row.amount.unwrap_or_default();
            if !amount.is_positive() {
                errors.push(table.row_error(
                    i,
                    f.amount,
                    "сума дивідендів має бути більшою за нуль",
                ));
            }
            let Some(cp) = row.counterparty else {
                continue;
            };
            if !seen.insert(cp.id()) {
                errors.push(table.row_error(
                    i,
                    f.counterparty,
                    "учасника вже вказано в іншому рядку",
                ));
            }
            let Some(item) = ctx.catalog_item_opt(&cp.id())? else {
                continue;
            };
            // saturate(input): `check_reads` reads a form, a card or a draft before it is saved;
            // the generic check on save reports a malformed field
            let card = item.data_draft::<CounterpartyData>().value;
            let Some(kind) = card.kind else {
                errors.push(table.row_error(
                    i,
                    f.counterparty,
                    format!(
                        "у картці учасника «{}» не вказано вид контрагента",
                        item.name
                    ),
                ));
                continue;
            };
            if kind == CounterpartyKind::Nonresident {
                errors.push(table.row_error(
                    i,
                    f.counterparty,
                    format!(
                        "«{}» — нерезидент: дивіденди нерезиденту (податок на доходи нерезидента, п. 141.4 ПКУ) програма не нараховує",
                        item.name
                    ),
                ));
            }
            // графа 2 of 4ДФ: the РНОКПП of the individual (Порядок № 4 розд. II п. 4 пп. 2)
            if is_individual(kind)
                // saturate: a blank РНОКПП fails its check right here: the error names the participant
                && kernel::requisites::check_rnokpp(card.edrpou.as_deref().unwrap_or_default())
                    .is_err()
            {
                errors.push(table.row_error(
                    i,
                    f.counterparty,
                    format!(
                        "у картці учасника — фізичної особи «{}» не вказано правильний РНОКПП: він потрібен для додатка 4ДФ (ознака доходу 109)",
                        item.name
                    ),
                ));
            }
        }
        let shares = rows
            .iter()
            .filter_map(|r| r.share)
            .fold(Percent::ZERO, |a, s| Percent::new(a.value() + s.value()));
        if shares > Percent::HUNDRED {
            errors.push(FieldError::new(
                format!("{}[0].{}", table.name(), f.share.name()),
                format!(
                    "Сума часток учасників — {} %, більше за 100 %",
                    shares.value().normalize()
                ),
            ));
        }
        let h = &doc.header;
        let total: Amount = rows.iter().filter_map(|r| r.amount).sum();
        let hf = DividendsHeader::F;
        for (field, value) in [
            (hf.profit_object.name(), h.profit_object),
            (hf.profit_paid_outside.name(), h.profit_paid_outside),
            (
                hf.profit_before_transition.name(),
                h.profit_before_transition,
            ),
        ] {
            if value.is_some_and(|v| v.is_negative()) {
                errors.push(FieldError::new(field, "Сума не може бути від'ємною"));
            }
        }
        if let Some(before) = h.profit_before_transition
            && before > total
        {
            errors.push(FieldError::new(
                hf.profit_before_transition.name(),
                format!(
                    "Більше за дивіденди рішення ({}): з прибутку частини року на загальних умовах розподілено не більше, ніж усього",
                    kernel::format_amount_ua(total)
                ),
            ));
        }
        // ПКУ абз. 2 п. 60 підрозд. 4 розд. XX: the object of the year is a single figure in its
        // return, and the payments outside the program are facts of the year, so every decision on
        // the profit of the same year must give the same values.
        errors.extend(profit_facts_conflicts(ctx, &doc.doc, h)?);
        Ok(())
    }
}

/// Whether пп. 170.5.5 ПКУ applies to the document and why.
pub fn exemption_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<(bool, String)> {
    let option = DividendsHeader::read_draft(&doc.header).strict()?.exemption;
    match option {
        Some(ExemptionOption::Apply) => Ok((
            true,
            "застосовано за рішенням бухгалтера (пп. 170.5.5 ПКУ)".into(),
        )),
        Some(ExemptionOption::None) => Ok((
            false,
            "пп. 170.5.5 ПКУ не застосовано за рішенням бухгалтера".into(),
        )),
        Some(ExemptionOption::Auto) | None => {
            let e = exemption_170_5_5(ctx, &doc.org, doc.date)?;
            Ok((e.applies, e.reason))
        }
    }
}

/// The counterparty kind of a participant (`None` if there is no counterparty or its card is gone).
fn kind_of(
    ctx: &dyn engine::BoundedReads,
    cp: Option<Ref<Counterparty>>,
) -> Result<Option<CounterpartyKind>> {
    Ok(match cp {
        Some(r) => ctx
            .catalog_item_opt(&r.id())?
            .map(|c| kind_of_card(&c))
            .transpose()?,
        None => None,
    })
}

impl DocumentType for DividendsAccrual {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DividendsAccrual::CODE,
            "Нарахування дивідендів",
            "Нарахування дивідендів",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("НД-")
        // Posting writes entries and does not move any register.
        .writes_entries()
        // The payment «на підставі» the decision (the cash module, by capability).
        .capability(Cap::DividendsAccrual)
        .totals_of::<DividendsTotals>()
        // A ФОП keeps no accounting of the equity (Закон № 996-XIV ст. 2 ч. 1): no dividends.
        .header_of::<DividendsHeader>()
        .tables_of::<DividendsTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // When blank, the object of the year and the dividends paid outside the program are taken
        // from the other decisions on the profit of the same year (they are facts of the year).
        let h = DividendsHeader::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let draft = DividendsHeader::read_draft(&doc.header).value;
        if let Some(period) = draft.profit_period
            && let Some((object, outside)) = same_profit_facts(ctx, doc, period)?
        {
            if draft.profit_object.is_none() {
                doc.header.write(h.profit_object, object);
            }
            if draft.profit_paid_outside.is_none() && outside.is_positive() {
                doc.header.write(h.profit_paid_outside, outside);
            }
        }
        let (exempt, reason) = exemption_of(ctx, doc)?;
        let r = rates(ctx, &doc.org, doc.date, exempt)?;
        // Writes the value even when it is false, as the document has always stored it (a written
        // `false` is not a blank boolean field).
        doc.header
            .insert(h.exemption_applied.name().into(), Value::Bool(exempt));
        doc.header.write(h.exemption_reason, reason);
        let distributed = DividendsHeader::read_draft(&doc.header)
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
            // check on save reports a malformed field
            .value
            .distributed
            .filter(|a| a.is_positive());
        let table = DividendsTables::F.participants;
        let f = ParticipantRow::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let drafts = doc.table_draft(table).value;
        let mut kinds = Vec::new();
        for row in &drafts {
            kinds.push(kind_of(ctx, row.counterparty)?);
        }
        let rows = doc.tables.get_mut(table.name());
        // saturate: a draft without the table has no rows to recalculate
        let mut rows: Vec<&mut Row> = rows.map(|r| r.iter_mut().collect()).unwrap_or_default();
        // A participant's amount comes from the share; when the shares make 100 %, the rounding
        // remainder goes to the last row with a share.
        if let Some(total) = distributed {
            let shares: Vec<Option<Percent>> = drafts
                .iter()
                .map(|r| r.share.filter(|s| !s.is_negative() && !s.is_zero()))
                .collect();
            let all = shares
                .iter()
                .flatten()
                .fold(Percent::ZERO, |a, s| Percent::new(a.value() + s.value()));
            let last = shares.iter().rposition(Option::is_some);
            let mut given = Amount::ZERO;
            for (i, row) in rows.iter_mut().enumerate() {
                let Some(s) = shares[i] else { continue };
                let amount = if Some(i) == last && all == Percent::HUNDRED {
                    total - given
                } else {
                    total.percent(s, Rounding::Kopeck)
                };
                given += amount;
                row.write(f.amount, amount);
            }
        }
        let (mut sum, mut pdfo_sum, mut ml_sum) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for (i, row) in rows.iter_mut().enumerate() {
            // The draft of the row: an amount not typed yet (or not a number) is zero, as the form
            // shows it.
            let amount = ParticipantRow::read_draft(row)
                // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
                // check on save reports a malformed field
                .value
                .amount
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                .unwrap_or_default();
            let individual = kinds[i].is_some_and(is_individual);
            let Rates {
                pdfo: pr,
                military_levy: mr,
            } = if individual { r } else { Rates::NONE };
            let pdfo = amount.percent(pr, Rounding::Kopeck);
            let ml = amount.percent(mr, Rounding::Kopeck);
            row.write(f.pdfo_rate, pr);
            row.write(f.pdfo, pdfo);
            row.write(f.military_levy, ml);
            row.write(f.net, amount - pdfo - ml);
            sum += amount;
            pdfo_sum += pdfo;
            ml_sum += ml;
        }
        let t = DividendsTotals::F;
        doc.totals = Row::new();
        doc.totals.write(t.amount, sum);
        doc.totals.write(t.pdfo, pdfo_sum);
        doc.totals.write(t.military_levy, ml_sum);
        doc.totals.write(t.net, sum - pdfo_sum - ml_sum);
        doc.totals.write(t.total, sum);
        Ok(())
    }

    /// Warns when a resident on the special conditions pays out the profit of a year on the general
    /// conditions (п. 60 підрозд. 4 розд. XX ПКУ): the object of the year is not entered, or the
    /// year is that of the transition. These are warnings ([`Phase::Edit`]); the rules of posting
    /// are the invariants of the structure, so there is nothing to withdraw.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = DividendsHeader::read_draft(&doc.header).value;
        out.notices(profit_warnings(ctx, &doc.org, doc.date, &h)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let dividends = ctx.require_catalog_by_code(EquityMovement::CODE, "dividends")?;
        // The taxes and the accounts of their settlements from their cards.
        let pdfo_tax = engine::core_catalogs::require_tax_settlement(ctx, Tax::PDFO.code())?;
        let levy_tax =
            engine::core_catalogs::require_tax_settlement(ctx, Tax::MILITARY_LEVY.code())?;
        let h = DividendsHeader::read_draft(&doc.header).strict()?;
        // saturate: a blank decision of the participants is left out of the text of the entry
        let decision = h.decision.unwrap_or_default();
        let rows = doc.table_draft(DividendsTables::F.participants).strict()?;
        let (profit, payable) = (
            engine::acc::PROFIT_USED.code(),
            engine::acc::DIVIDENDS_PAYABLE.code(),
        );
        for row in rows {
            let Some(cp) = row.counterparty.map(|r| r.id()) else {
                continue;
            };
            let name = ctx
                .catalog_item_opt(&cp)?
                .map(|c| c.name)
                // saturate: a participant without a name in the text of the entry shows blank
                .unwrap_or_default();
            if let Some(amount) = row.amount.filter(|a| a.is_positive()) {
                set.entry(
                    GlEntry::between(
                        engine::typed::Account::parse(profit, &ctx.chart()?)?,
                        engine::typed::Account::parse(payable, &ctx.chart()?)?,
                        amount,
                    )
                    .dr_subs([dividends.id])
                    .cr_subs([cp])
                    .content(format!("Нараховано дивіденди: {name} ({decision})")),
                );
            }
            if let Some(pdfo) = row.pdfo.filter(|a| a.is_positive()) {
                set.entry(
                    GlEntry::between(
                        engine::typed::Account::parse(payable, &ctx.chart()?)?,
                        engine::typed::Account::parse(pdfo_tax.account(), &ctx.chart()?)?,
                        pdfo,
                    )
                    .dr_subs([cp])
                    .cr_subs([pdfo_tax.id()])
                    .content(format!("ПДФО з дивідендів: {name}")),
                );
            }
            if let Some(ml) = row.military_levy.filter(|a| a.is_positive()) {
                set.entry(
                    GlEntry::between(
                        engine::typed::Account::parse(payable, &ctx.chart()?)?,
                        engine::typed::Account::parse(levy_tax.account(), &ctx.chart()?)?,
                        ml,
                    )
                    .dr_subs([cp])
                    .cr_subs([levy_tax.id()])
                    .content(format!("Військовий збір з дивідендів: {name}")),
                );
            }
        }
        Ok(set)
    }
}
