//! «Введення залишків необоротних активів»: assets already in use when the accounting starts. The
//! document books Dt 10x Ct 00 (initial cost) and Dt 00 Ct 131/132/133 (accumulated depreciation),
//! registers the asset as in use from the given commissioning date, and writes the tax cost and the
//! accumulated tax depreciation to `assets.tax_depreciation` (for an empty accumulated tax
//! depreciation see [`default_tax_accumulated`]). The accumulated depreciation, accounting and tax
//! alike, is a historical fact: the closing does not catch up its difference from the plan, and the
//! document warns about that difference.

use crate::rules::notices::AssetsNotice;
use engine::acc;
use engine::assets::FixedAsset;
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, Kind, NoFields, Ref, RegisterRecord,
    TypedRow,
};
use kernel::BookCost;

use super::ASSETS_LABEL;
use super::common::{
    AssetSource, check_rows, path, row_card, row_error, row_msg, tax_group_cost_problem,
};
use crate::domain::accrual::{
    default_tax_accumulated, planned_accumulated, planned_tax_accumulated,
};
use crate::domain::method::Method;
use crate::domain::text::fmt_uah;
use crate::model::catalogs::fixed_asset::validate::is_short_life;
use crate::model::catalogs::fixed_asset::{
    residual_error, residual_problem, tax_term_problem, term_error,
};
use crate::model::choice::{AssetState, asset_choices};
use crate::model::norms;
use crate::model::policy::AssetsPolicy;
use crate::queries::state;
use crate::registers::{InUseAttrs, InUseRecord, OutputRecord, TaxOp, TaxRecord};

engine::document_kind!(
    /// «Введення залишків необоротних активів».
    pub AssetOpening = "assets.opening"
);
engine::typed_document!(
    AssetOpening => header = NoFields, tables = OpeningTables, totals = OpeningTotals
);

/// Code of the document type.
pub const OPENING: &str = AssetOpening::CODE;

/// A row: an asset in use when the accounting starts, with its balances.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OpeningLine {
    #[field(
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::New],
            "Необоротний актив «{value}» уже обліковується в експлуатації або як утримуваний для продажу",
        )
    )]
    pub asset: Ref<FixedAsset>,
    #[field(label = "Дата введення в експлуатацію")]
    pub commissioned_on: Date,
    #[field(label = "Первісна вартість")]
    pub cost: Amount,
    #[field(
        label = "Накопичений знос",
        default,
        hint = "Знос на дату залишків з попереднього обліку. Програма бере його як є: різницю з плановим зносом закриття місяців не донараховує, амортизація кожного місяця — за первісними параметрами картки"
    )]
    pub accumulated: Amount,
    /// If blank, the initial cost.
    #[field(
        label = "Податкова вартість",
        hint = "Вартість для податкової амортизації (ст. 138 ПКУ). Якщо не заповнено — первісна вартість"
    )]
    pub tax_cost: Option<Amount>,
    /// If blank, [`default_tax_accumulated`] applies.
    #[field(
        label = "Податковий знос",
        hint = "Накопичена податкова амортизація на дату залишків. Якщо не заповнено — дорівнює зносу, коли податкові метод, строк і ліквідаційна вартість картки такі самі, як бухгалтерські; інакше — плановому податковому зносу за податковим строком картки. Різниця з плановим не доганяється наступними місяцями"
    )]
    pub tax_accumulated: Option<Amount>,
    /// Write-downs of the asset charged to expenses before the opening balances and not since
    /// covered by revaluations recognized as income: the opening value of the limit of п. 138.2
    /// абз. 4 ПКУ.
    #[field(
        label = "Уцінки у витратах, не покриті дооцінками",
        default,
        hint = "Сума уцінок об'єкта, віднесених до витрат до дати залишків, мінус дооцінки, віднесені до доходів. У цих межах наступна дооцінка йде в доходи (НП(С)БО 7 п. 20) і зменшує фінансовий результат для податку на прибуток (п. 138.2 ПКУ). Візьміть з регістрів аналітичного обліку основних засобів; якщо уцінок не було — 0"
    )]
    pub prior_writedowns: Amount,
    /// Impairment losses of the asset charged to expenses before the opening balances and not
    /// reversed since: the opening value of the limit of п. 138.2 абз. 5 ПКУ.
    #[field(
        label = "Втрати від зменшення корисності, не відновлені",
        default,
        hint = "Сума втрат від зменшення корисності об'єкта, віднесених до витрат до дати залишків, мінус вигоди від відновлення корисності (і дооцінки в доходах, що їх покрили). У цих межах відновлення корисності зменшує фінансовий результат для податку на прибуток (п. 138.2 ПКУ, НП(С)БО 28 п. 18)"
    )]
    pub prior_impairment: Amount,
    #[field(
        label = "Виробіток з початку амортизації",
        default,
        hint = "Лише для виробничого методу: обсяг продукції (робіт), за який уже нараховано знос"
    )]
    pub output: Qty,
}

impl OpeningLine {
    /// The tax cost (the initial cost if blank).
    fn tax_cost(&self) -> Amount {
        // saturate: a blank tax cost is the initial cost (the field's hint)
        self.tax_cost.unwrap_or(self.cost)
    }
}

/// The table parts of «Введення залишків необоротних активів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct OpeningTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<OpeningLine>,
}

/// The totals (not shown under the form): the costs and the accumulated depreciation.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct OpeningTotals {
    #[field(no_meta)]
    pub cost: Option<Amount>,
    #[field(no_meta)]
    pub accumulated: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

impl DocumentType for AssetOpening {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            OPENING,
            "Введення залишків необоротних активів",
            "Введення залишків необоротних активів",
        )
        .total_labels(&[
            ("cost", "Первісна вартість"),
            ("accumulated", "Накопичений знос"),
        ])
        .total_duplicate("total", "Усього", "cost")
        .moves(&[InUseRecord::CODE, TaxRecord::CODE, OutputRecord::CODE])
        .capability(Cap::AssetOpening)
        .number_prefix("ЗНА-")
        .tables_of::<OpeningTables>()
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let (mut cost, mut accumulated) = (Amount::ZERO, Amount::ZERO);
        for l in doc.table_draft(OpeningTables::F.assets).strict()? {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            cost += l.cost.unwrap_or(Amount::ZERO);
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            accumulated += l.accumulated.unwrap_or(Amount::ZERO);
        }
        let t = OpeningTotals::F;
        doc.totals.write(t.cost, cost);
        doc.totals.write(t.accumulated, accumulated);
        doc.totals.write(t.total, cost);
        Ok(())
    }

    /// Warns how the entered accumulated depreciation differs from the accounting plan, what
    /// accumulated tax depreciation the posting takes and how it differs from the tax plan: an
    /// empty field is taken as the planned amount, and for an amount entered off the plan the
    /// closing will not catch up the difference.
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
        let org = doc.org;
        let basis = AssetsPolicy::for_org(ctx, &org, doc.date)?.year_basis;
        let f = OpeningLine::F;
        for (i, row) in doc
            .table_draft(OpeningTables::F.assets)
            .strict()?
            .into_iter()
            .enumerate()
        {
            let (Some(asset), Some(commissioned_on)) = (row.asset, row.commissioned_on) else {
                continue;
            };
            let card = crate::model::AssetCard::load(ctx, &org, asset);
            let Some(card) = engine::unless_refused(card)? else {
                continue;
            };
            if commissioned_on > doc.date {
                continue;
            }
            // п. 52 підрозд. 4 розд. XX ПКУ: an asset whose depreciation started before the switch
            // `assets.tax_production_method` may use the production method in tax accounting only
            // if the taxpayer decided to move to it (from the II–IV quarters of 2020, with an
            // inventory count). The program does not store that decision, so the accountant
            // confirms it.
            if card.tax_method == Method::Production
                && !card.tax_one_off()
                && !norms::tax_production_allowed(ctx, norms::production_start(commissioned_on))?
            {
                out.notice(Notice::on(
                    AssetsNotice::OpeningTaxProductionBefore2020,
                    FieldError::new(
                    path(i, f.asset.name()),
                    row_msg(
                        i,
                        format!(
                            "податковий виробничий метод для {}, введеного в експлуатацію {}, законний лише якщо платник перейшов на нього рішенням за п. 52 підрозд. 4 розд. XX ПКУ (з II–IV кварталу 2020 року, з інвентаризацією). Якщо такого рішення не було — оберіть у картці податковий метод, яким амортизувався об'єкт",
                            card.title(),
                            kernel::format_date_ua(commissioned_on)
                        ),
                    ),
                )));
            }
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let cost = row.cost.unwrap_or(Amount::ZERO);
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let accumulated = row.accumulated.unwrap_or(Amount::ZERO);
            // saturate: a blank tax cost is the initial cost (the field's hint)
            let tax_cost = row.tax_cost.unwrap_or(cost);
            // A historical fact: a warning, not a correction.
            if let Some(planned) = planned_accumulated(
                &card,
                commissioned_on,
                doc.date,
                cost,
                // saturate: a blank field of a draft is zero here; the check reports the blank field
                // itself
                row.output.unwrap_or(Qty::ZERO),
                basis,
            ) && planned != accumulated
            {
                out.notice(Notice::on(
                    AssetsNotice::OpeningAccumulatedGap,
                    FieldError::new(
                        path(i, f.accumulated.name()),
                        row_msg(
                            i,
                            format!(
                                "знос {} відрізняється від планового на дату залишків {}: закриття місяців не донараховує різницю {}, амортизація кожного місяця — за первісними параметрами картки; помилку минулих років виправляють окремою операцією (НП(С)БО 6 п. 4) або переглядають строк корисного використання (НП(С)БО 7 п. 25)",
                                fmt_uah(accumulated),
                                fmt_uah(planned),
                                fmt_uah((planned - accumulated).abs())
                            ),
                        ),
                    ),
                ));
            }
            let Some(planned) =
                planned_tax_accumulated(&card, commissioned_on, doc.date, tax_cost, basis)
            else {
                continue;
            };
            let message = match row.tax_accumulated {
                None => {
                    let taken = default_tax_accumulated(
                        &card,
                        commissioned_on,
                        doc.date,
                        (cost, accumulated),
                        tax_cost,
                        basis,
                    );
                    if taken != accumulated {
                        format!(
                            "податковий знос не заповнено — прийнято плановий за податковим строком картки {} (бухгалтерський знос {}): податкові метод, строк або ліквідаційна вартість відрізняються від бухгалтерських; плановий знос не враховує консервації, модернізацій і переоцінок до дати залишків — у такому разі введіть фактичний податковий знос",
                            fmt_uah(taken),
                            fmt_uah(accumulated)
                        )
                    } else if taken != planned {
                        format!(
                            "податковий знос не заповнено — прийнято бухгалтерський {}, а плановий на дату залишків {}: закриття місяців не доганяє різницю {} у податковому обліку, як і в бухгалтерському",
                            fmt_uah(taken),
                            fmt_uah(planned),
                            fmt_uah((planned - taken).abs())
                        )
                    } else {
                        continue;
                    }
                }
                Some(entered) if entered != planned => format!(
                    "податковий знос {} відрізняється від планового на дату залишків {}: закриття місяців не доганяє різницю {}, податкова амортизація кожного місяця — за податковим планом; помилку минулих податкових періодів виправляють уточнюючим розрахунком (п. 50.1 ПКУ)",
                    fmt_uah(entered),
                    fmt_uah(planned),
                    fmt_uah((planned - entered).abs())
                ),
                Some(_) => continue,
            };
            out.notice(Notice::on(
                AssetsNotice::OpeningTaxAccumulatedGap,
                FieldError::new(path(i, f.tax_accumulated.name()), row_msg(i, &message)),
            ));
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let f = OpeningLine::F;
        let mut set = MovementSet::new();
        for (i, row) in doc.table(OpeningTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, row.asset)?;
            let usage = state::usage(ctx, &org, card.id, ctx.at())?;
            if usage.in_use {
                return Err(row_error(
                    i,
                    f.asset.name(),
                    format!("{} уже обліковується в експлуатації", card.title()),
                ));
            }
            if usage.held_for_sale.is_some() {
                return Err(row_error(
                    i,
                    f.asset.name(),
                    format!("{} обліковується як утримуваний для продажу", card.title()),
                ));
            }
            let commissioned_on = row.commissioned_on;
            let (cost, accumulated, tax_cost) = (row.cost, row.accumulated, row.tax_cost());
            // If the field is empty, takes the accounting one or the planned one by the tax
            // estimates; with 0,00 the first closing would catch up the tax depreciation of every
            // month before the balances.
            let tax_accumulated = match row.tax_accumulated {
                Some(v) => v,
                None => default_tax_accumulated(
                    &card,
                    commissioned_on,
                    doc.date,
                    (cost, accumulated),
                    tax_cost,
                    AssetsPolicy::for_org(ctx, &org, doc.date)?.year_basis,
                ),
            };
            // The tax group was decided by the threshold in force at commissioning.
            if let Some(problem) = tax_group_cost_problem(ctx, &card, tax_cost, commissioned_on)? {
                return Err(row_error(
                    i,
                    f.asset.name(),
                    format!(
                        "{}: на дату введення в експлуатацію {} {problem}. Змініть податкову групу в картці",
                        card.title(),
                        kernel::format_date_ua(commissioned_on)
                    ),
                ));
            }
            // Checks the minimum tax useful life of the group in force on the commissioning date
            // (ПКУ пп. 138.3.3, п. 138.3.4).
            if let Some(problem) = tax_term_problem(ctx, &card, commissioned_on)? {
                return Err(row_error(
                    i,
                    f.asset.name(),
                    term_error(&card, &problem, commissioned_on),
                ));
            }
            // The tax residual value is the accounting one (ПКУ пп. 138.3.1): the card fills it, a
            // card written before the rule may keep another.
            if let Some(problem) = residual_problem(&card) {
                return Err(row_error(
                    i,
                    f.asset.name(),
                    residual_error(&card, &problem),
                ));
            }
            // A fixed asset serves more than one year (НП(С)БО 7 п. 4): the card refuses such a
            // term, a card written before the rule may keep it.
            if card.history.is_empty()
                && is_short_life(card.account.code(), i64::from(card.life.get()))
            {
                return Err(row_error(
                    i,
                    f.asset.name(),
                    format!(
                        "{}: строк корисного використання {} міс. не перевищує року — це не основний засіб (НП(С)БО 7 п. 4, пп. 14.1.138 ПКУ), а малоцінний та швидкозношуваний предмет (рахунок 22). Змініть строк у картці",
                        card.title(),
                        card.life
                    ),
                ));
            }
            set.entry(
                GlEntry::between(card.account.clone(), acc::OPENING_BALANCES.account(), cost)
                    .dr_subs([card.id])
                    .content(format!(
                        "Введення залишків: первісна вартість {}",
                        card.title()
                    )),
            );
            set.entry(
                GlEntry::between(
                    acc::OPENING_BALANCES.account(),
                    card.class.depreciation_account.account(),
                    accumulated,
                )
                .cr_subs([card.id])
                .content(format!("Введення залишків: знос {}", card.title())),
            );
            set.movement(InUseAttrs::receipt(card.id, commissioned_on));
            let output = row.output;
            if !output.is_zero() {
                if card.method != Method::Production {
                    return Err(row_error(
                        i,
                        f.output.name(),
                        format!(
                            "виробіток вводиться лише для виробничого методу, а для {} застосовується «{}»",
                            card.title(),
                            card.method.label()
                        ),
                    ));
                }
                set.movement(
                    OutputRecord {
                        asset: card.id,
                        qty: output,
                    }
                    .receipt(),
                );
            }
            set.movement(
                TaxRecord {
                    asset: card.id,
                    operation: TaxOp::Opening,
                    cost: tax_cost,
                    amount: tax_accumulated,
                    book: BookCost::ZERO,
                }
                .receipt(),
            );
        }
        Ok(set)
    }
}

/// The invariants of «Введення залишків необоротних активів» (`engine::typed::DocInvariants`): the
/// rows of assets, the balances within the cost, the commissioning not after the document date.
impl DocInvariants for AssetOpening {
    type Reading = DocDraft<AssetOpening>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let lines = &doc.tables.assets;
        check_rows(lines.iter().map(|l| l.asset), errors);
        let f = OpeningLine::F;
        for (i, row) in lines.iter().enumerate() {
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let cost = row.cost.unwrap_or(Amount::ZERO);
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let accumulated = row.accumulated.unwrap_or(Amount::ZERO);
            // saturate: a blank tax cost is the initial cost (the field's hint)
            let tax_cost = row.tax_cost.unwrap_or(cost);
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let tax_accumulated = row.tax_accumulated.unwrap_or(Amount::ZERO);
            let mut err = |field: &str, msg: &str| {
                errors.push(FieldError::new(path(i, field), row_msg(i, msg)));
            };
            if !cost.is_positive() {
                err(f.cost.name(), "первісна вартість має бути більшою за нуль");
            }
            if accumulated.is_negative() || accumulated > cost {
                err(
                    f.accumulated.name(),
                    "знос не може бути від'ємним або більшим за первісну вартість",
                );
            }
            if tax_cost.is_negative() {
                err(
                    f.tax_cost.name(),
                    "податкова вартість не може бути від'ємною",
                );
            }
            if tax_accumulated.is_negative() || tax_accumulated > tax_cost {
                err(
                    f.tax_accumulated.name(),
                    "податкова амортизація не може бути від'ємною або більшою за податкову вартість",
                );
            }
            if row.output.is_some_and(|v| v.is_negative()) {
                err(f.output.name(), "виробіток не може бути від'ємним");
            }
            if row.prior_writedowns.is_some_and(|v| v.is_negative()) {
                err(
                    f.prior_writedowns.name(),
                    "уцінки у витратах, не покриті дооцінками, не можуть бути від'ємними",
                );
            }
            if row.prior_impairment.is_some_and(|v| v.is_negative()) {
                err(
                    f.prior_impairment.name(),
                    "невідновлені втрати від зменшення корисності не можуть бути від'ємними",
                );
            }
            if row.commissioned_on.is_some_and(|d| d > doc.doc.date) {
                err(
                    f.commissioned_on.name(),
                    "дата введення в експлуатацію не може бути пізнішою за дату документа",
                );
            }
        }
        Ok(())
    }
}

/// A base document («на підставі») that supplies the assets of the opening balances.
impl AssetSource for AssetOpening {
    fn row_assets(basis: &DocDraft<Self>) -> Vec<Option<Ref<FixedAsset>>> {
        basis.tables.assets.iter().map(|l| l.asset).collect()
    }
}
