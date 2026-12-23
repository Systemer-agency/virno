//! The rules of the card `fixed_asset`: the structure of the data ([`check_data`]: accounts,
//! methods, useful lives, residual values, the tax group and the terms of ПКУ пп. 138.3.3,
//! п. 138.3.4), the minimum useful life of the tax group in force on the date of commissioning (the
//! legal norms `assets.tax_min_term_<group>`, [`min_term_shortfall`]), a change of the estimates
//! after depreciation (П(С)БО 7 п. 24) and the account that is fixed once the asset is in use.

use engine::assets::FixedAssetData;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{DocFields, FieldSet, Ref, TypedRow};

use super::estimate_history;
use super::{AssetCard, DepreciationAccountField, DepreciationFields};
use crate::domain::method::Method;
use crate::domain::term::Months;
use crate::model::groups::{self, ALLOWED_ACCOUNTS_TEXT, EXPENSE_ACCOUNTS, GroupKind, TaxGroup};
use crate::model::norms;
use crate::queries::state;

/// Maximum useful life accepted (100 years).
const MAX_LIFE_MONTHS: i64 = 1200;

/// The rules of the depreciation (after the unique inventory number of the core card).
pub(crate) fn validate(ctx: &dyn engine::BoundedReads, item: &CatalogItem) -> Result<()> {
    let mut errors = check_data(&item.data);
    // The minimum in force on the date of commissioning of an asset put into use; a card not in use
    // yet is checked on today and again by the commissioning.
    let commissioned_on = match item.org {
        Some(org) => {
            state::usage(ctx, &org, Ref::new(item.id), state::far_future())?.commissioned_on
        }
        None => None,
    };
    let on = commissioned_on.unwrap_or_else(|| ctx.app().today());
    errors.extend(free_term_errors(&item.data, || FreeTerm::on(ctx, on))?);
    let (core, dep) = (FixedAssetData::F, DepreciationFields::F);
    // НП(С)БО 7 п. 26, 27: the other non-current tangible assets (113–117) may use only the
    // straight-line or the production method. This is a rule for the card being saved, not part of
    // `check_data`: a card written before still parses, so its depreciation and reposting go on,
    // and the closing step `assets.depreciation` warns about it (`closing::depreciation::period`).
    // saturate(input): `validate` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    if let Some(method) = DepreciationFields::read_draft(&item.data).value.method
        && let Some(problem) = groups::method_problem(&account_of(&item.data)?, method)
    {
        errors.push(FieldError::new(data_path(dep.method.name()), problem));
    }
    // НП(С)БО 7 п. 4, пп. 14.1.138 ПКУ: a fixed asset serves more than one year. This applies to
    // the original estimate of a card (a new card, or a useful life entered anew before any
    // depreciation). A revision after depreciation (a row of the history) and a card written before
    // the rule with the same term only get a warning (`short_life_note`).
    if let Some(life) = short_life(&item.data)? {
        let stored = ctx
            .catalog_item_opt(&item.id)?
            .filter(|s| s.catalog_type == item.catalog_type)
            // saturate(input): `validate` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .and_then(|s| DepreciationFields::read_draft(&s.data).value.useful_life);
        let revised = !crate::domain::estimates::parse_history(&item.data)?.is_empty();
        if !revised && stored != Some(life) {
            errors.push(FieldError::new(
                data_path(dep.useful_life.name()),
                format!(
                    "Строк корисного використання основного засобу має бути більшим за один рік — щонайменше 13 міс.; вказано {life} міс. (НП(С)БО 7 п. 4, пп. 14.1.138 ПКУ). Предмет, що служитиме рік або менше, — малоцінний та швидкозношуваний, його обліковують на рахунку 22 (НП(С)БО 9 п. 6)"
                ),
            ));
        }
    }
    if errors.is_empty() {
        errors.extend(estimate_history::check_change(ctx, item)?);
        let card = AssetCard::parse(item)?;
        // ПКУ пп. 138.3.1 абз. 1: the production method in tax accounting is allowed for a
        // depreciation that starts after the switch `assets.tax_production_method`. The
        // depreciation starts on the day after the commissioning (НП(С)БО 7 п. 29 абз. 3); a card
        // not in use yet is checked against today, and again by the commissioning.
        if card.tax_method == Method::Production && !card.tax_one_off() {
            let start = commissioned_on.map_or_else(|| ctx.app().today(), norms::production_start);
            if let Some(problem) = norms::tax_production_problem(ctx, start)? {
                errors.push(FieldError::new(
                    data_path(dep.tax_method.name()),
                    format!(
                        "{}: оберіть інший податковий метод амортизації",
                        upper_first(&problem)
                    ),
                ));
            }
        }
        if let Some(problem) = residual_problem(&card) {
            errors.push(FieldError::new(
                data_path(dep.tax_residual_value.name()),
                format!(
                    "{}. Залиште поле порожнім — програма заповнить його",
                    problem.text(&card)
                ),
            ));
        }
        if let Some(problem) = tax_term_problem(ctx, &card, on)? {
            errors.push(FieldError::new(
                data_path(dep.tax_useful_life.name()),
                format!(
                    "{}{}{}",
                    problem.text(&card),
                    special_conditions_note(ctx, item.org.as_ref(), ctx.app().today())?,
                    problem.card_tail()
                ),
            ));
        }
    }
    if let (Some(stored), Some(org)) = (ctx.catalog_item_opt(&item.id)?, item.org) {
        let old_account = account_of(&stored.data)?;
        if old_account != account_of(&item.data)?
            && state::ever_in_use(ctx, &org, Ref::new(item.id))?
        {
            errors.push(FieldError::new(
                data_path(core.account.name()),
                format!(
                    "Не можна змінити рахунок обліку {old_account}: актив уже введено в експлуатацію. Оформіть вибуття і нове надходження"
                ),
            ));
        }
    }
    Error::check(errors)
}

/// The minimum useful life (years) of a tax group on a date, from the legal norms.
///
/// An asset put into use before the lower bound of the accounting (01.01.2011; for example, the
/// opening balances of an asset of 2008) takes the minimum in force on that bound: «Строк корисного
/// використання об'єктів основних засобів … для нарахування амортизації з дати набрання чинності
/// розділом III цього Кодексу визначається платником податку самостійно з урахуванням дати введення
/// їх в експлуатацію, але не менше мінімально допустимих строків корисного використання, визначених
/// пунктом 145.1 статті 145 цього Кодексу» (п. 6 підрозд. 4 розд. XX ПКУ, чинний з 01.01.2011).
/// That is a rule of the law, not «the first version for a date without one»: the code holds no
/// term, only the bound of the accounting. The family stays «не задано»: the versions start on the
/// bound itself (the table of п. 145.1 of 01.01.2011, with the same terms as пп. 138.3.3 from
/// 2015), so a date without a version is a hole in the data, the error «Норму … не задано».
pub fn min_term_years(
    ctx: &dyn engine::BoundedReads,
    group: &TaxGroup,
    on: Date,
) -> Result<Option<u32>> {
    if !group.has_min_term {
        // The Code sets no minimum for the group (ПКУ п. 138.3.4, groups 1, 2, 3, 6; group 13): a
        // parameter left in an older database does not apply.
        return Ok(None);
    }
    let member = groups::min_term_member(group.code);
    Ok(Some(groups::MIN_TERM.on(
        ctx,
        &member,
        min_term_on(ctx, on)?,
    )?))
}

/// The minimum (years) of a group that has one, as the data give it on the date of [`min_term_on`].
/// `None` means there is no version (a hole in the data, which the rule
/// `assets.tax_min_useful_life` names).
pub fn min_term_version(ctx: &dyn PostingReads, group: &TaxGroup, on: Date) -> Result<Option<u32>> {
    let member = groups::min_term_member(group.code);
    Ok(groups::MIN_TERM
        .version(ctx, &member, min_term_on(ctx, on)?)?
        .map(|(years, _)| years))
}

/// The date on which the minimum term of an asset put into use on `on` is read: that date, or the
/// lower bound of the accounting for an earlier one (п. 6 підрозд. 4 розд. XX ПКУ, see
/// [`min_term_years`]).
pub fn min_term_on(ctx: &dyn engine::BoundedReads, on: Date) -> Result<Date> {
    // The bound is a norm of the core with its date (`accounting_floor`).
    Ok(on.max(engine::accounting::tax_profile::AccountingFloors::load(ctx)?.general))
}

/// The minimum useful life (years) of the tax group of a card in force on `on` — the date the asset
/// is put into use — when the tax useful life of the card is shorter (ПКУ пп. 138.3.3, п. 138.3.4).
/// The minimum chosen at commissioning is not revised by a later change of the minimum: the law has
/// no retroactive effect (Конституція ст. 58) **(unverified)**. A group depreciated at once
/// (10, 11) has no minimum.
///
/// The minimum holds whatever the regime of the profit tax, for a resident of Дія Сіті on the
/// special conditions too: on those conditions no tax depreciation is computed (пп. 137.10.1 ПКУ),
/// but from the first day of the general ones — the loss of the status (пп. 137.10.8) or the
/// refusal (пп. 141.10.4), any quarter — it is, for the assets put into use on the special
/// conditions too, by a term not shorter than the minimum counted from the date of commissioning
/// (пп. 138.3.3 has no exception; пп. 14.1.138). The term of the card is the term of that
/// depreciation, so it is lawful at once and cannot be shortened later; an exemption for the
/// special conditions would let it fall below the minimum by an edit after the commissioning and
/// understate the profit tax after the return.
pub fn min_term_shortfall(
    ctx: &dyn engine::BoundedReads,
    card: &AssetCard,
    on: Date,
) -> Result<Option<u32>> {
    if card.tax_one_off() {
        return Ok(None);
    }
    if min_term_exempt(ctx, card, on)? {
        return Ok(None);
    }
    Ok(min_term_years(ctx, card.tax_group, on)?
        .filter(|years| card.tax_life < Months::of_years(*years)))
}

/// Whether the minimum terms do not apply to the tax depreciation of a card put into use on `on`.
/// Either the organization does not depreciate by ст. 138 ПКУ ([`by_article_138`]: a ФОП), or
/// пп. 138.3.3 абз. 1 (Закон № 466-IX) applies: «(крім випадку застосування виробничого методу
/// нарахування амортизації)». That exception uses the same switch as the method itself, read on the
/// same day: the day the depreciation starts, after the commissioning.
pub fn min_term_exempt(ctx: &dyn engine::BoundedReads, card: &AssetCard, on: Date) -> Result<bool> {
    if let Some(org) = card.org
        && !by_article_138(ctx, &org, on)?
    {
        return Ok(true);
    }
    Ok(card.tax_method == Method::Production
        && norms::tax_production_allowed(ctx, norms::production_start(on))?)
}

/// Whether the tax depreciation of the organization is the one of ст. 138 ПКУ (the tax groups and
/// the minimum terms of пп. 138.3.3): a legal entity that pays the profit tax, or becomes a payer
/// on returning to the general system (from the single tax or the special conditions of Дія Сіті).
/// A ФОП depreciates by пп. 177.4.6–177.4.9 ПКУ (at his own wish, the straight-line method, the
/// minimum terms of the table of пп. 177.4.9: machines and equipment 5 years, but computers and
/// furniture 5, not 2 and 4 of пп. 138.3.3), and only on the general system. The program keeps no
/// such depreciation, so the minimum of ст. 138 binds no card of a ФОП (the tax fields of a ФОП are
/// optional; the depreciation of a ФОП on the general system is not kept).
pub fn by_article_138(ctx: &dyn engine::BoundedReads, org: &Id, on: Date) -> Result<bool> {
    Ok(!ctx.tax_profile(org, on)?.is_fop())
}

/// The explanation added to the error of the minimum term while the organization pays no profit tax
/// on the financial result (on the special conditions of Дія Сіті or on the single tax, п. 297.1
/// ПКУ): why a term that does not change the tax now still has to be lawful.
pub fn special_conditions_note(
    ctx: &dyn engine::BoundedReads,
    org: Option<&Id>,
    on: Date,
) -> Result<&'static str> {
    Ok(match org {
        Some(org) if ctx.tax_regime(org, on)?.special_conditions() => {
            ". На особливих умовах Дія Сіті податкових різниць немає, але з першого дня загальних умов (втрата статусу, відмова) податкова амортизація рахується за цим строком від дати введення в експлуатацію, тож він не може бути меншим за мінімальний"
        }
        Some(org) if single_tax(ctx, org, on)? => SINGLE_TAX_NOTE,
        _ => "",
    })
}

/// Why the tax useful life of a single tax payer is the minimum of the group (as on the special
/// conditions of Дія Сіті): there is no profit tax now, but from the first day of the general
/// system the depreciation goes by this term.
const SINGLE_TAX_NOTE: &str = ". Платник єдиного податку не сплачує податку на прибуток (п. 297.1 ПКУ), але в разі переходу на загальну систему податкова амортизація рахуватиметься за цим строком від дати введення в експлуатацію, тож він не може бути меншим за мінімальний";

/// Whether the organization is a legal entity on the simplified system (a group of the single tax)
/// on `on`: it pays no profit tax (пп. 1 п. 297.1 ПКУ), and its tax depreciation is that of ст. 138
/// from the return to the general system. A ФОП on the single tax is not one ([`by_article_138`]).
fn single_tax(ctx: &dyn engine::BoundedReads, org: &Id, on: Date) -> Result<bool> {
    let p = ctx.tax_profile(org, on)?;
    Ok(!p.is_fop() && !p.tax_system.is_general())
}

/// The organization of the card as held in its data: the field `org` of a catalog kept by
/// organization (the save copies it into the item's own `org`).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct CardOrg {
    #[field(label = "Організація")]
    org: Option<Ref<Organization>>,
}

/// The organization of a card: its `org`, else `data.org` of a new card not stored yet (the fill of
/// `catalog.save` runs before the item gets its `org`). A `data.org` that is not an id is an error,
/// not «no organization».
fn item_org(item: &CatalogItem) -> Result<Option<Id>> {
    match item.org {
        Some(org) => Ok(Some(org)),
        None => Ok(item.data.read(CardOrg::F.org)?.map(|o| o.id())),
    }
}

/// The date on which the minimum term of a card is read: the date of commissioning of an asset put
/// into use, or today for a card not in use yet (the same as the rule of the card).
fn min_term_date(ctx: &dyn engine::BoundedReads, item: &CatalogItem) -> Result<Date> {
    let commissioned_on = match item_org(item)? {
        Some(org) => {
            state::usage(ctx, &org, Ref::new(item.id), state::far_future())?.commissioned_on
        }
        None => None,
    };
    Ok(commissioned_on.unwrap_or_else(|| ctx.app().today()))
}

/// The lawful tax useful life of a card being edited ([`lawful_tax_life`]) on the date of
/// commissioning of an asset put into use, or today for one not in use yet. `None` for a card that
/// does not parse yet (it has its own errors) or one whose term the Code leaves to the card.
pub fn lawful_term_of(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<LawfulTerm>> {
    let Ok(mut card) = AssetCard::parse(item) else {
        return Ok(None);
    };
    // A new card has no organization of its own yet; the field in its data names it, so from the
    // first save a card of a ФОП is not bound by the minimum of ст. 138 ([`min_term_exempt`]).
    card.org = item_org(item)?;
    lawful_tax_life(ctx, &card, min_term_date(ctx, item)?)
}

/// The tax useful life that the Code fixes for a fixed asset put into use on `on` (ПКУ пп. 138.3.3,
/// абзаци під таблицею: «У разі коли строки корисного використання … в бухгалтерському обліку менше
/// ніж мінімально допустимі строки амортизації, встановлені цим підпунктом, то для розрахунку
/// амортизації використовуються строки, встановлені цим підпунктом. У разі коли строки … в
/// бухгалтерському обліку дорівнюють або є більшими, ніж ті, що встановлені цим підпунктом, то для
/// розрахунку амортизації використовуються строки … встановлені в бухгалтерському обліку»): the
/// accounting useful life, but not less than the minimum of the group in force on the date of
/// commissioning ([`min_term_years`]). There is exactly one lawful term; a shorter one is lawful
/// only under п. 43-1 підрозд. 4 розд. XX, which the program does not implement (it is stricter
/// than the law, `engine/docs/help/09-assets.md`, «Обмеження»).
///
/// `None` if the subparagraph does not fix it: an intangible asset (п. 138.3.4 has its own rule:
/// the minimum and the title document, [`min_term_shortfall`], [`free_term_errors`]), a group
/// written off at once (10, 11) or without a minimum (1, 13), the production method exempt from the
/// minimum ([`min_term_exempt`]), or an asset written off at once in accounting (111, 112: the card
/// has no accounting useful life to compare with, so only the minimum applies).
pub fn lawful_tax_life(
    ctx: &dyn engine::BoundedReads,
    card: &AssetCard,
    on: Date,
) -> Result<Option<LawfulTerm>> {
    if card.tax_one_off()
        || card.accounting_one_off()
        || card.tax_group.kind != GroupKind::Tangible
        || min_term_exempt(ctx, card, on)?
    {
        return Ok(None);
    }
    Ok(
        min_term_years(ctx, card.tax_group, on)?.map(|years| LawfulTerm {
            months: card.life.max_of(Months::of_years(years)),
            min_years: years,
        }),
    )
}

/// The tax useful life of пп. 138.3.3 ПКУ ([`lawful_tax_life`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LawfulTerm {
    /// The term, months.
    pub months: Months,
    /// The minimum of the group on the date of commissioning, in years.
    pub min_years: u32,
}

impl LawfulTerm {
    /// The minimum of the group, in months.
    pub fn minimum(&self) -> Months {
        Months::of_years(self.min_years)
    }

    /// Why the term is what it is: «бухгалтерський строк 36 міс. не менший за мінімальний 2 р. (24
    /// міс.), тож для амортизації береться бухгалтерський».
    fn reason(&self, card: &AssetCard) -> String {
        let (than, which) = if card.life >= self.minimum() {
            ("не менший", "бухгалтерський")
        } else {
            ("менший", "мінімальний")
        };
        format!(
            "бухгалтерський строк {} міс. {than} за мінімальний {} р. ({} міс.), тож для амортизації береться {which}",
            card.life,
            self.min_years,
            self.minimum()
        )
    }
}

/// What is wrong with the tax useful life of a card put into use on `on`
/// ([`tax_term_problem`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermProblem {
    /// Shorter than the minimum of the group (years): the lawful term is the minimum, or the Code
    /// fixes only the minimum (intangible assets).
    BelowMinimum(u32),
    /// Not the term пп. 138.3.3 fixes ([`lawful_tax_life`]).
    NotLawful(LawfulTerm),
}

impl TermProblem {
    /// The message of the card: «Мінімальний строк амортизації для групи «…» — 2 р. (24 міс.);
    /// податковий строк 23 міс. менший (пп. 138.3.3 ПКУ)» or «Податковий строк для групи «…» —
    /// 36 міс., а не 24 міс.: бухгалтерський строк …».
    pub fn text(&self, card: &AssetCard) -> String {
        match self {
            TermProblem::BelowMinimum(years) => format!(
                "Мінімальний строк амортизації для групи «{}» — {}",
                card.tax_group.label,
                min_term_tail(card, *years)
            ),
            TermProblem::NotLawful(l) => format!(
                "Податковий строк для групи «{}» — {} міс., а не {} міс.: {} ({})",
                card.tax_group.label,
                l.months,
                card.tax_life,
                l.reason(card),
                groups::term_norm(card.tax_group)
            ),
        }
    }

    /// The text of a document that puts the asset into use on `on` (commissioning, opening
    /// balances) or of the closing that depreciates it, after «Назва: ».
    pub fn text_on(&self, card: &AssetCard, on: Date) -> String {
        match self {
            TermProblem::BelowMinimum(years) => format!(
                "мінімальний строк амортизації для групи «{}» на дату введення в експлуатацію {} — {}",
                card.tax_group.label,
                kernel::format_date_ua(on),
                min_term_tail(card, *years)
            ),
            TermProblem::NotLawful(l) => format!(
                "податковий строк для групи «{}» на дату введення в експлуатацію {} — {} міс., а не {} міс.: {} ({})",
                card.tax_group.label,
                kernel::format_date_ua(on),
                l.months,
                card.tax_life,
                l.reason(card),
                groups::term_norm(card.tax_group)
            ),
        }
    }

    /// What to do in the card: the program fills in the lawful term when the field is blank.
    fn card_tail(&self) -> &'static str {
        match self {
            TermProblem::BelowMinimum(_) => "",
            TermProblem::NotLawful(_) => {
                ". Залиште поле порожнім — програма заповнить його за нормою"
            }
        }
    }

    /// What to do in a document: correct the card.
    pub fn document_fix(&self) -> &'static str {
        match self {
            TermProblem::BelowMinimum(_) => "Змініть податковий строк у картці",
            TermProblem::NotLawful(_) => {
                "Відкрийте картку і запишіть її — податковий строк заповниться за нормою"
            }
        }
    }
}

/// The problem with the tax useful life of a card put into use on `on`: it is not the lawful one of
/// пп. 138.3.3 ([`lawful_tax_life`]; below the minimum when the minimum is the lawful one) or,
/// where the Code fixes only a minimum, it is shorter than that ([`min_term_shortfall`]).
pub fn tax_term_problem(
    ctx: &dyn engine::BoundedReads,
    card: &AssetCard,
    on: Date,
) -> Result<Option<TermProblem>> {
    if let Some(l) = lawful_tax_life(ctx, card, on)? {
        if card.tax_life == l.months {
            return Ok(None);
        }
        return Ok(Some(
            if card.tax_life < l.minimum() && l.months == l.minimum() {
                TermProblem::BelowMinimum(l.min_years)
            } else {
                TermProblem::NotLawful(l)
            },
        ));
    }
    Ok(min_term_shortfall(ctx, card, on)?.map(TermProblem::BelowMinimum))
}

/// The explanation of the tax useful life that a card of a payer of the single tax got from the
/// minimum of its group: the warning under the field while the term is the minimum and the
/// accounting one is shorter.
pub fn single_tax_term_note(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<String>> {
    let Some(org) = item_org(item)? else {
        return Ok(None);
    };
    let dep = DepreciationFields::read_draft(&item.data).strict()?;
    let (Some(tax_life), Some(life)) = (dep.tax_useful_life, dep.useful_life) else {
        return Ok(None);
    };
    // The note only explains a tax term longer than the accounting one; otherwise nothing is read.
    if life >= tax_life {
        return Ok(None);
    }
    let Some(group) = dep.tax_group.as_deref().and_then(groups::tax_group) else {
        return Ok(None);
    };
    let on = min_term_date(ctx, item)?;
    if !single_tax(ctx, &org, on)? {
        return Ok(None);
    }
    let Some(years) = min_term_years(ctx, group, on)? else {
        return Ok(None);
    };
    let min = i64::from(Months::of_years(years).get());
    if tax_life != min || life >= min {
        return Ok(None);
    }
    Ok(Some(format!(
        "Податковий строк — мінімальний для групи «{}»: {years} р. ({min} міс., {}), бухгалтерський строк {life} міс. менший. Платник єдиного податку не сплачує податку на прибуток (п. 297.1 ПКУ) і податкова амортизація не рахується, але в разі переходу на загальну систему вона рахуватиметься за цим строком",
        group.label,
        groups::term_norm(group)
    )))
}

/// The tail of the minimum term messages: «3 р. (36 міс.); податковий строк 24 міс. менший
/// (пп. 138.3.3 ПКУ)».
pub fn min_term_tail(card: &AssetCard, years: u32) -> String {
    format!(
        "{years} р. ({} міс.); податковий строк {} міс. менший ({})",
        Months::of_years(years),
        card.tax_life,
        groups::term_norm(card.tax_group)
    )
}

/// The error of a document that puts an asset into use on `on` with a tax useful life that is not
/// the lawful one (commissioning, opening balances).
pub fn term_error(card: &AssetCard, problem: &TermProblem, on: Date) -> String {
    format!(
        "{}: {}. {}",
        card.title(),
        problem.text_on(card, on),
        problem.document_fix()
    )
}

/// `text` with its first letter upper-case (a problem phrased to follow «Назва: »).
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The path of an error of a field of the card (`data.<field>`).
fn data_path(field: &str) -> String {
    format!("data.{field}")
}

/// The account of the card as stored (`""` if none; a damaged value is an error of the field).
fn account_of(data: &Row) -> Result<String> {
    Ok(data
        .read(FixedAssetData::F.account)?
        .map_or_else(String::new, |a| a.code().to_string()))
}

/// The warning for a card whose tax method differs from the accounting one (a provisional
/// decision): «Розрахунок амортизації … здійснюється відповідно до національних положень
/// (стандартів) бухгалтерського обліку» (ПКУ пп. 138.3.1). For now the program takes the accounting
/// method; another one is the accountant's decision and is saved with this warning. There is no
/// warning where the accounting method cannot be the tax one: the production method before the Code
/// allowed it (пп. 138.3.1 абз. 1 before 23.05.2020), or a card without monthly depreciation in one
/// of the records.
pub fn tax_method_note(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<String>> {
    let Ok(card) = AssetCard::parse(item) else {
        return Ok(None);
    };
    if card.accounting_one_off()
        || card.tax_one_off()
        || card.tax_group.kind == GroupKind::Land
        || card.tax_method == card.method
    {
        return Ok(None);
    }
    if card.method == Method::Production {
        let start = norms::production_start(min_term_date(ctx, item)?);
        if norms::tax_production_problem(ctx, start)?.is_some() {
            return Ok(None);
        }
    }
    Ok(Some(format!(
        "Податковий метод «{}» відрізняється від бухгалтерського «{}». Програма тимчасово (правило уточнюється) виходить з того, що податкова амортизація розраховується тим самим методом, що й бухгалтерська (пп. 138.3.1 ПКУ — «відповідно до національних положень (стандартів) бухгалтерського обліку»): інший метод — ваше рішення, з ризиком донарахування податку на прибуток під час перевірки",
        card.tax_method.label(),
        card.method.label()
    )))
}

/// The warning for an intangible asset without a term in its title document (groups 1, 2, 3, 6)
/// whose tax useful life is not the accounting one within the bounds of ПКУ п. 138.3.4 (2–10 years;
/// a provisional decision). Until further notice the program takes the accounting term within the
/// bounds; another term within them is the accountant's decision.
pub fn intangible_term_note(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<String>> {
    let dep = DepreciationFields::read_draft(&item.data).strict()?;
    let Some(group) = dep.tax_group.as_deref().and_then(groups::tax_group) else {
        return Ok(None);
    };
    if group.kind != GroupKind::Intangible
        || !groups::term_by_title_document(group)
        || dep.legal_term_months.is_some()
    {
        return Ok(None);
    }
    let (Some(life), Some(tax_life)) = (dep.useful_life, dep.tax_useful_life) else {
        return Ok(None);
    };
    let free = FreeTerm::on(ctx, min_term_date(ctx, item)?)?;
    let (min, max) = (i64::from(free.min_months), i64::from(free.max_months));
    // A term outside the bounds is the error of the card (`free_term_errors`).
    if !(min..=max).contains(&tax_life) || life <= 0 {
        return Ok(None);
    }
    let expected = life.clamp(min, max);
    if tax_life == expected {
        return Ok(None);
    }
    Ok(Some(format!(
        "Податковий строк {tax_life} міс. відрізняється від бухгалтерського {life} міс. (у межах {}): правовстановлюючий документ строку не встановлює. Програма тимчасово (правило уточнюється) бере бухгалтерський строк у межах п. 138.3.4 ПКУ — {expected} міс.; інший строк — ваше рішення, з ризиком донарахування податку на прибуток під час перевірки",
        free.range_text()
    )))
}

/// The longest useful life of an asset that is not yet a fixed asset, in months (one year):
/// «Основні засоби — матеріальні активи … очікуваний строк корисного використання (експлуатації)
/// яких більше одного року (або операційного циклу, якщо він довший за рік)» (НП(С)БО 7 п. 4; ПКУ
/// пп. 14.1.138 — «понад один рік»). The program does not know of an operating cycle longer than a
/// year, so the bound is the year (`engine/docs/help/09-assets.md`, «Обмеження»).
pub fn one_year_months() -> i64 {
    i64::from(Months::of_years(1).get())
}

/// The accounting useful life of a card if it is not more than one year ([`is_short_life`]). `None`
/// if it is longer, blank or not positive (the errors of [`check_data`]), or if the condition does
/// not apply to the account.
pub fn short_life(data: &Row) -> Result<Option<i64>> {
    let Some(account) = FixedAssetData::read_draft(data).strict()?.account else {
        return Ok(None);
    };
    let Some(life) = DepreciationFields::read_draft(data).strict()?.useful_life else {
        return Ok(None);
    };
    Ok(is_short_life(account.code(), life).then_some(life))
}

/// Whether a useful life of `life` months on the account `account` is not more than one year, for
/// an asset that the condition of НП(С)БО 7 п. 4 applies to: the fixed assets (102–109) and the
/// other non-current tangible assets (111–113, 115–117; Інструкція № 291, субрахунок 112:
/// «предмети, строк корисного використання яких більше одного року»; a library fund or a low-value
/// asset may have no term, as it is written off 100 % or 50/50 (п. 27), but a term that is entered
/// is judged). Not land and natural resources (101, 114: not depreciated, НП(С)БО 7 п. 22), and not
/// intangible assets (НП(С)БО 8 п. 4).
pub fn is_short_life(account: &str, life: i64) -> bool {
    let Some(class) = groups::asset_class(account) else {
        return false;
    };
    class.group_kind != GroupKind::Intangible
        && !groups::NOT_DEPRECIATED_ACCOUNTS
            .iter()
            .any(|a| account.starts_with(a))
        && (1..=one_year_months()).contains(&life)
}

/// The warning for a card whose useful life is not more than one year and that the card rule lets
/// through ([`short_life`]): a revision after depreciation (НП(С)БО 7 п. 25 sets no lower bound; a
/// provisional decision) or a card written before the rule.
pub fn short_life_note(item: &CatalogItem) -> Result<Option<String>> {
    let Some(life) = short_life(&item.data)? else {
        return Ok(None);
    };
    if crate::domain::estimates::parse_history(&item.data)?.is_empty() {
        // A card in the form that has not been saved yet gets the error of the save instead.
        if item.created_at.is_empty() {
            return Ok(None);
        }
        return Ok(Some(format!(
            "Строк корисного використання {life} міс. не перевищує року: за НП(С)БО 7 п. 4 такий об'єкт — не основний засіб, а малоцінний та швидкозношуваний предмет (рахунок 22, НП(С)БО 9 п. 6). Картку записано до цієї перевірки; новий строк до року вона не прийме"
        )));
    }
    Ok(Some(format!(
        "Новий строк корисного використання {life} міс. не перевищує року. Перегляд строку об'єкта, що вже амортизується, допустимий (НП(С)БО 7 п. 25); якщо ж строк помилково визначили під час зарахування на баланс, це виправлення помилки (НП(С)БО 6 п. 4)"
    )))
}

/// The tax residual value that the Code fixes for a card depreciated monthly in tax accounting: the
/// accounting one. ПКУ has no residual value of its own: «Розрахунок амортизації основних засобів
/// та нематеріальних активів здійснюється відповідно до національних положень (стандартів)
/// бухгалтерського обліку … з урахуванням обмежень, встановлених підпунктом 14.1.138 …, підпунктами
/// 138.3.2–138.3.4» (пп. 138.3.1 абз. 1). The limits are the cost, the minimum terms and the
/// revaluations, not the residual value; «Вартість, яка амортизується, — первісна або переоцінена
/// вартість необоротних активів за вирахуванням їх ліквідаційної вартості» (НП(С)БО 7 п. 4). The
/// amount is the same whatever the tax cost (a revaluation left out, the return from the special
/// conditions of Дія Сіті): a provisional decision.
///
/// A low-value asset written off at once in accounting (111, 112) with a tax group of a fixed asset
/// has no accounting residual value, so zero (a provisional decision). `None` if tax accounting
/// does not depreciate the card monthly (groups 10, 11: 100 % or 50/50; land).
pub fn lawful_tax_residual(card: &AssetCard) -> Option<Amount> {
    if card.tax_one_off() || card.tax_group.kind == GroupKind::Land {
        return None;
    }
    Some(if card.accounting_one_off() {
        Amount::ZERO
    } else {
        card.residual
    })
}

/// Whether the card fixes its tax residual value ([`lawful_tax_residual`]), which makes the field
/// read-only. `false` for a card that is not parsed yet (it has its own errors).
pub fn residual_fixed(item: &CatalogItem) -> bool {
    let Ok(card) = AssetCard::parse(item) else {
        return false;
    };
    lawful_tax_residual(&card).is_some()
}

/// The tax residual value of a card that is not the lawful one ([`lawful_tax_residual`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResidualProblem {
    /// The lawful value.
    pub lawful: Amount,
}

impl ResidualProblem {
    /// «Ліквідаційна вартість у податковому обліку — та сама, що в бухгалтерському: 12 000,00, а
    /// не 0,00 …».
    pub fn text(&self, card: &AssetCard) -> String {
        let (lawful, entered) = (
            kernel::format_amount_ua(self.lawful),
            kernel::format_amount_ua(card.tax_residual),
        );
        if card.accounting_one_off() {
            return format!(
                "Ліквідаційна вартість у податковому обліку — {lawful}, а не {entered}: малоцінний об'єкт (рахунок {}) у бухгалтерському обліку списується без ліквідаційної вартості, а окремої податкової ліквідаційної вартості Податковий кодекс не встановлює (пп. 138.3.1 ПКУ)",
                card.account.code()
            );
        }
        format!(
            "Ліквідаційна вартість у податковому обліку — та сама, що в бухгалтерському: {lawful}, а не {entered}. Окремої податкової ліквідаційної вартості Податковий кодекс не встановлює: амортизацію розраховують за НП(С)БО (пп. 138.3.1 ПКУ, НП(С)БО 7 п. 4)"
        )
    }

    /// The text for a document or the closing, following «Назва: ».
    pub fn text_on(&self, card: &AssetCard) -> String {
        format!(
            "ліквідаційна вартість у податковому обліку {} не дорівнює бухгалтерській {} (пп. 138.3.1 ПКУ, НП(С)БО 7 п. 4)",
            kernel::format_amount_ua(card.tax_residual),
            kernel::format_amount_ua(self.lawful)
        )
    }
}

/// The problem of the tax residual value of a card: not the lawful one ([`lawful_tax_residual`]).
pub fn residual_problem(card: &AssetCard) -> Option<ResidualProblem> {
    let lawful = lawful_tax_residual(card)?;
    (card.tax_residual != lawful).then_some(ResidualProblem { lawful })
}

/// The error of a document that puts an asset into use with a tax residual value that is not the
/// lawful one (commissioning, opening balances).
pub fn residual_error(card: &AssetCard, problem: &ResidualProblem) -> String {
    format!(
        "{}: {}. Відкрийте картку і запишіть її — податкова ліквідаційна вартість заповниться за бухгалтерською",
        card.title(),
        problem.text_on(card)
    )
}

/// The tax useful life, in months, of an intangible asset without a term in its title document (ПКУ
/// п. 138.3.4: «не може становити менше двох та більше 10 років»; the same in пп. 145.1.1 in 2014;
/// in 2011–2013 «такий строк становить 10 років», 120 / 120): the norms
/// `assets.intangible_free_term_min_months` / `…_max_months` on the date of commissioning, with the
/// article of the version for the messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeTerm {
    pub min_months: u32,
    pub max_months: u32,
    /// The article of the version of the upper bound («п. 138.3.4 ПКУ», «пп. 145.1.1 ПКУ»).
    pub article: String,
}

impl FreeTerm {
    /// The bounds in force on `on`. For an asset put into use before the lower bound of the
    /// accounting, those in force on that bound (п. 6 підрозд. 4 розд. XX ПКУ, [`min_term_on`]).
    pub fn on(ctx: &dyn engine::BoundedReads, on: Date) -> Result<FreeTerm> {
        let at = min_term_on(ctx, on)?;
        let min_months = groups::INTANGIBLE_FREE_TERM_MIN_MONTHS.on(ctx, at)?;
        let max = groups::INTANGIBLE_FREE_TERM_MAX_MONTHS;
        let (max_months, legal_ref) = match max.version(ctx, at)? {
            Some((months, version)) => (months, version.legal_ref),
            // Gives the same error as reading a date without a version.
            None => (max.on(ctx, at)?, String::new()),
        };
        Ok(FreeTerm {
            min_months,
            max_months,
            article: article_of(&legal_ref),
        })
    }

    /// «не менше 2 і не більше 10 років (24–120 міс., п. 138.3.4 ПКУ)»; for a term the norm fixes
    /// (2011–2013), «10 років (120 міс., пп. 145.1.1 ПКУ)».
    fn range_text(&self) -> String {
        let (min, max) = (self.min_months, self.max_months);
        let bounds = if min == max {
            years_text(max)
        } else if min.is_multiple_of(12) && max.is_multiple_of(12) {
            format!("не менше {} і не більше {} років", min / 12, max / 12)
        } else {
            format!("не менше {min} і не більше {max} міс.")
        };
        let months = if min == max {
            format!("{max} міс.")
        } else {
            format!("{min}–{max} міс.")
        };
        format!("{bounds} ({months}, {})", self.article)
    }
}

/// The reference to an article of a norm as the messages write it («ПКУ п. 138.3.4: …» →
/// «п. 138.3.4 ПКУ», «ПКУ пп. 145.1.1, останній абзац …» → «пп. 145.1.1 ПКУ»): the text before its
/// first comma, colon or quotation mark. When the version names no article (a version added by the
/// accountant), it is the article of the Code for the bounds.
fn article_of(legal_ref: &str) -> String {
    let head: String = legal_ref
        .chars()
        .take_while(|c| !matches!(c, ',' | ':' | '«' | '('))
        .collect();
    let head = head.trim();
    match head.strip_prefix("ПКУ ") {
        Some(article) => format!("{} ПКУ", article.trim()),
        None if head.is_empty() => "п. 138.3.4 ПКУ".to_string(),
        None => head.to_string(),
    }
}

/// Months as years when whole («10 років»), otherwise months.
fn years_text(months: u32) -> String {
    if months.is_multiple_of(12) {
        format!("{} років", months / 12)
    } else {
        format!("{months} міс.")
    }
}

/// Checks the tax useful life of an intangible asset against its title document or the bounds
/// `free` (ПКУ п. 138.3.4), with paths `data.<field>`; a rule of the card being saved. The bounds
/// are read only for an intangible asset (a tangible one of 2013 needs no norm of 2015).
pub fn free_term_errors(
    data: &Row,
    free: impl FnOnce() -> Result<FreeTerm>,
) -> Result<Vec<FieldError>> {
    let mut errors = Vec::new();
    let f = DepreciationFields::F;
    // saturate(input): `free_term_errors` reads a form, a card or a draft before it is saved; the
    // generic check on save reports a malformed field
    let core = FixedAssetData::read_draft(data).value;
    // saturate(input): `free_term_errors` reads a form, a card or a draft before it is saved; the
    // generic check on save reports a malformed field
    let dep = DepreciationFields::read_draft(data).value;
    let mut err = |field: &str, msg: String| {
        errors.push(FieldError::new(data_path(field), msg));
    };
    let one_off = core
        .account
        .as_ref()
        .and_then(|a| groups::asset_class(a.code()))
        .is_some_and(|c| c.one_off);
    let group = dep.tax_group.as_deref().and_then(groups::tax_group);
    if !group.is_some_and(|g| g.kind == GroupKind::Intangible) {
        return Ok(errors);
    }
    let free = free()?;
    let tax_life = dep
        .tax_useful_life
        .or(if one_off { None } else { dep.useful_life });
    let legal_term = dep.legal_term_months;
    // ПКУ п. 138.3.4: intangible groups 1, 2, 3, 6 follow the title document; otherwise the term is
    // not less than 2 and not more than 10 years.
    if let (Some(g), Some(l)) = (group, tax_life)
        && g.kind == GroupKind::Intangible
        && !groups::term_by_title_document(g)
        && l > 0
        && legal_term.is_none()
        && l > i64::from(free.max_months)
    {
        // Groups 4, 5: the minimum of the group applies. Without a term in the title document, the
        // term is also not more than 10 years (the same paragraph).
        err(
            f.tax_useful_life.name(),
            format!(
                "Для «{}» без строку в правовстановлюючому документі податковий строк — не більше {} ({} міс., {}); вказано {l} міс.",
                g.label,
                years_text(free.max_months),
                free.max_months,
                free.article
            ),
        );
    }
    if let (Some(g), Some(l)) = (group, tax_life)
        && groups::term_by_title_document(g)
        && l > 0
    {
        match legal_term {
            Some(term) if term <= 0 => err(
                f.legal_term_months.name(),
                "Строк дії права має бути більшим за нуль".to_string(),
            ),
            Some(term) if l > term => err(
                f.tax_useful_life.name(),
                format!(
                    "Податковий строк {l} міс. перевищує строк дії права за правовстановлюючим документом {term} міс. (п. 138.3.4 ПКУ)"
                ),
            ),
            Some(_) => {}
            None => {
                let range = free.min_months..=free.max_months;
                if !u32::try_from(l).is_ok_and(|l| range.contains(&l)) {
                    err(
                        f.tax_useful_life.name(),
                        format!(
                            "Для «{}» без строку в правовстановлюючому документі податковий строк — {}; вказано {l} міс.",
                            g.label,
                            free.range_text()
                        ),
                    );
                }
            }
        }
    }
    Ok(errors)
}

/// Structural validation of the card data (paths `data.<field>`), read as a draft: a malformed
/// value counts as blank, since the generic check reports it.
pub fn check_data(data: &Row) -> Vec<FieldError> {
    let mut errors = Vec::new();
    let (core_f, f) = (FixedAssetData::F, DepreciationFields::F);
    // saturate(input): `check_data` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let core = FixedAssetData::read_draft(data).value;
    // saturate(input): `check_data` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let dep = DepreciationFields::read_draft(data).value;
    let mut err = |field: &str, msg: String| {
        errors.push(FieldError::new(data_path(field), msg));
    };
    // saturate: a draft card with a blank account shows no account in the text
    let account = core.account.as_ref().map_or("", |a| a.code()).to_string();
    let class = groups::asset_class(&account);
    if class.is_none() {
        err(
            core_f.account.name(),
            format!(
                "Рахунок {account} не призначений для обліку необоротних активів. Допустимі рахунки: {ALLOWED_ACCOUNTS_TEXT}"
            ),
        );
    }
    // saturate: a draft card with a blank account shows no account in the text
    let expense = core.expense.as_ref().map_or("", |a| a.account.code());
    if !EXPENSE_ACCOUNTS.contains(&expense) {
        err(
            &format!("{}.account", core_f.expense.name()),
            format!(
                "Рахунок витрат на амортизацію має бути одним із: {}",
                EXPENSE_ACCOUNTS.join(", ")
            ),
        );
    }
    // The account of capital investments that a fixed asset chooses (151 or 152).
    if class.is_some()
        && let Some(chosen) = DepreciationAccountField::read_draft(data)
            // saturate(input): `check_data` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .capital_account
        && let Some(problem) = groups::capital_account_problem(&account, chosen.code())
    {
        err(DepreciationAccountField::F.capital_account.name(), problem);
    }
    // Land is not depreciated in either record (НП(С)БО 7 п. 22; ПКУ пп. 14.1.138): its card has no
    // method and no useful life. The tax group is checked below.
    let land = groups::is_land(&account);
    let method = dep.method;
    if method.is_none() && !land {
        err(f.method.name(), "Оберіть метод амортизації".to_string());
    }
    let one_off = class.is_some_and(|c| c.one_off);
    // saturate: the field's own check reports a blank group
    let group_code = dep.tax_group.clone().unwrap_or_default();
    let group = groups::tax_group(&group_code);
    let tax_one_off = group.is_some_and(|g| g.kind == GroupKind::OneOff);
    let residual = dep.residual_value;
    let tax_residual = dep
        .tax_residual_value
        .or(if one_off { None } else { residual });
    let life = dep.useful_life;
    if one_off {
        if residual.is_some_and(|r| !r.is_zero()) {
            err(
                f.residual_value.name(),
                "Для МНМА і бібліотечних фондів ліквідаційна вартість не застосовується (амортизація 100 % або 50/50)".to_string(),
            );
        }
    } else if !land {
        check_life(&mut err, f.useful_life.name(), life, method, "");
        if residual.is_some_and(Amount::is_negative) {
            err(
                f.residual_value.name(),
                "Ліквідаційна вартість не може бути від'ємною".to_string(),
            );
        }
        if method == Some(Method::ReducingBalance) && !residual.is_some_and(Amount::is_positive) {
            err(
                f.residual_value.name(),
                "Для методу зменшення залишкової вартості ліквідаційна вартість має бути більшою за нуль".to_string(),
            );
        }
        if method == Some(Method::Production) && !dep.expected_output.is_some_and(Qty::is_positive)
        {
            err(
                f.expected_output.name(),
                "Для виробничого методу вкажіть очікуваний обсяг продукції (робіт) більше нуля"
                    .to_string(),
            );
        }
    }
    // Tax part: monthly depreciation unless the tax group is 10 or 11 (100 % or 50/50,
    // ПКУ пп. 138.3.3); independent of the accounting class.
    if !tax_one_off && !land {
        // A low-value asset in accounting has no accounting method for the tax to follow: the
        // straight-line method by default (set by `before_save`).
        let tax_method = dep.tax_method.or(if one_off {
            Some(Method::StraightLine)
        } else {
            method
        });
        // The production method in the tax accounting is a rule of a date (ПКУ пп. 138.3.1 абз. 1,
        // the switch `assets.tax_production_method`): `validate` checks it, not the structure.
        let tax_life = dep.tax_useful_life.or(if one_off { None } else { life });
        // A blank tax term follows the accounting one. While that is missing too, the error of
        // «Строк корисного використання» reports it once.
        if tax_life.is_some() || one_off {
            check_life(
                &mut err,
                f.tax_useful_life.name(),
                tax_life,
                tax_method,
                " (податковий облік)",
            );
        }
        if tax_residual.is_some_and(Amount::is_negative) {
            err(
                f.tax_residual_value.name(),
                "Ліквідаційна вартість не може бути від'ємною".to_string(),
            );
        }
        // The tax residual value is the accounting one, so a method that needs a positive one is
        // rejected on the tax method field, unless the accounting method already reports it.
        if tax_method == Some(Method::ReducingBalance)
            && !tax_residual.is_some_and(Amount::is_positive)
            && !(method == Some(Method::ReducingBalance) && !one_off)
        {
            err(
                f.tax_method.name(),
                "Для методу зменшення залишкової вартості потрібна ліквідаційна вартість, більша за нуль, а в податковому обліку вона та сама, що в бухгалтерському: вкажіть ліквідаційну вартість або оберіть інший податковий метод (НП(С)БО 7 п. 26, пп. 138.3.1 ПКУ)".to_string(),
            );
        }
    }
    match group {
        None if group_code.is_empty() => {
            err(f.tax_group.name(), "Оберіть податкову групу".to_string());
        }
        None => err(
            f.tax_group.name(),
            format!("Невідома податкова група {group_code}"),
        ),
        // A group of another class of accounts: the option of the field refuses it
        // (`EnumValue::offered_when` of «Податкова група»).
        Some(_) => {}
    }
    errors
}

fn check_life(
    err: &mut impl FnMut(&str, String),
    field: &str,
    life: Option<i64>,
    method: Option<Method>,
    suffix: &str,
) {
    match life {
        None => err(
            field,
            format!("Вкажіть строк корисного використання{suffix} у місяцях"),
        ),
        Some(l) if l <= 0 => err(
            field,
            format!("Строк корисного використання{suffix} має бути більшим за нуль"),
        ),
        Some(l) if l > MAX_LIFE_MONTHS => err(
            field,
            format!(
                "Строк корисного використання{suffix} не може перевищувати {MAX_LIFE_MONTHS} місяців"
            ),
        ),
        Some(l) => {
            if let Some(m) = method
                && m.is_yearly()
                && l % 12 != 0
            {
                err(
                    field,
                    format!(
                        "Для методу «{}» строк корисного використання{suffix} має бути кратним 12 місяцям (повні роки)",
                        m.label()
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CATALOG;
    use pretty_assertions::assert_eq;

    fn row(v: Value) -> Row {
        match v {
            Value::Object(m) => m,
            _ => unreachable!(),
        }
    }

    fn fields(errors: &[FieldError]) -> Vec<String> {
        errors.iter().map(|e| e.field.clone()).collect()
    }

    fn valid() -> Value {
        json!({"inventoryNumber": "001", "account": "104", "expense": {"account": "92"},
               "method": "STRAIGHT_LINE", "usefulLife": 36, "taxGroup": "4", "taxUsefulLife": 60})
    }

    #[test]
    fn a_missing_term_is_said_once() {
        // With neither term, the tax one follows the accounting one, so the error is reported once.
        let mut v = valid();
        let m = v.as_object_mut().unwrap();
        m.remove("usefulLife");
        m.remove("taxUsefulLife");
        assert_eq!(fields(&check_data(&row(v))), vec!["data.usefulLife"]);
        // A wrong tax term of its own is still an error.
        let mut v = valid();
        v.as_object_mut().unwrap().remove("usefulLife");
        v["taxUsefulLife"] = json!(-1);
        assert_eq!(
            fields(&check_data(&row(v))),
            vec!["data.usefulLife", "data.taxUsefulLife"]
        );
    }

    #[test]
    fn valid_card_has_no_errors() {
        assert!(check_data(&row(valid())).is_empty());
        let mnma = json!({"inventoryNumber": "002", "account": "112", "expense": {"account": "92"},
                          "method": "STRAIGHT_LINE", "taxGroup": "11"});
        assert!(check_data(&row(mnma)).is_empty());
    }

    #[test]
    fn structural_errors_are_reported_per_field() {
        let mut v = valid();
        // 101 (land) is an account of the module; 152 (capital investments) is not.
        v["account"] = json!("152");
        v["expense"] = json!({"account": "20"});
        v["usefulLife"] = json!(0);
        v["taxUsefulLife"] = json!(-5);
        assert_eq!(
            fields(&check_data(&row(v))),
            vec![
                "data.account",
                "data.expense.account",
                "data.usefulLife",
                "data.taxUsefulLife"
            ]
        );
    }

    #[test]
    fn method_specific_rules() {
        let mut v = valid();
        v["method"] = json!("CUMULATIVE");
        v["usefulLife"] = json!(30);
        v["taxMethod"] = json!("STRAIGHT_LINE");
        let e = check_data(&row(v));
        assert_eq!(fields(&e), vec!["data.usefulLife"]);
        assert!(e[0].message.contains("кратним 12"));

        let mut v = valid();
        v["method"] = json!("REDUCING_BALANCE");
        v["usefulLife"] = json!(48);
        v["taxUsefulLife"] = json!(60);
        let e = check_data(&row(v));
        // The tax residual value is the accounting one: one error, on the accounting.
        assert_eq!(fields(&e), vec!["data.residualValue"]);

        // The tax production method is a rule of a date (`validate`), not of the structure.
        let mut v = valid();
        v["method"] = json!("PRODUCTION");
        let e = check_data(&row(v));
        assert_eq!(fields(&e), vec!["data.expectedOutput"]);

        let mut v = valid();
        v["method"] = json!("PRODUCTION");
        v["expectedOutput"] = json!("1000");
        v["taxMethod"] = json!("STRAIGHT_LINE");
        assert!(check_data(&row(v)).is_empty());
    }

    #[test]
    fn a_useful_life_of_a_year_or_less_is_not_a_fixed_asset() {
        // НП(С)БО 7 п. 4: «більше одного року», so 12 months is not more.
        let life = |account: &str, months: i64| {
            let mut v = valid();
            v["account"] = json!(account);
            v["usefulLife"] = json!(months);
            short_life(&row(v)).unwrap()
        };
        assert_eq!(life("104", 12), Some(12));
        assert_eq!(life("104", 13), None);
        assert_eq!(life("113", 6), Some(6));
        // An intangible asset has no such condition (НП(С)БО 8 п. 4); a low-value asset with a term
        // entered is judged (Інструкція № 291, субрахунок 112: «більше одного року»); natural
        // resources are not depreciated (НП(С)БО 7 п. 22).
        assert_eq!(life("127", 12), None);
        assert_eq!(life("112", 12), Some(12));
        assert_eq!(life("111", 6), Some(6));
        assert_eq!(life("114", 12), None);
    }

    #[test]
    fn group_must_fit_account() {
        // Group 11 on 104 is decided by the cost at commissioning, not by the account.
        let mut v = valid();
        v["taxGroup"] = json!("11");
        assert!(check_data(&row(v)).is_empty());
        // A group of another class of accounts (10 or NMA4 on 104) is refused by the option of the
        // field, not here (`EnumValue::offered_when`; scenario
        // `assets/intangible-tax-group-options-follow-account`).
        for group in ["10", "NMA4"] {
            let mut v = valid();
            v["taxGroup"] = json!(group);
            assert!(check_data(&row(v)).is_empty());
        }
        assert!(
            crate::model::groups::group_accounts(crate::model::groups::tax_group("NMA4").unwrap())
                .iter()
                .all(|a| a.starts_with("12"))
        );
        let mut v = valid();
        v["account"] = json!("112");
        v["residualValue"] = json!("10");
        v["taxGroup"] = json!("11");
        let e = check_data(&row(v));
        assert_eq!(fields(&e), vec!["data.residualValue"]);
        let mut v = valid();
        v["taxGroup"] = json!("99");
        assert_eq!(fields(&check_data(&row(v))), vec!["data.taxGroup"]);
    }

    #[test]
    fn low_value_in_accounting_but_fixed_asset_for_tax() {
        // 112 with group 4: the tax part needs a useful life of at least the group minimum
        let mnma = json!({"inventoryNumber": "003", "account": "112", "expense": {"account": "92"},
                          "method": "STRAIGHT_LINE", "taxGroup": "4"});
        let e = check_data(&row(mnma.clone()));
        assert_eq!(fields(&e), vec!["data.taxUsefulLife"]);
        let mut ok = mnma;
        ok["taxUsefulLife"] = json!(60);
        assert!(check_data(&row(ok.clone())).is_empty());
        let mut item = CatalogItem::new(CATALOG, "Ноутбук").with_data(ok);
        item.data.put("taxMethod", "STRAIGHT_LINE");
        let card = AssetCard::parse(&item).unwrap();
        assert!(card.accounting_one_off());
        assert!(!card.tax_one_off());
        assert_eq!(
            card.tax_plan(Amount::from_int(25_000))
                .monthly(1, Qty::ZERO, Amount::ZERO),
            "416.67".parse().unwrap()
        );
        // 104 with group 11: no tax life needed, the tax part is one-off
        let mut v = valid();
        v["taxGroup"] = json!("11");
        v.as_object_mut().unwrap().remove("taxUsefulLife");
        let card = AssetCard::parse(&CatalogItem::new(CATALOG, "Стіл").with_data(v)).unwrap();
        assert!(card.tax_one_off() && !card.accounting_one_off());
    }

    #[test]
    fn intangible_term_without_title_document() {
        // The bounds of п. 138.3.4 ПКУ as the norms give them: 2 and 10 years.
        let free = |r: &Row| {
            free_term_errors(r, || {
                Ok(FreeTerm {
                    min_months: 24,
                    max_months: 120,
                    article: "п. 138.3.4 ПКУ".to_string(),
                })
            })
            .unwrap()
        };
        let nma = |life: i64| {
            json!({"inventoryNumber": "N1", "account": "127", "expense": {"account": "92"},
                         "method": "STRAIGHT_LINE", "usefulLife": 12, "taxGroup": "NMA6",
                         "taxUsefulLife": life})
        };
        // 6 months: below 2 years
        let e = free(&row(nma(6)));
        assert_eq!(fields(&e), vec!["data.taxUsefulLife"]);
        assert!(
            e[0].message
                .contains("не менше 2 і не більше 10 років (24–120 міс., п. 138.3.4 ПКУ)")
        );
        assert!(free(&row(nma(24))).is_empty());
        // 2011–2013 (пп. 145.1.1 ПКУ): the term is exactly 10 years, so 60 months is an error.
        let fixed = free_term_errors(&row(nma(60)), || {
            Ok(FreeTerm {
                min_months: 120,
                max_months: 120,
                article: article_of("ПКУ пп. 145.1.1, останній абзац (доповнено …)"),
            })
        })
        .unwrap();
        assert!(
            fixed[0].message.contains(
                "податковий строк — 10 років (120 міс., пп. 145.1.1 ПКУ); вказано 60 міс."
            )
        );
        assert_eq!(fields(&free(&row(nma(121)))), vec!["data.taxUsefulLife"]);
        // With the term of the title document: not longer than it.
        let mut v = nma(6);
        v["legalTermMonths"] = json!(6);
        assert!(free(&row(v.clone())).is_empty());
        v["taxUsefulLife"] = json!(12);
        assert_eq!(fields(&free(&row(v))), vec!["data.taxUsefulLife"]);
        // 12 000 over 24 months → 500.00 a month
        let card =
            AssetCard::parse(&CatalogItem::new(CATALOG, "Програма").with_data(nma(24))).unwrap();
        assert_eq!(
            card.tax_plan(Amount::from_int(12_000))
                .monthly(1, Qty::ZERO, Amount::ZERO),
            "500.00".parse().unwrap()
        );
    }
}
