//! Depreciation on the core card of a fixed asset (`fixed_asset`, `engine::assets`; the extensions
//! `Of<FixedAsset>`): the module's fields in their two places on the card, the derived data written
//! on save, the rules of the card, the account that is fixed once the asset is in use and the place
//! of the card in the section of the module.
//!
//! Two extensions, one per place of the fields (an extension has one anchor):
//!
//! * [`DepreciationAccountOfAsset`]: «Рахунок зносу» right after «Рахунок обліку», written on save
//!   from the class of the account;
//! * [`DepreciationOfAsset`]: the depreciation in the accounting and tax records right after
//!   «Підрозділ», the history of the estimates (its table), the expense item «Амортизація» of a
//!   card that has none (`FILLS`), the rules of the card (`check`), the read-only account of an
//!   asset in use (`states`) and the place of the card in «ОЗ і НМА» (`declare`).
//!
//! The fields, the rules and the history themselves are the model of the module
//! (`crate::model::catalogs::fixed_asset`); this file only puts them on the card.

use engine::analytics::DraftAddress;
use engine::assets::{FixedAsset, FixedAssetData};
use engine::extension::{
    Anchor, Checks, Draft, ExtDecl, ExtRow, Extension, Of, Phase, Read, States, TargetField, Values,
};
use engine::field_states::FieldState;
use engine::kinds::ExpenseItem;
use engine::meta::{FieldKind, FieldMeta};
use engine::prelude::*;
use engine::typed::Kind as _;
use engine::typed::{
    DataTables, DocTables, FieldId, FieldKey, FieldSet, FieldValue, NoTables, Ref, TableId,
    TypedRow,
};

use crate::domain::method::{Method, MnmaMethod};
use crate::model::SECTION;
use crate::model::catalogs::fixed_asset::{
    DepreciationAccountField, DepreciationFields, EXPENSE_HISTORY_TABLE, EstimateRow, ExpenseRow,
    HISTORY_TABLE, estimate_history, expense_history, validate,
};
use crate::model::groups::{self, GroupKind};
use crate::model::norms;
use crate::model::policy::AssetsPolicy;
use crate::queries::state;
use crate::rules::notices::AssetsNotice;
use engine::notice::Notice;

/// «Рахунок зносу» for the class of the account (131: fixed assets, 132: other non-current tangible
/// assets, 133: intangible assets), placed after «Рахунок обліку» and computed on save.
pub struct DepreciationAccountOfAsset;

impl Extension for DepreciationAccountOfAsset {
    type On = Of<FixedAsset>;
    type Fields = DepreciationAccountField;
    type Tables = NoTables;
    const ANCHOR: Anchor = Anchor::After(FixedAssetData::F.account.name());

    fn fill(_r: &dyn PostingReads, on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        let f = DepreciationAccountField::F;
        match account_class(&on.item.data)? {
            // Land is not depreciated (НП(С)БО 7 п. 22): no account of wear.
            Some(class) if class.group_kind == GroupKind::Land => ext.unset(f.depreciation_account),
            Some(class) => ext.write(f.depreciation_account, class.depreciation_account.account()),
            None => ext.unset(f.depreciation_account),
        }
        Ok(())
    }
}

/// The card's read-only table of the estimate history (`estimateHistory`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct EstimateTables {
    #[table(label = "Зміни параметрів амортизації", rename = "estimateHistory")]
    pub estimate_history: Vec<EstimateRow>,
    #[table(
        label = "Зміни рахунку витрат на амортизацію",
        rename = "expenseHistory"
    )]
    pub expense_history: Vec<ExpenseRow>,
}

/// Why the account of an asset in operation is read-only (`fieldStates.account.hint`).
const ACCOUNT_IN_USE_HINT: &str = "Об'єкт введено в експлуатацію: рахунок обліку не змінюється — зміна оформлюється вибуттям і новим надходженням (НП(С)БО 7 п. 33)";

/// Why the tax useful life of a fixed asset is filled, not entered (ПКУ пп. 138.3.3).
const LAWFUL_TERM_HINT: &str = "Визначає пп. 138.3.3 ПКУ, програма заповнює сама: бухгалтерський строк, якщо він не менший за мінімальний строк податкової групи на дату введення в експлуатацію, інакше — мінімальний";

/// Why the tax residual value is filled, not entered (ПКУ пп. 138.3.1).
const LAWFUL_RESIDUAL_HINT: &str = "Та сама, що в бухгалтерському обліку, програма заповнює сама: окремої податкової ліквідаційної вартості Податковий кодекс не встановлює (пп. 138.3.1 ПКУ, НП(С)БО 7 п. 4)";

/// The depreciation of a non-current asset: its fields after «Підрозділ», the history of its
/// estimates, the expense item «Амортизація», the rules of the card.
pub struct DepreciationOfAsset;

impl Extension for DepreciationOfAsset {
    type On = Of<FixedAsset>;
    type Fields = DepreciationFields;
    type Tables = EstimateTables;
    const ANCHOR: Anchor = Anchor::After(FixedAssetData::F.expense.name());
    /// The rules of the card refer to accounts of the core card (the account of the class, the cost
    /// address of the depreciation).
    const GUARDS: &'static [TargetField<Of<FixedAsset>>] = &[
        TargetField::owner(FixedAssetData::F.account),
        TargetField::owner(FixedAssetData::F.expense),
    ];

    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.place(Placement::new(SECTION, "catalogs", 10));
    }

    /// Writes the derived data of the card: the normalized residual values and expected output, the
    /// tax estimates that follow the accounting ones and the history of the estimates. Every write
    /// goes to the card through `ext` and, in the same order, to its copy `card`, because the
    /// history compares the card as saved with the stored one.
    fn fill(r: &dyn PostingReads, on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        let dep = DepreciationFields::F;
        // The method of the accounting policy the card shows (`values`) is not a value of the card.
        ext.unset(dep.mnma_method);
        let mut card = on.item.clone();
        card.data.unset(dep.mnma_method);
        // The date of the decision to change the estimates goes into the row of the history
        // (`estimate_history::track`), not into the card, because the next change has its own date.
        let decided = if let Some(d) = card.data.read(dep.estimate_decision_date)? {
            ext.unset(dep.estimate_decision_date);
            card.data.unset(dep.estimate_decision_date);
            Some(d)
        } else {
            None
        };
        normalize(ext, &mut card.data, dep.residual_value)?;
        normalize(ext, &mut card.data, dep.tax_residual_value)?;
        normalize(ext, &mut card.data, dep.expected_output)?;
        // The tax method, the tax useful life and the tax residual value are derived
        // ([`TAX_METHOD`], [`TAX_USEFUL_LIFE`], [`TAX_RESIDUAL_VALUE`]). A change of the useful
        // life, residual value or method of an asset with depreciation accrued applies from the
        // month after the month of the decision (НП(С)БО 7 п. 25, 28; НП(С)БО 6 п. 6–8).
        estimate_history::track(r, &mut card, decided)?;
        // A change of the cost address of an asset with depreciation accrued applies from the first
        // month not depreciated yet.
        expense_history::track(r, &mut card)?;
        match card.data.read(stored_table(EXPENSE_HISTORY_TABLE))? {
            Some(_) => ext.set_rows(
                EstimateTables::F.expense_history,
                card.data
                    .table_rows(EXPENSE_HISTORY_TABLE)
                    .into_iter()
                    .cloned()
                    .collect(),
            ),
            None => ext.unset_rows(EstimateTables::F.expense_history),
        }
        // The history as `track` left it: kept from the stored card, rewritten or removed.
        match card.data.read(stored_table(HISTORY_TABLE))? {
            Some(_) => ext.set_rows(
                EstimateTables::F.estimate_history,
                card.data
                    .table_rows(HISTORY_TABLE)
                    .into_iter()
                    .cloned()
                    .collect(),
            ),
            None => ext.unset_rows(EstimateTables::F.estimate_history),
        }
        Ok(())
    }

    /// The rules of the card on save (`validate`): an error goes on a field of the module or on the
    /// accounts of the core card it guards. A message about the card as a whole (an unreadable
    /// card) is the error of the save as it is.
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Commit => match validate::validate(r, &on.item) {
                Err(Error::Validation { messages }) => report(out, messages),
                other => other,
            },
            // Why the tax term of a payer of the single tax is the minimum of its group; a useful
            // life of a year or less let through.
            Phase::Edit => {
                // A tax method, or a term of an intangible asset, that differs from the accounting
                // one is the accountant's choice (a provisional decision).
                if let Some(note) = validate::tax_method_note(r, &on.item)? {
                    out.notice(
                        Notice::new(AssetsNotice::TaxMethodDiffers, note)
                            .at(format!("data.{}", DepreciationFields::F.tax_method.name())),
                    );
                }
                if let Some(note) = validate::intangible_term_note(r, &on.item)? {
                    out.notice(
                        Notice::new(AssetsNotice::IntangibleTaxTermDiffers, note).at(format!(
                            "data.{}",
                            DepreciationFields::F.tax_useful_life.name()
                        )),
                    );
                }
                // A decision recorded before the rule of the end of the year: it stays.
                if let Some(note) = estimate_history::recorded_mid_year_note(r, &on.item)? {
                    out.notice(
                        Notice::new(AssetsNotice::EstimateDecisionRecordedMidYear, note).at(
                            format!(
                                "data.{}",
                                DepreciationFields::F.estimate_decision_date.name()
                            ),
                        ),
                    );
                }
                // A corrected card from an old database: the months closed before are not
                // recalculated (a provisional decision; ПКУ п. 50.1).
                if let Some(note) = estimate_history::correction_note(r, &on.item)? {
                    out.notice(
                        Notice::new(AssetsNotice::TaxEstimatesCorrected, note).at(format!(
                            "data.{}",
                            DepreciationFields::F.tax_residual_value.name()
                        )),
                    );
                }
                // The closed months keep the address they were depreciated by.
                if let Some(note) = expense_history::change_note(r, &on.item)? {
                    out.notice(
                        Notice::new(AssetsNotice::ExpenseAddressFromNextMonth, note)
                            .at(format!("data.{}", FixedAssetData::F.expense.name())),
                    );
                }
                if let Some(note) = validate::short_life_note(&on.item)? {
                    out.notice(
                        Notice::new(AssetsNotice::ShortUsefulLife, note)
                            .at(format!("data.{}", DepreciationFields::F.useful_life.name())),
                    );
                }
                if let Some(note) = validate::single_tax_term_note(r, &on.item)? {
                    out.notice(
                        Notice::new(AssetsNotice::SingleTaxMinimumTerm, note).at(format!(
                            "data.{}",
                            DepreciationFields::F.tax_useful_life.name()
                        )),
                    );
                }
                Ok(())
            }
            Phase::Withdraw => Ok(()),
        }
    }

    /// The account of an asset that has been put into operation cannot change (`check`): the
    /// change is a disposal and a new receipt.
    fn states(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut States<Self>,
    ) -> Result<()> {
        let item = &on.item;
        let in_use = match item.org {
            Some(org) if r.catalog_item_opt(&item.id)?.is_some() => {
                state::ever_in_use(r, &org, Ref::new(item.id))?
            }
            _ => false,
        };
        if in_use {
            out.state(
                FixedAssetData::F.account.name(),
                FieldState::read_only().with_hint(ACCOUNT_IN_USE_HINT),
            );
        }
        // The tax useful life of a fixed asset is not chosen: ПКУ пп. 138.3.3 fixes it, the save
        // fills it (`fill`).
        if validate::lawful_term_of(r, item)?.is_some() {
            out.state(
                DepreciationFields::F.tax_useful_life.name(),
                FieldState::read_only().with_hint(LAWFUL_TERM_HINT),
            );
        }
        // The tax residual value is the accounting one: the save fills it.
        if validate::residual_fixed(item) {
            out.state(
                DepreciationFields::F.tax_residual_value.name(),
                FieldState::read_only().with_hint(LAWFUL_RESIDUAL_HINT),
            );
        }
        // The expected output of a low-value asset that tax accounting depreciates by the
        // production method (it has a tax group of a fixed asset): the tax plan takes the output
        // from the card (`AssetCard::tax_plan`), so the field stays although the class hides the
        // estimates.
        // saturate(input): `states` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let dep = DepreciationFields::read_draft(&item.data).value;
        if account_class(&item.data)?.is_some_and(|c| c.one_off)
            && dep.tax_method == Some(Method::Production)
        {
            out.state(
                DepreciationFields::F.expected_output.name(),
                FieldState {
                    visible: Some(true),
                    ..FieldState::default()
                },
            );
        }
        Ok(())
    }

    /// The one-off write-off method on a card of library funds or low-value assets (111, 112),
    /// [`policy_mnma_method`]. Every card of the API shows it, list rows included; a list of other
    /// assets reads no policy. The form gets it as soon as the account becomes 111 or 112, before
    /// the save: `choice.links.calculate` shows the read-only fields as `catalog.get` would
    /// (`fill`, then these values).
    fn values(
        r: &dyn PostingReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut Values<Self>,
    ) -> Result<()> {
        if let Some(method) = policy_mnma_method(r, &on.item)? {
            out.value(
                DepreciationFields::F.mnma_method,
                Value::String(method.code().to_string()),
            );
        }
        Ok(())
    }
}

/// The accounting policy option `assets.mnmaMethod` that a card of library funds or low-value
/// assets (111, 112) shows: the one in force on the day the asset was put into operation (the
/// commissioning applies it, НП(С)БО 7 п. 27), or today for a card not in use yet. `None` for a
/// card of another class or without an organization.
fn policy_mnma_method(r: &dyn PostingReads, item: &CatalogItem) -> Result<Option<MnmaMethod>> {
    let Some(org) = item.org else {
        return Ok(None);
    };
    if !account_class(&item.data)?.is_some_and(|c| c.one_off) {
        return Ok(None);
    }
    // A card of the form not written yet (`catalog.new`, `choice.links.calculate` without `id`).
    let unsaved = item.created_at.is_empty();
    let commissioned = if unsaved {
        None
    } else {
        state::usage(r, &org, Ref::new(item.id), state::far_future())?.commissioned_on
    };
    let on_date = commissioned.unwrap_or_else(|| r.app().today());
    Ok(Some(AssetsPolicy::for_org(r, &org, on_date)?.mnma_method))
}

/// The class of the card's account. `None` if there is no account or it is not an account of
/// non-current assets (the rules of the card report that). A damaged value is an error of the
/// field.
fn account_class(data: &Row) -> Result<Option<groups::AssetClass>> {
    Ok(data
        .read(FixedAssetData::F.account)?
        .and_then(|account| groups::asset_class(account.code())))
}

/// Reads a field value from the row and writes it back in the form `Fields::put` writes it (an
/// amount `"1000"` becomes `"1000.00"`). A damaged value is an error of the field.
fn normalize<T: FieldValue>(
    ext: &mut ExtRow<'_, DepreciationOfAsset>,
    data: &mut Row,
    field: FieldId<T, DepreciationFields>,
) -> Result<()> {
    if let Some(v) = data.read(field)? {
        data.unset(field);
        data.write(field, v.clone());
        ext.unset(field);
        ext.write(field, v);
    }
    Ok(())
}

/// The stored JSON of a field as it is (a tax estimate that follows the accounting one keeps the
/// representation the accountant entered: `36` or `"36"`).
#[derive(Debug, Clone, PartialEq)]
struct Stored(Value);

impl FieldValue for Stored {
    const KINDS: &'static [FieldKind] = &[FieldKind::String];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::string(name, label)
    }
    fn read_value(_key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(v.cloned().map(Stored))
    }
    fn write_value(&self) -> Value {
        self.0.clone()
    }
}

/// The table part `t` read as its stored JSON (present or not).
fn stored_table<R>(t: TableId<R, impl Sized>) -> FieldId<Stored> {
    FieldId::new(t.name(), || "")
}

/// The messages of the rules of the card (paths `data.<field>`) as the errors of the extension:
/// a field of the module, an account of the core card it guards; a message of another path ends
/// the check with all the messages as they are (the error of the save, as before), and so does a
/// notice of the catalogue, which keeps its code.
fn report(out: &mut Checks<DepreciationOfAsset>, messages: Vec<FieldError>) -> Result<()> {
    if messages.iter().any(|m| m.code.is_some()) {
        return Err(Error::Validation { messages });
    }
    let mut known = Vec::with_capacity(messages.len());
    for m in &messages {
        let Some(name) = m.field.strip_prefix("data.") else {
            return Err(Error::Validation { messages });
        };
        let guard = DepreciationOfAsset::GUARDS
            .iter()
            .find(|g| g.name() == name);
        let field = FieldKey::<DepreciationFields>::find(name);
        match (guard, field) {
            (Some(g), _) => known.push((Err(*g), m.message.clone())),
            (None, Some(f)) => known.push((Ok(f), m.message.clone())),
            (None, None) => return Err(Error::Validation { messages }),
        }
    }
    for (target, text) in known {
        match target {
            Ok(f) => out.error(f, text),
            Err(g) => out.error_on(g, text),
        };
    }
    Ok(())
}

/// The rule of «Метод амортизації (податковий облік)» (`engine::meta::derived`).
pub const TAX_METHOD: &str = "assets.taxMethod";

/// The tax method of a card until the accountant changes it ([`TAX_METHOD`]). A low-value asset in
/// accounting that is a fixed asset for tax gets the straight-line method. A fixed asset gets the
/// accounting method, and the production one only while the switch `assets.tax_production_method`
/// is in force (ПКУ пп. 138.3.1 абз. 1; the rule of the card checks it again on the day the
/// depreciation starts). For an asset of a tax group of a one-off write-off there is nothing to
/// derive.
fn tax_method(
    ctx: &dyn engine::BoundedReads,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let one_off = account_class(s.header)?.is_some_and(|c| c.one_off);
    // saturate(input): a derive rule reads a form, a card or a draft before it is saved; the
    // generic check on save reports a malformed field
    let draft = DepreciationFields::read_draft(s.header).value;
    let tax_one_off = draft
        .tax_group
        .as_deref()
        .and_then(groups::tax_group)
        .is_some_and(|g| g.kind == GroupKind::OneOff);
    if tax_one_off {
        return Ok(None);
    }
    if one_off {
        return Ok(Some(Method::StraightLine.write_value()));
    }
    Ok(match draft.method {
        Some(m)
            if m != Method::Production
                // saturate: a card has no date of its own, so today is used
                || norms::tax_production_allowed(ctx, s.date.unwrap_or(ctx.app().today()))? =>
        {
            Some(m.write_value())
        }
        _ => None,
    })
}

/// The rule of «Строк корисного використання (податковий облік), міс.».
pub const TAX_USEFUL_LIFE: &str = "assets.taxUsefulLife";

/// The rule of «Ліквідаційна вартість (податковий облік)».
pub const TAX_RESIDUAL_VALUE: &str = "assets.taxResidualValue";

/// Whether the card in `data` is a low-value asset in accounting and whether its tax group is one
/// of a one-off write-off. A damaged account is an error of the field.
fn one_off_kinds(data: &Row) -> Result<(bool, bool)> {
    let one_off = account_class(data)?.is_some_and(|c| c.one_off);
    let tax_one_off = DepreciationFields::read_draft(data)
        // saturate(input): a derive rule reads a form, a card or a draft before it is saved; the
        // generic check on save reports a malformed field
        .value
        .tax_group
        .as_deref()
        .and_then(groups::tax_group)
        .is_some_and(|g| g.kind == GroupKind::OneOff);
    Ok((one_off, tax_one_off))
}

/// The tax useful life of a fixed asset until the accountant changes it ([`TAX_USEFUL_LIFE`]): the
/// lawful one of ПКУ пп. 138.3.3, which is the accounting one but not less than the minimum of the
/// group (on the single tax this is explained under the field), otherwise the accounting one as
/// entered. A low-value asset or a tax group of a one-off write-off keeps the term the card holds.
fn tax_useful_life(
    ctx: &dyn engine::BoundedReads,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (one_off, tax_one_off) = one_off_kinds(s.header)?;
    if one_off || tax_one_off {
        // The term of a low-value asset or of a one-off write-off is the accountant's, so the value
        // the card holds stays (even a term derived before the account changed).
        return Ok(s.value(DepreciationFields::F.tax_useful_life).cloned());
    }
    let mut item = CatalogItem::new(s.form, "");
    if let Some(id) = s.id {
        item.id = id;
    }
    // saturate: a new card has no code yet
    item.code = s.code.unwrap_or_default().to_string();
    item.org = s.org;
    item.data = s.header.clone();
    if let Some(lawful) = validate::lawful_term_of(ctx, &item)? {
        let months = i64::from(lawful.months.get());
        // The accounting term equals the tax one: the same JSON as entered.
        // saturate(input): a derive rule reads a form, a card or a draft before it is saved; the
        // generic check on save reports a malformed field
        if DepreciationFields::read_draft(s.header).value.useful_life == Some(months) {
            return Ok(s.value(DepreciationFields::F.useful_life).cloned());
        }
        return Ok(Some(Value::from(months)));
    }
    Ok(s.value(DepreciationFields::F.useful_life).cloned())
}

/// The tax residual value until the accountant changes it ([`TAX_RESIDUAL_VALUE`]): the accounting
/// one, since the Code has no residual value of its own (ПКУ пп. 138.3.1 — «відповідно до
/// національних положень»; НП(С)БО 7 п. 4). A low-value asset in accounting with a tax group of a
/// fixed asset has none (a provisional decision), and for a tax group of a one-off write-off there
/// is nothing to derive. A value typed over it stays, and the rule of the card rejects it.
fn tax_residual_value(s: &engine::meta::derived::DeriveScope<'_>) -> Result<Option<Value>> {
    Ok(match one_off_kinds(s.header)? {
        // The accounting value as an amount (the same normalized JSON the card stores). If there is
        // none, nothing is derived (a value the rule gave before is removed).
        (false, false) => DepreciationFields::read_draft(s.header)
            // saturate(input): a derive rule reads a form, a card or a draft before it is saved;
            // the generic check on save reports a malformed field
            .value
            .residual_value
            .map(|v| engine::typed::FieldValue::write_value(&v)),
        // A low-value asset in accounting with a tax group of a fixed asset has none.
        (true, false) => None,
        // A tax group of a one-off write-off keeps the value the card holds.
        (_, true) => s.value(DepreciationFields::F.tax_residual_value).cloned(),
    })
}

/// Registers the rules of the derived fields of the card.
pub(crate) fn register_derived(m: &mut ModuleBuilder<'_>) {
    m.derive_rule(
        TAX_USEFUL_LIFE,
        engine::meta::derived::or_gone(
            |ctx: &engine::ReadCtx<'_>, s: &engine::meta::derived::DeriveScope<'_>| {
                tax_useful_life(ctx, s)
            },
        ),
    );
    m.derive_rule(
        TAX_RESIDUAL_VALUE,
        engine::meta::derived::or_gone(
            |_ctx: &engine::ReadCtx<'_>, s: &engine::meta::derived::DeriveScope<'_>| {
                tax_residual_value(s)
            },
        ),
    );
    m.derive_rule(
        TAX_METHOD,
        engine::meta::derived::or_gone(
            |ctx: &engine::ReadCtx<'_>, s: &engine::meta::derived::DeriveScope<'_>| {
                tax_method(ctx, s)
            },
        ),
    );
}

/// The code of the rule for the item «Амортизація» in the depreciation cost address of a fixed
/// asset ([`derive_depreciation_item`]).
pub const DEPRECIATION_ITEM_RULE: &str = "assets.depreciationItem";

/// The part of the cost address of the depreciation the rule derives: the item of expenses.
pub fn depreciation_item_part() -> String {
    format!("analytics.{}", ExpenseItem::CODE)
}

/// Derives the expense item of the depreciation cost address (the part `analytics.expense_item` of
/// «Рахунок і стаття амортизації», once the account is entered): «Амортизація» on an account that
/// depreciation is charged to (all of them keep the item). Another account is an error of the card,
/// not a place for the item, so nothing is derived. An item the accountant chose stays.
pub(crate) fn derive_depreciation_item(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    if !s
        .header
        .address_account(FixedAssetData::F.expense)
        .is_some_and(|a| engine::assets::EXPENSE_ACCOUNTS.contains(&a))
    {
        return Ok(None);
    }
    Ok(ExpenseItem::DEPRECIATION
        .find(ctx)?
        .map(|e| serde_json::Value::String(e.id().to_string())))
}
