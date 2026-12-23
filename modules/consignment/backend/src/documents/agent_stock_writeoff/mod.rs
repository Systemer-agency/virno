//! «Списання запасів у комісіонера (переробника)» (`consignment.agent_stock_writeoff`): a shortage,
//! loss or spoilage of our inventories at the counterparty, found by its report or a count. The
//! counterparty is liable for them (a commission agent under ЦКУ ст. 1021 ч. 1; a processor under
//! ст. 840 ч. 1 and ст. 841, except when the material is accidentally destroyed before the work is
//! due, ст. 842).
//!
//! * Дт 947 [стаття витрат] Кт 283 / 206 [номенклатура; контрагент; договір] at the cost of the
//!   layers at the counterparty (`Valuation::Issue`; the kind of the place follows the kind of the
//!   contract);
//! * Дт 375 [контрагент] Кт 716 is the claim against the counterparty (Інструкція № 291, субрах.
//!   375, 716, 947, the same correspondence as «Списання товарів» with a culpable person). It is
//!   booked only on a document of the counterparty's consent or a court decision (МР № 2 п. 5.10:
//!   «на підставі документів про задоволення позову або інших документів досудового врегулювання»),
//!   so the amount needs the document that recognises the claim;
//! * without a recognised claim, Дт 072 of the cost written off (МР № 2 п. 5.10, П(С)БО 9 п. 27,
//!   Інструкція № 291 субрах. 072; the calculator [`crate::calculators::off_balance`]): the
//!   shortage stays off-balance until the counterparty agrees or the court decides, and then a
//!   manual operation books Дт 375 Кт 716 and Кт 072;
//! * the counterparty's report (act), with its number and date, is the basis of the write-off (ч. 2
//!   ст. 9 Закону № 996-XIV); without them the document warns;
//! * with «Нараховувати ПЗ з ПДВ» (a VAT payer whose input VAT on the goods was credited): Дт 947
//!   Кт 641 (ПДВ), the compensating tax liabilities of п. 198.5 «г» ПКУ on the cost written off at
//!   the item's rate, and the event of the consolidated tax invoice of type 13 (the calculator
//!   `consignment.conditional`, the conditional supply of the core, as for a shortage beyond the
//!   norms in «Списання товарів»). The VAT follows the final cost of the layers. The liabilities
//!   are charged even when the processor has recognised the shortage and compensates it, because
//!   what happened to the goods decides, not who compensates the loss (ЗІР 101.07 № 43739). So for
//!   a VAT payer the program sets the flag for a shortage at a processor once the goods are entered
//!   (as in «Списання товарів»). The accountant may take it off, only for raw materials whose VAT
//!   was not credited, and the document then warns ([`UNMARKED_WARNING`]). Goods at a commission
//!   agent are not flagged: their transfer was a supply with its own liabilities.

/// Print forms of the document.
pub mod print {
    pub mod agent_writeoff_act;
}

use engine::acc;
use engine::accounting::registers::vat_events::VatEventRecord;
use engine::core_catalogs::{ExpenseItemData, IncomeItem};
use engine::document::Phase;
use engine::kinds::{Contract, Counterparty, ExpenseItem};
use engine::notice::Notice;
use engine::prelude::*;
use engine::stock::valuation::requests;
use engine::stock::{GlSide, Valuation};
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, FieldSet, Kind, NoFields, Ref, TableSet,
    TypedRow,
};

use super::codes::AgentStockWriteoff;
use super::common::{
    DealDraft, GoodsItem, check_agent, check_goods, contract_kind, line_no, load_agent, row_rate,
};
use crate::model::AgentKind;
use crate::registers::AgentStockRecord;
use crate::rules::notices::ConsignmentNotice;

engine::typed_document!(
    AgentStockWriteoff => header = AgentStockWriteoffHeader, tables = AgentStockWriteoffTables, totals = NoFields
);

/// The warning for a shortage at a processor without the conditional supply flag (the position of
/// the tax service, ЗІР 101.07 № 43739).
pub const UNMARKED_WARNING: &str = "Позначку «Нараховувати ПЗ з ПДВ» знято: ПЗ з ПДВ на нестачу (п. 198.5 ПКУ) не нараховано. Нестача сировини в переробника, за якою сформовано податковий кредит, — використання не в господарській діяльності (пп. «г» п. 198.5 ПКУ), навіть якщо переробник визнав нестачу й відшкодовує її: вирішує доля товару, а не те, хто відшкодовує збиток (так вважає й ДПС: ЗІР, категорія 101.07, № 43739). Без позначки — лише якщо ПДВ за цією сировиною до податкового кредиту не включали";

/// The warning of a write-off without the report (act) of the counterparty (ч. 2 ст. 9 Закону
/// № 996-XIV: the primary document is the basis of the entry).
pub const NO_REPORT_WARNING: &str = "Не вказано звіт (акт) контрагента про нестачу — номер і дату: це первинний документ, на підставі якого списують запаси (ч. 2 ст. 9 Закону № 996-XIV)";

/// The error of an amount to compensate without the document recognising the claim (МР № 2
/// п. 5.10).
pub const NO_RECOGNITION_ERROR: &str = "Суму до відшкодування (Дт 375 Кт 716) записують лише на підставі документа про згоду контрагента відшкодувати втрату або рішення суду (МР № 2 п. 5.10): вкажіть номер і дату документа визнання претензії. Поки претензію не визнано, залиште суму 0 — нестача буде на позабалансовому субрахунку 072";

/// The header of «Списання запасів у комісіонера (переробника)».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AgentStockWriteoffHeader {
    /// The commission agent or the processor, the deal party; filled from the contract while blank.
    #[field(
        label = "Контрагент",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = crate::model::roles::AGENT_OR_PROCESSOR, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = crate::documents::common::contract_of(
            Self::F.counterparty.name(),
            &[AgentKind::Commission, AgentKind::Processing]
        )
    )]
    pub contract: Ref<Contract>,
    /// The expense item of the shortage (947 by default).
    #[field(
        label = "Стаття витрат",
        hint = "Типово — «Нестачі і втрати» (рахунок 947)",
        derived(crate::documents::derived::SHORTAGE_EXPENSE_ITEM, &["date"])
    )]
    pub expense_item: Option<Ref<ExpenseItem>>,
    /// The number of the report (act) of the counterparty that states the shortage.
    #[field(label = "Номер звіту (акта) контрагента")]
    pub counterparty_act_number: Option<String>,
    /// Its date.
    #[field(label = "Дата звіту (акта) контрагента")]
    pub counterparty_act_date: Option<Date>,
    /// The amount the counterparty is to compensate.
    #[field(
        label = "Сума до відшкодування контрагентом",
        default,
        hint = "Контрагент відповідає за втрату й нестачу майна (ЦКУ ст. 1021 — комісіонер; ст. 840, 841 — переробник). Дт 375 Кт 716 — лише за документом про згоду контрагента чи рішенням суду (МР № 2 п. 5.10); поки претензію не визнано — 0, нестача йде на позабалансовий субрахунок 072. Випадкове знищення матеріалу в переробника до строку здачі роботи — ризик замовника (ЦКУ ст. 842)"
    )]
    pub claim_amount: Amount,
    /// The number of the document recognising the claim (a letter of consent, an act of
    /// reconciliation, a decision of a court).
    #[field(
        label = "Претензію визнано: номер документа",
        hint = "Лист-згода контрагента, акт звірки чи досудового врегулювання, рішення суду (МР № 2 п. 5.10)"
    )]
    pub claim_recognition_number: Option<String>,
    /// Its date.
    #[field(label = "Претензію визнано: дата документа")]
    pub claim_recognition_date: Option<Date>,
    /// The compensating tax liabilities of the shortage (п. 198.5 «г» ПКУ).
    #[field(
        label = "Нараховувати ПЗ з ПДВ (п. 198.5 ПКУ)",
        hint = "Нестача запасів, ПДВ за якими включено до податкового кредиту, — використання не в господарській діяльності (п. 198.5 «г» ПКУ), і тоді, коли контрагент відшкодовує нестачу: ПЗ на ПДВ від собівартості нестачі за ставкою товару — Дт 947 Кт 641 (ПДВ) і зведена податкова накладна типу 13 останнім днем місяця. Для нестачі в переробника позначку ставить програма",
        derived(crate::documents::derived::SHORTAGE_CONDITIONAL_SUPPLY, &["contract"])
    )]
    pub conditional_supply: bool,
}

/// The tables of «Списання запасів у комісіонера (переробника)».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AgentStockWriteoffTables {
    #[table(label = "Запаси")]
    pub goods: Vec<GoodsItem>,
}

/// «Списання запасів у комісіонера (переробника)».
pub struct AgentStockWriteoffType;

impl DocumentType for AgentStockWriteoffType {
    fn meta(&self) -> DocumentTypeMeta {
        let f = AgentStockWriteoffHeader::F;
        DocumentTypeMeta::of(
            AgentStockWriteoff::CODE,
            "Списання запасів у комісіонера (переробника)",
            "Списання запасів у комісіонерів і переробників",
        )
        .moves(&[AgentStockRecord::CODE, VatEventRecord::CODE])
        .number_prefix("СК-")
        .printable()
        .header_of::<AgentStockWriteoffHeader>()
        .command(
            DocumentCommand::new(
                crate::usecases::GOODS_FILL,
                "Заповнити залишком у контрагента",
            )
            .hint("Рядки — залишок запасів у контрагента за договором на дату документа")
            .needs(&[f.counterparty.name(), f.contract.name()]),
        )
        .tables_of::<AgentStockWriteoffTables>()
    }

    // The shortage's expense item and the conditional supply flag are derived fields
    // (`documents::derived`), so the type computes nothing.

    /// Warns about a shortage of raw materials at a processor without «Нараховувати ПЗ з ПДВ»: the
    /// program charges nothing, but the tax service holds that the liabilities of п. 198.5 ПКУ
    /// arise on lost property with credited VAT even when the loss is compensated (ЗІР, категорія
    /// 101.07, № 43739). Goods at a commission agent are left out: their transfer was a supply with
    /// its own liabilities.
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
        let f = AgentStockWriteoffHeader::F;
        if doc
            .rows(AgentStockWriteoffTables::F.goods.name())
            .is_empty()
        {
            return Ok(());
        }
        if doc.header.blank_at(f.counterparty_act_number)
            || doc.header.blank_at(f.counterparty_act_date)
        {
            out.notice(
                Notice::new(
                    ConsignmentNotice::WriteoffWithoutCounterpartyAct,
                    NO_REPORT_WARNING,
                )
                .at(f.counterparty_act_number.name()),
            );
        }
        if conditional(doc)?
            || !ctx.is_vat_payer(&doc.org, doc.date)?
            || agent_kind(ctx, doc)? != Some(AgentKind::Processing)
        {
            return Ok(());
        }
        out.notice(
            Notice::new(ConsignmentNotice::ShortageVatUnmarked, UNMARKED_WARNING)
                .at(f.conditional_supply.name()),
        );
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = AgentStockWriteoffHeader::read(&doc.header)?;
        let goods = AgentStockWriteoffTables::read(&doc.tables)?.goods;
        let agent = load_agent(ctx, h.counterparty, h.contract, doc.date)?;
        let chart = ctx.chart()?;
        let expense = h.expense_item;
        let account = match expense {
            Some(id) => match ctx.catalog_item_opt(&id.id())? {
                Some(it) => it
                    .data
                    .read(ExpenseItemData::F.account)?
                    .map(|a| a.code().to_string())
                    .filter(|a| !a.is_empty()),
                None => None,
            },
            None => None,
        }
        .unwrap_or_else(|| acc::SHORTAGES_AND_SPOILAGE.code().to_string());
        let charge_vat = h.conditional_supply;
        // The basic rate of an item without one on the date of the write-off.
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        // Without a recognised claim, the cost written off goes to 072 until the counterparty
        // agrees or the court decides (МР № 2 п. 5.10; the calculator `consignment.off_balance`).
        let off_balance = !h.claim_amount.is_positive();
        let mut set = MovementSet::new();
        for (i, row) in goods.iter().enumerate() {
            let mut dr = GlSide::new(&account);
            if let Some(e) = expense {
                dr = dr.sub(ExpenseItem::CODE, e.id());
            }
            // The VAT of the conditional supply follows the final cost of the layers (the
            // calculator `consignment.conditional`, п. 198.5 «г» ПКУ).
            let rate = if charge_vat {
                Some(row_rate(ctx, &rates, None, Some(row.item))?)
            } else {
                None
            };
            for mut r in requests(
                &chart,
                Valuation::Issue {
                    from: agent.place(),
                    item: row.item.id(),
                    qty: row.qty,
                    dr,
                    content: format!(
                        "Нестача запасів у {}, {}",
                        match agent.kind {
                            AgentKind::Commission => "комісіонера",
                            AgentKind::Processing => "переробника",
                        },
                        doc.number
                    ),
                    line: line_no(i),
                },
            ) {
                if let Some(rate) = rate {
                    // Merged into the attributes of the issue.
                    r = r.with(&engine::vat::conditional::attrs(rate, None));
                }
                if off_balance {
                    r = crate::calculators::off_balance::mark(r);
                }
                set.cost(r);
            }
        }
        let claim = h.claim_amount;
        if claim.is_positive() {
            let recovery = IncomeItem::LOSS_RECOVERY.find(ctx)?;
            set.entry(
                acc::entry(
                    acc::DAMAGES_RECEIVABLE.with(agent.counterparty),
                    acc::WRITTEN_OFF_ASSETS_RECOVERED.with(recovery),
                    claim,
                )
                .content(format!(
                    "Претензія контрагенту за нестачу (ЦКУ ст. 1021 — комісіонер; ст. 840, 841 — переробник), {}",
                    doc.number
                )),
            );
        }
        Ok(set)
    }
}

/// Returns the agent kind of a document's contract (`None` if there is no contract or it is not an
/// agent contract).
fn agent_kind(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<AgentKind>> {
    let Some(contract) = doc.header.read(AgentStockWriteoffHeader::F.contract)? else {
        return Ok(None);
    };
    Ok(match ctx.catalog_item_opt(&contract.id())? {
        Some(c) => AgentKind::of_contract_kind(&contract_kind(&c)?),
        None => None,
    })
}

/// Reads «Нараховувати ПЗ з ПДВ» of a document: blank means no, and a value that is not a flag is a
/// field error.
fn conditional(doc: &Document) -> Result<bool> {
    Ok(doc
        .header
        .read(AgentStockWriteoffHeader::F.conditional_supply)?
        == Some(true))
}

/// Registers the document type with its print form.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(AgentStockWriteoffType)
        .print(print::agent_writeoff_act::AgentWriteoffAct)
        .typed::<AgentStockWriteoff>()
        .invariants();
}

/// Invariants of a write-off on its structure (`engine::typed::DocInvariants`): a commission or
/// processing contract, goods of the kind that its agent keeps, the claim, and a conditional supply
/// only for a VAT payer. The document is read as a draft, so these errors come together with the
/// generic ones.
impl DocInvariants for AgentStockWriteoff {
    type Reading = DocDraft<AgentStockWriteoff>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (f, h) = (AgentStockWriteoffHeader::F, &doc.header);
        let (org, date) = (&doc.doc.org, doc.doc.date);
        let deal = DealDraft {
            contract: h.contract,
            counterparty: h.counterparty,
        };
        let kinds = [AgentKind::Commission, AgentKind::Processing];
        let agent = check_agent(ctx, date, deal, f.contract, &kinds, errors)?;
        check_goods(
            ctx,
            (org, date),
            AgentStockWriteoffTables::F.goods,
            &doc.tables.goods,
            agent.map(|a| a.kind),
            errors,
        )?;
        if h.claim_amount.is_some_and(Amount::is_negative) {
            errors.push(
                f.claim_amount
                    .error("Сума до відшкодування не може бути від'ємною"),
            );
        }
        let recognised = h
            .claim_recognition_number
            .as_deref()
            .is_some_and(|n| !n.trim().is_empty())
            && h.claim_recognition_date.is_some();
        if h.claim_amount.is_some_and(Amount::is_positive) && !recognised {
            errors.push(f.claim_recognition_number.error(NO_RECOGNITION_ERROR));
        }
        if h.conditional_supply == Some(true) && !ctx.is_vat_payer(org, date)? {
            errors.push(f.conditional_supply.error(
                "Організація не є платником ПДВ: податкові зобов'язання за п. 198.5 ПКУ не нараховуються",
            ));
        }
        Ok(())
    }
}
