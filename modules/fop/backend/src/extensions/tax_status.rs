//! The single tax payer's part of the core document «Податковий статус» (the capability
//! `TAX_STATUS`): the rate for groups 1–2 set by the local council and its decision, the exemptions
//! from ЄСВ за себе, the military service, the territories of combat actions, and the kinds of
//! activity under the simplified system. Posting projects the status with this part into the
//! module's register `fop.tax_status` (its timeline, [`Timeline`]) from the same document, so the
//! document is the only source. A transition that registers a ФОП as a VAT payer fills in the ІПН
//! of the ФОП (the card sync in [`crate::documents::fop_tax_status`]).

use chrono::Datelike;
use engine::extension::{
    Anchor, Checks, Draft, Event, Extension, Moves, Phase, Read, RegisterKey, TargetField,
};
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::tax_profile::status_doc::{
    Group, System, TaxStatusDocs, TaxStatusHeader as CoreHeader, ThirdGroupRate,
};
use engine::typed::{AnyDocRef, ByCap, DocFields, FieldSet, RegisterRecord};
use kernel::OnDate;

use crate::documents::fop_tax_status::{KvedLine, TaxStatusHeader, TaxStatusTables};

use crate::model::rates::YearRates;
use crate::model::status::{CombatRelief, EsvExemption, Timeline};
use crate::registers::fop_status_marks::StatusMarkRecord;
use crate::registers::fop_tax_status::StatusRecord;

/// The single tax payer's part of «Податковий статус».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FopStatusPart {
    #[field(
        label = "Ставка ЄП на місяць (груп 1–2), грн",
        hint = "Встановлює місцева рада; не більше 10 % ПМ (група 1) або 20 % МЗП (група 2) на 1 січня",
        facet = "Податки",
        default
    )]
    pub fixed_rate: Amount,
    #[field(label = "Рішення місцевої ради (номер і дата)", facet = "Податки")]
    pub local_council_decision: Option<String>,
    #[field(
        label = "Звільнення від ЄСВ за себе",
        default_value(json!(EsvExemption::NotExempt.code())),
        facet = "Пільги і звільнення",
        // A legal entity pays no ЄСВ for itself.
        meta = |f: engine::meta::FieldMeta| f.applies(crate::model::visibility::for_fop())
    )]
    pub esv_exempt: Option<EsvExemption>,
    #[field(
        label = "Звільнення від ЄСВ з",
        facet = "Пільги і звільнення",
        meta = |f: engine::meta::FieldMeta| f.applies(crate::model::visibility::for_fop())
    )]
    pub esv_exempt_from: Option<Date>,
    #[field(
        label = "Звільнення від ЄСВ по",
        facet = "Пільги і звільнення",
        meta = |f: engine::meta::FieldMeta| f.applies(crate::model::visibility::for_fop())
    )]
    pub esv_exempt_to: Option<Date>,
    #[field(label = "Військова служба з", facet = "Пільги і звільнення")]
    pub mobilized_from: Option<Date>,
    #[field(label = "Військова служба по", facet = "Пільги і звільнення")]
    pub mobilized_to: Option<Date>,
    #[field(
        label = "Територія бойових дій / окупації з",
        facet = "Пільги і звільнення"
    )]
    pub combat_territory_from: Option<Date>,
    #[field(
        label = "Територія бойових дій / окупації по",
        facet = "Пільги і звільнення"
    )]
    pub combat_territory_to: Option<Date>,
    #[field(
        label = "Не сплачується на території бойових дій",
        hint = "Групи 1–2 за ці місяці мають право не сплачувати єдиний податок і військовий збір (п. 11 підрозд. 8, пп. 1.12 п. 16¹ підрозд. 10 розд. XX ПКУ). Місяці, за які ви податок сплачуєте, у період не включайте",
        facet = "Пільги і звільнення"
    )]
    pub combat_relief: Option<CombatRelief>,
}

impl Extension for FopStatusPart {
    type On = ByCap<TaxStatusDocs>;
    type Fields = Self;
    type Tables = TaxStatusTables;
    const ANCHOR: Anchor = Anchor::After(CoreHeader::F.vat_registered_on.name());
    /// Choosing the martial-law rate outside its window, or the single tax for a legal entity
    /// before it was a payer of the third group, is an error on the core's fields.
    const GUARDS: &'static [TargetField<ByCap<TaxStatusDocs>>] = &[
        TargetField::owner(CoreHeader::F.rate),
        TargetField::owner(CoreHeader::F.system),
    ];
    const MOVES: &'static [RegisterKey] = &[
        RegisterKey::info::<StatusRecord>(),
        RegisterKey::of::<StatusMarkRecord>(),
    ];

    /// The income of the year sums the receipts of the year (other documents): a warning of the
    /// posting, not of the form.
    fn check_books(
        r: &dyn PostingReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        limit_warning(r, &on.doc.org, on.doc.date, on.view.group, out)
    }

    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        let h = &on.view;
        let (date, org) = (on.doc.date, on.doc.org);
        let single = h.system == Some(System::Single);
        match phase {
            Phase::Withdraw | Phase::Edit => return Ok(()),
            Phase::Commit => {}
        }
        // Under пп. 3 п. 291.4 ПКУ a legal entity has been a payer of the third group since Закон
        // № 71-VIII; before that it was in groups 4 and 6, which chekchek does not support.
        if single && crate::model::rates::legal_entity_before_group3(r, &org, date)? {
            out.error_on(
                CoreHeader::F.system,
                crate::model::rates::LEGAL_ENTITY_BEFORE_GROUP3,
            );
        }
        // п. 9 підрозд. 8 розд. XX ПКУ: the rate of 2 % from 01.04.2022 to 31.07.2023
        if h.rate == Some(ThirdGroupRate::Two)
            && crate::model::rates::FOP_G3_RATE_MARTIAL
                .on(r, date)?
                .is_none()
        {
            out.error_on(
                CoreHeader::F.rate,
                "Ставку 2 % (п. 9 підрозд. 8 розд. XX ПКУ) можна було обрати лише з 01.04.2022 по 31.07.2023: з 01.08.2023 платники повернулися на ставку, яку застосовували до переходу",
            );
        }
        if single && let Some(g) = h.group.filter(|g| g.is_fixed()) {
            let year = YearRates::load(r, kernel::Year::of(date))?;
            let max = year.max_fixed_rate[usize::from(g.number() - 1)];
            match ext.fixed_rate.filter(|r| r.is_positive()) {
                None => {
                    out.error(
                        Self::F.fixed_rate,
                        "Вкажіть ставку єдиного податку на місяць, встановлену місцевою радою",
                    );
                }
                Some(rate) if rate > max => {
                    let base = if g == Group::G1 {
                        format!("10 % прожиткового мінімуму на 01.01.{}", date.year())
                    } else {
                        format!("20 % МЗП на 01.01.{}", date.year())
                    };
                    out.error(
                        Self::F.fixed_rate,
                        format!(
                            "Ставка {} грн перевищує граничну {} грн ({base}, п. 293.2 ПКУ)",
                            kernel::format_amount_ua(rate),
                            kernel::format_amount_ua(max)
                        ),
                    );
                }
                Some(_) => {}
            }
        }
        if single {
            let rows: Vec<KvedLine> = on.doc.table(TaxStatusTables::F.kveds)?;
            if rows.is_empty() {
                out.error_table(
                    TaxStatusTables::F.kveds,
                    "Вкажіть хоча б один вид діяльності (КВЕД), за яким обрано спрощену систему",
                );
            } else if rows.iter().filter(|r| r.main).count() > 1 {
                out.error_table(
                    TaxStatusTables::F.kveds,
                    "Основним може бути лише один вид діяльності",
                );
            }
        }
        for (a, b, to) in [
            (
                ext.esv_exempt_from,
                ext.esv_exempt_to,
                Self::F.esv_exempt_to,
            ),
            (ext.mobilized_from, ext.mobilized_to, Self::F.mobilized_to),
            (
                ext.combat_territory_from,
                ext.combat_territory_to,
                Self::F.combat_territory_to,
            ),
        ] {
            if let (Some(x), Some(y)) = (a, b)
                && y < x
            {
                out.error(to, "Кінець періоду раніше за початок");
            }
        }
        // Both taxes are a right (п. 11 підрозд. 8, пп. 1.12 п. 16¹ підрозд. 10 розд. XX ПКУ): the
        // payer says which one it uses.
        if single
            && h.group.is_some_and(Group::is_fixed)
            && ext.combat_territory_from.is_some()
            && ext.combat_relief.is_none()
        {
            out.error(
                Self::F.combat_relief,
                "Вкажіть, чого ви не сплачуєте за місяці на території бойових дій: єдиного податку, військового збору чи обох",
            );
        }
        Ok(())
    }

    fn contribute(
        _r: &PostingCtx<'_>,
        on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        let h = CoreHeader::read(&on.doc.header)?;
        let record = StatusRecord {
            doc: AnyDocRef(on.doc.id),
            header: TaxStatusHeader::of_parts(&h, ext),
            kveds: on.doc.table(TaxStatusTables::F.kveds)?,
        };
        out.info(crate::registers::info_write(
            &record,
            on.doc.org,
            on.doc.date,
        ))?;
        // Mark the change for the income book calculator, as the book depends on the status.
        out.movement(
            StatusMarkRecord {
                reason: h.reason,
                count: 1,
            }
            .receipt(),
        )?;
        Ok(())
    }

    /// The ІПН of a ФОП registered as a VAT payer.
    fn after(tx: &mut WriteCtx<'_>, on: &Read<Self>, _ext: &Draft<Self>, e: Event) -> Result<()> {
        match e {
            Event::Posted | Event::Unposted | Event::Deleted => {
                crate::documents::fop_tax_status::sync_organization(tx, &on.doc.org)
            }
            Event::Created => Ok(()),
        }
    }
}

/// A transition from the 3rd group to groups 1–2 within a year needs the income since 1 January to
/// be within the limit of the group (п. 291.4), пп. 298.1.5 ПКУ. It is a warning of the posting.
fn limit_warning(
    r: &dyn PostingReads,
    org: &Id,
    date: Date,
    group: Option<Group>,
    out: &mut Checks<FopStatusPart>,
) -> Result<()> {
    let t = Timeline::load(r, org)?;
    // The status in force the day before: the warning of the posting reads the books after the
    // posting is sealed, where the status on `date` is this document itself.
    let (Some(prev), Some(g)) = (
        date.pred_opt()
            .and_then(|d| t.on(d))
            .map(OnDate::into_value),
        group,
    ) else {
        return Ok(());
    };
    if prev.group != Some(Group::G3) || !g.is_fixed() || (date.month() == 1 && date.day() == 1) {
        return Ok(());
    }
    let Some(limit) = YearRates::load(r, kernel::Year::of(date))?.limit(g) else {
        return Ok(());
    };
    let jan1 = kernel::Year::of(date).first_day();
    let mut income = Amount::ZERO;
    for m in crate::queries::income::income_rows(r, org, jan1, date)? {
        income += crate::queries::income::year_signed_income(&m, kernel::Year::of(date))?;
    }
    // The income of the year before the start of the accounting (the opening of a ФОП), if any.
    if let Some(o) = crate::queries::opening::of_year(r, org, kernel::Year::of(date))? {
        income += o.income_between(jan1, date);
    }
    if income > limit {
        out.notice(
            Notice::new(
                FopNotice::TransitionOverLimit,
                format!(
                    "Дохід з початку року {} грн перевищує ліміт групи {} {} грн: перехід до неї неможливий (пп. 298.1.5, п. 291.4 ПКУ)",
                    kernel::format_amount_ua(income),
                    g.number(),
                    kernel::format_amount_ua(limit)
                ),
            )
            .at(CoreHeader::F.group.name()),
        );
    }
    Ok(())
}
