//! «Використання необоротних активів у неоподатковуваних операціях» records that an asset in use,
//! bought or made with VAT, starts being used without a sale in supplies that are exempt from VAT
//! or not an object of it (for example, a server that from now on serves only the export of IT
//! services supplied abroad, or a medical apparatus of a practice exempt under пп. 197.1.5 ПКУ).
//!
//! **Basis.** Under п. 198.5 ПКУ the payer charges tax liabilities on the base of п. 189.1 and
//! draws up a consolidated tax invoice by the last day of the period «за … необоротними активами,
//! придбаними/виготовленими з податком на додану вартість …, у разі якщо такі … необоротні активи …
//! починають використовуватися: а) в операціях, що не є об'єктом оподаткування … або місце
//! постачання яких розташоване за межами митної території України; б) в операціях, звільнених від
//! оподаткування …», and the date is «на дату початку їх фактичного використання, визначену в
//! первинних документах» (абз. 9). The base (п. 189.1) is the balance (residual) value at the start
//! of the document's month; for an asset that came onto the balance sheet during that month it is
//! the carrying amount on the date, as in a sale ([`super::asset_disposal::compensating`]). The
//! rate is that of the purchase (the row field «ПДВ при придбанні»; a provisional decision).
//!
//! The document books Dt 949 [«Податкові зобов'язання з ПДВ за п. 198.5, 199.1 ПКУ»] Ct 641 per
//! asset and writes the event `EXEMPT_USE` / `NOT_OBJECT_USE` of `vat_events`. That gives the
//! consolidated tax invoice of type 09 / 08, code 1, on the last day of the month («Сформувати ПН»,
//! `mod-vat`), and lines 4.1–4.3 of the return. The asset stays in use and keeps being depreciated;
//! a later sale of it in the same kind of supply adds nothing («ПДВ при придбанні: без ПЗ за
//! п. 198.5 ПКУ» in the disposal, filled in automatically, [`compensating::charged_before`]).
//! Nothing is charged for an asset bought before the registration as a VAT payer (no right to the
//! tax credit, nothing to compensate: «Без ПЗ» is filled in, and the row warns about the wording of
//! абз. 1 п. 198.5), or for an exempt use under a benefit whose operations the law takes out of
//! п. 198.5 (пп. «б» п. 198.5: пп. 197.1.28, п. 197.11; підрозд. 2 розд. XX: п. 26, пп. 4 і 5
//! п. 32, п. 46, п. 99; the header field «Код пільги», the list `engine::vat::benefits`, as for the
//! sale of an asset under a contract with such a code). The event names the receipts of the asset
//! and the row field «ПН придбання», which is графа 2 of the consolidated tax invoice (Порядок
//! № 1307 п. 16 пп. 1, [`compensating::Acquisition`]). If the asset returns to taxable supplies, an
//! adjustment of the consolidated tax invoice may decrease the liabilities (абз. 6 п. 198.5: «може
//! зменшити», on the residual value at the start of the return period, lines 4.1.1–4.3.1). The
//! accountant draws it up; the program does not (`engine/docs/help/09-assets.md`, «Обмеження»). An
//! organization that is not a VAT payer on the date charges nothing.

pub mod print {
    pub mod untaxed_use_act;
}

use engine::accounting::registers::vat_events::VatEventRecord;
use engine::assets::FixedAsset;
use engine::document::Phase;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, FieldSet, Kind, NoFields, Ref,
    Remainder, Taken, TypedRow,
};
use engine::vat::VatRates;
use engine::vat::benefits::{self, Exclusion};
use engine::vat::conditional::Use;
use kernel::Percent;

use super::asset_disposal::compensating::{self, Choice};
use super::asset_disposal::{CREDIT_SHARE_HINT, CREDIT_SHARE_LABEL, InputVat};
use super::common::{check_rows, display_bound, draft_card, path, row_card, row_error, row_msg};
use super::{ASSETS_LABEL, AssetCommissioning, AssetOpening};
use crate::documents::asset_disposal::min_base_floor;
use crate::model::choice::{AssetState, asset_choices};
use crate::queries::state;
use crate::rules::notices::AssetsNotice;
use engine::notice::Notice;

engine::document_kind!(
    /// «Використання необоротних активів у неоподатковуваних операціях».
    pub AssetUntaxedUse = "assets.untaxed_use"
);
engine::typed_document!(
    AssetUntaxedUse => header = UntaxedUseHeader, tables = UntaxedUseTables, totals = NoFields
);

/// Code of the document type.
pub const UNTAXED_USE: &str = AssetUntaxedUse::CODE;

/// The supplies the assets begin to be used in (пп. «а», «б» п. 198.5 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UntaxedKind {
    /// Exempt from VAT (ст. 197, підрозд. 2 розд. XX ПКУ): the consolidated tax invoice of type 09.
    #[value(
        code = "EXEMPT",
        label = "Операції, звільнені від оподаткування (пп. «б» п. 198.5 ПКУ)"
    )]
    Exempt,
    /// Not an object of VAT or supplied outside the customs territory (ст. 196, п. 186.2–186.3
    /// ПКУ): the consolidated tax invoice of type 08.
    #[value(
        code = "NOT_OBJECT",
        label = "Операції, що не є об'єктом оподаткування або з місцем постачання за межами митної території (пп. «а» п. 198.5 ПКУ)"
    )]
    NotObject,
}

impl UntaxedKind {
    /// The use of п. 198.5 ПКУ.
    pub const fn use_(self) -> Use {
        match self {
            UntaxedKind::Exempt => Use::Exempt,
            UntaxedKind::NotObject => Use::NotObject,
        }
    }
}

/// The header: the kind of supplies and the primary document that records the start of use.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct UntaxedUseHeader {
    // The column «Вид операції» of the journals (`doc.list` `operation$`).
    #[field(
        label = "Вид операції",
        meta = |f: engine::meta::FieldMeta| f.role(engine::meta::FieldRole::Operation)
    )]
    pub kind: UntaxedKind,
    #[field(
        label = "Підстава",
        hint = "Наказ керівника чи інший первинний документ, що визначає дату початку фактичного використання (абз. 9 п. 198.5 ПКУ)"
    )]
    pub reason: Option<String>,
    /// The VAT benefit code of the exempt supplies (as in the ДПС handbooks of tax benefits): a
    /// benefit whose operations the law takes out of п. 198.5 ПКУ charges nothing.
    #[field(
        label = "Код пільги з ПДВ",
        hint = "Для операцій, звільнених від оподаткування: код пільги з ПДВ за Довідником податкових пільг ДПС, за якою звільнено операції, де використовуватимуть об'єкт. До операцій пільг пп. 197.1.28, п. 197.11 ПКУ, п. 26, пп. 4 і 5 п. 32, п. 46, п. 99 підрозд. 2 розд. XX ПКУ п. 198.5 ПКУ не застосовується — ПЗ не нараховуються"
    )]
    pub vat_benefit_code: Option<String>,
}

/// The benefit of the header: the kind of the supplies and the code (a draft may have neither).
#[derive(Debug, Clone, Copy)]
struct Benefit<'a> {
    kind: Option<UntaxedKind>,
    code: Option<&'a str>,
}

impl<'a> Benefit<'a> {
    fn of(kind: Option<UntaxedKind>, code: Option<&'a str>) -> Self {
        Benefit { kind, code }
    }

    /// The exclusion that the law makes from п. 198.5 ПКУ for the exempt supplies of the benefit on
    /// `date` (пп. «б» п. 198.5; підрозд. 2 розд. XX ПКУ; `engine::vat::benefits`), or `None` if
    /// the use charges the liabilities. The document has no contract, so a code that excludes
    /// п. 198.5 only under a state contract of the defence procurement (пп. 4 і 5 п. 32 from
    /// 03.05.2023 to 25.12.2025) does not exclude it here; [`Self::defence_only`] warns.
    fn excluded(self, ctx: &dyn engine::BoundedReads, date: Date) -> Result<Option<Exclusion>> {
        self.exclusion(ctx, date, false)
    }

    /// The code excludes п. 198.5 ПКУ on `date` only under a state contract of the defence
    /// procurement (пп. 4 і 5 п. 32 підрозд. 2 розд. XX ПКУ before 26.12.2025).
    fn defence_only(self, ctx: &dyn engine::BoundedReads, date: Date) -> Result<Option<Exclusion>> {
        if self.excluded(ctx, date)?.is_some() {
            return Ok(None);
        }
        self.exclusion(ctx, date, true)
    }

    fn exclusion(
        self,
        ctx: &dyn engine::BoundedReads,
        date: Date,
        defence_contract: bool,
    ) -> Result<Option<Exclusion>> {
        match (self.kind, self.code) {
            (Some(UntaxedKind::Exempt), Some(code)) => {
                Ok(benefits::exclusion(ctx, date, code, defence_contract)?
                    .filter(|e| e.no_compensation))
            }
            (Some(UntaxedKind::Exempt | UntaxedKind::NotObject) | None, _) => Ok(None),
        }
    }
}

/// The error for a row of a VAT payer without «ПДВ при придбанні».
const INPUT_VAT_REQUIRED: &str = "вкажіть «ПДВ при придбанні»: об'єкт, придбаний або виготовлений з ПДВ, який починають використовувати в неоподатковуваних операціях, дає податкові зобов'язання за п. 198.5 ПКУ";

/// A row: the asset, its residual value at the start of the month (the base) and the VAT of its
/// purchase.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct UntaxedUseLine {
    #[field(
        key,
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::InUse],
            "Необоротний актив «{value}» не перебуває в експлуатації (не введений або вже вибув)",
        )
    )]
    pub asset: Ref<FixedAsset>,
    #[field(
        label = "База оподаткування",
        read_only,
        hint = "Балансова (залишкова) вартість на початок місяця документа (п. 189.1 ПКУ); для об'єкта, що надійшов у цьому місяці, — на дату документа. Для «ПДВ при придбанні: частина вартості, придбана з податковим кредитом» — ця вартість × «Частка з податковим кредитом, %»"
    )]
    pub base: Option<Amount>,
    #[field(
        derived(INPUT_VAT_RULE, &["asset"]),
        label = "ПДВ при придбанні",
        hint = "Об'єкт, придбаний або виготовлений з ПДВ, дає ПЗ за п. 198.5 ПКУ за ставкою придбання; придбаний до 01.07.2015 — лише якщо ПДВ було включено до податкового кредиту. Придбаний до реєстрації платником ПДВ — «Без ПЗ», а поліпшений після реєстрації з податковим кредитом — «Частина вартості, придбана з податковим кредитом» з часткою поліпшення (обирає програма)"
    )]
    pub input_vat: Option<InputVat>,
    /// The share of the residual value bought with the tax credit for
    /// [`InputVat::CreditShare`] ([`crate::documents::asset_disposal::credit_share`]).
    #[field(
        label = CREDIT_SHARE_LABEL,
        ctor = decimal,
        hint = CREDIT_SHARE_HINT,
        derived(INPUT_VAT_RULE, &["asset", "inputVat"])
    )]
    pub credit_share: Option<Percent>,
    #[field(label = "ПДВ", read_only)]
    pub vat: Option<Amount>,
    #[field(
        label = compensating::ACQUISITION_LABEL,
        hint = compensating::ACQUISITION_HINT
    )]
    pub acquisition_invoice: Option<String>,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct UntaxedUseTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<UntaxedUseLine>,
}

impl DocumentType for AssetUntaxedUse {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            UNTAXED_USE,
            "Використання необоротних активів у неоподатковуваних операціях",
            "Використання необоротних активів у неоподатковуваних операціях",
        )
        .moves(&[VatEventRecord::CODE])
        .number_prefix("ВНО-")
        .printable()
        .based_on_type::<AssetCommissioning>()
        .based_on_type::<AssetOpening>()
        // Asset cards name no deal.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        .base_date(BaseDate::consumes(
            "починають використовувати об'єкт, введений в експлуатацію цим документом",
        ))
        .base_side_none(
            "an asset document has no side (counterparty, employee): the base only fills the assets",
        )
        .header_of::<UntaxedUseHeader>()
        .tables_of::<UntaxedUseTables>()
    }

    /// Fills the base (the residual value at the start of the month) and the VAT of the rows, and
    /// puts «Без ПЗ» in a blank «ПДВ при придбанні» of an asset with nothing to compensate (bought
    /// before the registration as a VAT payer, or with the liabilities already charged).
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let at = display_bound(doc);
        let (org, date) = (doc.org, doc.date);
        let rates = VatRates::on(ctx, date)?;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let header = UntaxedUseHeader::read_draft(&doc.header).value;
        let excluded = Benefit::of(header.kind, header.vat_benefit_code.as_deref())
            .excluded(ctx, date)?
            .is_some();
        let f = UntaxedUseLine::F;
        for row in doc.rows_mut(UntaxedUseTables::F.assets.name()) {
            let card = draft_card(ctx, row.read(f.asset)?)?;
            let floor = match &card {
                Some(card) => Some(min_base_floor(ctx, &org, card, date, at)?),
                None => None,
            };
            // The choice and the share are derived ([`INPUT_VAT_RULE`]); another choice than the
            // share has no share, over one typed too.
            if !matches!(row.read(f.input_vat)?, Some(InputVat::CreditShare) | None) {
                row.unset(f.credit_share);
            }
            let share = row.read(f.credit_share)?;
            let choice = row.read(f.input_vat)?.map(|input| Choice { input, share });
            // The base for the choice: the residual value or a share of it.
            let base = match (floor, choice) {
                (Some(floor), Some(c)) => c.base(floor),
                (floor, _) => floor,
            };
            row.write_opt(f.base, base);
            // A row without a choice yet, or with an excluded benefit, has no VAT.
            let rate = choice.and_then(|c| c.input.rate());
            let vat = match (base, rate) {
                (Some(base), Some(rate)) if !excluded => {
                    compensating::liability(&rates, base, rate).map(|(_, vat)| vat)
                }
                (Some(_) | None, _) => None,
            };
            row.write_opt(f.vat, vat);
        }
        Ok(())
    }

    /// The warnings of the document ([`Phase::Edit`]): the benefit without п. 198.5, the asset
    /// bought before the registration, the liabilities already charged, графа 2 without the
    /// invoice of the purchase.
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
        out.notices(warnings(ctx, doc)?);
        Ok(())
    }

    /// Warnings on the rows that read the purchases, reported when the document is posted.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Commit && out.shows_warnings() {
            out.notices(books_warnings(ctx, doc)?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let h = UntaxedUseHeader::read(&doc.header)?;
        let asset_field = UntaxedUseLine::F.asset.name();
        let mut set = MovementSet::new();
        if !ctx.is_vat_payer(&org, doc.date)? {
            return Ok(set);
        }
        let rates = VatRates::on(ctx, doc.date)?;
        // пп. «б» п. 198.5 ПКУ: the operations of the benefit are taken out of п. 198.5
        let excluded = Benefit::of(Some(h.kind), h.vat_benefit_code.as_deref())
            .excluded(ctx, doc.date)?
            .is_some();
        let what = match h.kind {
            UntaxedKind::Exempt => "початок використання в операціях, звільнених від оподаткування",
            UntaxedKind::NotObject => {
                "початок використання в операціях, що не є об'єктом оподаткування"
            }
        };
        for (i, line) in doc.table(UntaxedUseTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, line.asset)?;
            if !state::usage(ctx, &org, card.id, ctx.at())?.in_use {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} не перебуває в експлуатації (не введений, утримується для продажу або вже вибув)",
                        card.title()
                    ),
                ));
            }
            if excluded {
                continue;
            }
            // A blank choice is resolved for an asset bought before the registration or already
            // charged (`fill` proposes the same).
            let Some(choice) = compensating::resolve(
                ctx,
                &org,
                &card,
                doc.date,
                Some(engine::typed::AnyDocRef(doc.id)),
                (line.input_vat, line.credit_share),
            )?
            else {
                return Err(row_error(
                    i,
                    UntaxedUseLine::F.input_vat.name(),
                    INPUT_VAT_REQUIRED,
                ));
            };
            let Some(rate) = choice.input.rate() else {
                continue;
            };
            let floor = min_base_floor(ctx, &org, &card, doc.date, ctx.at())?;
            let Some(base) = choice.base(floor) else {
                return Err(row_error(
                    i,
                    UntaxedUseLine::F.credit_share.name(),
                    compensating::SHARE_REQUIRED,
                ));
            };
            compensating::post_of(
                ctx,
                &rates,
                &mut set,
                (&card, h.kind.use_(), rate),
                base,
                (UNTAXED_USE, what),
                compensating::Acquisition::of(
                    ctx,
                    &org,
                    card.id,
                    line.acquisition_invoice.as_deref(),
                )?,
            )?;
        }
        Ok(set)
    }
}

/// The document на підставі a document that put the assets into use: the assets of its rows,
/// each once (`engine::typed::FromBasis`).
impl<B> engine::typed::FromBasis<B> for AssetUntaxedUse
where
    B: super::common::AssetSource + engine::typed::Basis<Read = DocDraft<B>>,
{
    fn from_basis(
        basis: &DocDraft<B>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let rows = doc.rows_mut(UntaxedUseTables::F.assets.name());
        for asset in super::common::source_assets(basis) {
            let mut r = Row::new();
            r.write(UntaxedUseLine::F.asset, asset);
            rows.push(r);
        }
        Ok(taken.whole())
    }
}

/// The invariants of the document (`engine::typed::DocInvariants`): the rows of assets.
impl DocInvariants for AssetUntaxedUse {
    type Reading = DocDraft<AssetUntaxedUse>;

    fn check_reads(
        doc: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        check_rows(doc.tables.assets.iter().map(|l| l.asset), errors);
        let h = &doc.header;
        let code_field = UntaxedUseHeader::F.vat_benefit_code.name();
        let code = h.vat_benefit_code.as_deref().map(str::trim);
        if let Some(code) = code.filter(|c| !c.is_empty()) {
            if h.kind == Some(UntaxedKind::NotObject) {
                errors.push(FieldError::new(
                    code_field,
                    "Код пільги вказують лише для операцій, звільнених від оподаткування",
                ));
            } else if !engine::vat::is_vat_benefit_code(code) {
                errors.push(FieldError::new(
                    code_field,
                    format!("Код пільги: {}", engine::vat::VAT_BENEFIT_CODE_TEXT),
                ));
            }
        }
        // «ПДВ при придбанні» is required of a VAT payer's row that bears the liabilities
        let (org, date, id) = (doc.doc.org, doc.doc.date, doc.doc.id);
        if !r.is_vat_payer(&org, date)? {
            return Ok(());
        }
        if Benefit::of(h.kind, h.vat_benefit_code.as_deref())
            .excluded(r, date)?
            .is_some()
        {
            return Ok(());
        }
        for (i, line) in doc.tables.assets.iter().enumerate() {
            if compensating::share_out_of_range(line.credit_share) {
                errors.push(FieldError::new(
                    path(i, UntaxedUseLine::F.credit_share.name()),
                    row_msg(i, compensating::SHARE_RANGE),
                ));
            }
            if line.input_vat.is_some() {
                continue;
            }
            let Some(card) = draft_card(r, line.asset)? else {
                continue;
            };
            if compensating::proposal(r, &org, &card, date, Some(engine::typed::AnyDocRef(id)))?
                .is_none()
            {
                errors.push(FieldError::new(
                    path(i, UntaxedUseLine::F.input_vat.name()),
                    row_msg(i, INPUT_VAT_REQUIRED),
                ));
            }
        }
        Ok(())
    }
}

/// Warnings of the document (`DocumentType::check`, `Phase::Edit`) for a VAT payer: the benefit
/// whose operations the law takes out of п. 198.5 ПКУ (and the one excluded only under a state
/// contract of the defence procurement); per row, an asset bought before the registration as a VAT
/// payer, liabilities already charged by another document, and графа 2 of the consolidated tax
/// invoice without the purchase invoice.
fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(out);
    }
    // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let h = UntaxedUseHeader::read_draft(&doc.header).value;
    let benefit = Benefit::of(h.kind, h.vat_benefit_code.as_deref());
    let code_field = UntaxedUseHeader::F.vat_benefit_code.name();
    if let Some(e) = benefit.excluded(ctx, doc.date)? {
        out.push(Notice::on(
            AssetsNotice::UntaxedBenefitExcluded,
            FieldError::new(
            code_field,
            format!(
                "До операцій пільги {} ({}) п. 198.5 ПКУ не застосовується: податкові зобов'язання за об'єктами документа не нараховано",
                e.code, e.norm
            ),
        )));
        return Ok(out);
    }
    if let Some(e) = benefit.defence_only(ctx, doc.date)? {
        out.push(Notice::on(
            AssetsNotice::UntaxedBenefitDefenceOnly,
            FieldError::new(
            code_field,
            format!(
                "До 26.12.2025 п. 198.5 ПКУ не застосовувався до операцій пільги {} ({}) лише в частині постачання за державними контрактами з оборонних закупівель: документ договору не має, тож податкові зобов'язання нараховано. Якщо об'єкт використовуватимуть лише в таких постачаннях, оберіть «Без ПЗ за п. 198.5 ПКУ»",
                e.code, e.norm
            ),
        )));
    }
    // The rows read the purchases of the assets: `books_warnings` (posting).
    Ok(out)
}

/// Registers the print form of the document.
pub(crate) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::untaxed_use_act::UntaxedUseAct);
}

/// Warnings on the rows that read the asset purchases (other documents): bought before the
/// registration, liabilities charged before. These are warnings of the posting, not of the form.
fn books_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(out);
    }
    // saturate(input): `books_warnings` reads a form, a card or a draft before it is saved; the
    // generic check on save reports a malformed field
    let h = UntaxedUseHeader::read_draft(&doc.header).value;
    let benefit = Benefit::of(h.kind, h.vat_benefit_code.as_deref());
    if benefit.excluded(ctx, doc.date)?.is_some() {
        return Ok(out);
    }
    let rates = VatRates::on(ctx, doc.date)?;
    let at = display_bound(doc);
    let input_field = UntaxedUseLine::F.input_vat.name();
    for (i, row) in doc
        .table_draft(UntaxedUseTables::F.assets)
        .strict()?
        .iter()
        .enumerate()
    {
        let Some(card) = draft_card(ctx, row.asset)? else {
            continue;
        };
        let choice = row.input_vat.map(|input| Choice {
            input,
            share: row.credit_share,
        });
        let rate = choice.and_then(|c| c.input.rate());
        let floor = min_base_floor(ctx, &doc.org, &card, doc.date, at)?;
        if let Some((code, text)) = compensating::registration_warning(
            ctx,
            &rates,
            (&doc.org, &card, doc.date),
            floor,
            choice,
        )? {
            out.push(Notice::on(
                code,
                FieldError::new(path(i, input_field), row_msg(i, text)),
            ));
        }
        if let Some(charged) = compensating::charged_before(
            ctx,
            &doc.org,
            card.id,
            doc.date,
            Some(engine::typed::AnyDocRef(doc.id)),
        )? {
            let by = ctx.repr(&charged.doc.to_string())?;
            out.push(Notice::on(
                AssetsNotice::CompensatingChargedBefore,
                FieldError::new(
                    path(i, input_field),
                    row_msg(i, compensating::charged_text(&by, &charged, rate.is_some())),
                ),
            ));
        }
        if let (Some(rate), Some(base)) = (rate, choice.and_then(|c| c.base(floor)))
            && compensating::liability(&rates, base, rate).is_some()
            && compensating::Acquisition::of(
                ctx,
                &doc.org,
                card.id,
                row.acquisition_invoice.as_deref(),
            )?
            .is_empty()
        {
            out.push(Notice::on(
                AssetsNotice::AcquisitionInvoiceMissing,
                FieldError::new(
                    path(i, UntaxedUseLine::F.acquisition_invoice.name()),
                    row_msg(i, compensating::ACQUISITION_MISSING),
                ),
            ));
        }
    }
    Ok(out)
}

/// The rule for «ПДВ при придбанні» and «Частка з податковим кредитом, %» in a row of an untaxed
/// use: the proposal from the asset's history (`compensating::derive_choice`) until the accountant
/// chooses otherwise.
pub const INPUT_VAT_RULE: &str = "assets.untaxedUseInputVat";

/// Applies [`INPUT_VAT_RULE`] to the field of the row in `scope`.
pub(crate) fn derive_input_vat(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(row), Some(org), Some(date)) = (scope.row, scope.org, scope.date) else {
        return Ok(None);
    };
    let f = UntaxedUseLine::F;
    // saturate(input): a malformed asset of a draft row is none; the check of the row reports it
    let Some(card) = draft_card(ctx, row.read(f.asset).ok().flatten())? else {
        return Ok(None);
    };
    compensating::derive_choice(
        ctx,
        (&org, &card, date, scope.id.map(engine::typed::AnyDocRef)),
        row,
        scope.field,
        (f.input_vat, f.credit_share),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::vat::VatRate;

    #[test]
    fn the_kinds_give_the_uses_of_198_5() {
        assert_eq!(UntaxedKind::Exempt.use_(), Use::Exempt);
        assert_eq!(UntaxedKind::NotObject.use_(), Use::NotObject);
        assert_eq!(InputVat::Vat7.rate(), Some(VatRate::Seven));
        assert_eq!(InputVat::None.rate(), None);
    }
}
