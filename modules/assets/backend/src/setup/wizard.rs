//! Step `assets.opening` of `org.create` (the «Нове підприємство» wizard, sub-step «ОЗ і НМА»): the
//! non-current assets in use on the date of the opening balances.
//!
//! The wizard sends them in `draft.modules.assets`, one row per asset:
//!
//! ```jsonc
//! {"asset": {"name": "Будівля цеху", "inventoryNumber": "0006", "account": "103",
//!            "expense": {"account": "91"}, "method": "STRAIGHT_LINE", "usefulLife": 240,
//!            "taxGroup": "3.1", "taxUsefulLife": 240},   // a new card (or the id of a card)
//!  "commissionedOn": "2020-12-10", "cost": "1200000", "accumulated": "300000",
//!  "taxCost": "1200000", "taxAccumulated": "300000", "output": null}
//! ```
//!
//! The step (order 80: after the opening document of the core, order 70, and before the period
//! lock, order 90) creates the cards and the **posted** «Введення залишків необоротних активів» on
//! the date of the opening balances (Dt 10x/11x/12x Ct 00, Dt 00 Ct 131/132/133), in the same
//! transaction as the rest of the setup. So the period lock that the wizard puts on that date does
//! not block the asset balances, and the balance of account 00 that the wizard shows takes the
//! assets into account. Errors point at `draft.modules.assets[i].…`.

use crate::rules::notices::AssetsNotice;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use engine::{SetupDraft, SetupState, SetupStep};

use crate::documents::OPENING;
use crate::documents::asset_opening::{OpeningLine, OpeningTables, OpeningTotals};
use crate::model::CATALOG;
use crate::model::MODULE;

/// Field of the draft a row error points at.
fn draft_path(i: usize, rest: &str) -> String {
    if rest.is_empty() {
        format!("draft.modules.{MODULE}[{i}]")
    } else {
        format!("draft.modules.{MODULE}[{i}].{rest}")
    }
}

/// Re-binds field errors with `map` (other errors are returned as they are).
fn rebind(err: Error, map: impl Fn(&str) -> String) -> Error {
    let Error::Validation { messages } = err else {
        return err;
    };
    Error::Validation {
        messages: messages
            .into_iter()
            .map(|m| FieldError::new(map(&m.field), m.message))
            .collect(),
    }
}

/// See the module documentation.
pub struct AssetsOpeningStep;

/// The part `draft.modules.assets` (see the header of this file): a row per asset, with the fields
/// of the line of «Введення залишків необоротних активів» ([`OpeningLine`]) that the step passes
/// on. This type is the single source for the schema of `OrgSetupDraft` for it, the check of the
/// draft and what the step reads.
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[schemars(inline, title = "Необоротні активи на дату залишків")]
struct AssetsPart(Vec<AssetsPartRow>);

/// The texts of the accountant under the fields of a row (the client shows them as they are).
impl engine::usecase::ParsedObject for AssetsPart {
    const TEXTS: &'static [(&'static str, &'static str)] = &[
        (
            "[].asset",
            "Некоректний ідентифікатор картки необоротного активу",
        ),
        // The labels of the line of «Введення залишків необоротних активів» (`OpeningLine`).
        (
            "[].commissionedOn",
            "Дата введення в експлуатацію: некоректна дата (очікується РРРР-ММ-ДД)",
        ),
        ("[].cost", "Первісна вартість: некоректна сума"),
        ("[].accumulated", "Накопичений знос: некоректна сума"),
        ("[].taxCost", "Податкова вартість: некоректна сума"),
        ("[].taxAccumulated", "Податковий знос: некоректна сума"),
    ];
}

/// A row of [`AssetsPart`]: the fields of [`OpeningLine`] by their names
/// (`the_row_of_the_part_names_the_fields_of_the_line`).
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[schemars(inline)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AssetsPartRow {
    asset: AssetsPartCard,
    #[serde(default)]
    #[schemars(with = "Option<engine::usecase::refs::Date>")]
    commissioned_on: Option<Date>,
    #[serde(default)]
    cost: Option<Amount>,
    #[serde(default)]
    accumulated: Option<Amount>,
    #[serde(default)]
    tax_cost: Option<Amount>,
    #[serde(default)]
    tax_accumulated: Option<Amount>,
    /// Обсяг продукції для виробничого методу; null — інший метод
    #[serde(default)]
    output: Option<Value>,
}

/// The card of a row: an id or a new card.
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[schemars(inline)]
#[serde(untagged)]
enum AssetsPartCard {
    Id(Id),
    New(AssetsPartNewCard),
}

/// Нова картка необоротного активу: реквізити довідника (api.schema {ref: "catalog:fixed_asset"},
/// data) — інвентарний номер, рахунок, рахунок витрат, метод і строк амортизації, податкова група
/// й податковий строк
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[schemars(inline, title = "Нова картка")]
struct AssetsPartNewCard {
    name: String,
    /// The fields of the catalog `fixed_asset`, as its metadata describes them (`data`).
    #[serde(flatten)]
    data: serde_json::Map<String, Value>,
}

impl SetupStep for AssetsOpeningStep {
    fn code(&self) -> &str {
        "assets.opening"
    }

    /// `draft.modules.assets`: a row per asset (the header of this file).
    fn part(&self) -> Option<engine::setup::SetupPart> {
        Some(engine::setup::SetupPart::of::<AssetsPart>(MODULE))
    }

    fn order(&self) -> u32 {
        80
    }

    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        let Some(AssetsPart(rows)) = draft.module_as::<AssetsPart>(MODULE)? else {
            return hint_missing_assets(ctx, draft, state);
        };
        if rows.is_empty() {
            return hint_missing_assets(ctx, draft, state);
        }
        let org = state.org()?;
        let mut table: Vec<Row> = Vec::with_capacity(rows.len());
        let mut errors: Vec<FieldError> = Vec::new();
        for (i, row) in rows.into_iter().enumerate() {
            let asset = match row.asset {
                AssetsPartCard::Id(id) => id,
                AssetsPartCard::New(card) => {
                    let mut data = card.data;
                    data.insert("org".into(), json!(org));
                    match ctx.create_catalog_item(CATALOG, "", &card.name, Value::Object(data)) {
                        Ok(item) => {
                            state.created.push(engine::setup::SetupCreated {
                                kind: "catalog".to_string(),
                                object_type: CATALOG.to_string(),
                                id: item.id.to_string(),
                                name: item.name.clone(),
                            });
                            item.id
                        }
                        Err(Error::Validation { messages }) => {
                            for m in messages {
                                // saturate: a field outside the data of the card keeps its path
                                let rest = m.field.strip_prefix("data.").unwrap_or(&m.field);
                                let path = if rest == "name" || rest.is_empty() {
                                    draft_path(i, "asset.name")
                                } else {
                                    draft_path(i, &format!("asset.{rest}"))
                                };
                                errors.push(FieldError::new(path, m.message));
                            }
                            continue;
                        }
                        Err(other) => return Err(other),
                    }
                }
            };
            let f = OpeningLine::F;
            let mut r = Row::new();
            r.write(f.asset, Ref::new(asset));
            // The values of the draft as their types read them: the document checks the rest.
            if let Some(d) = row.commissioned_on {
                r.write(f.commissioned_on, d);
            }
            for (field, value) in [
                (f.cost, row.cost),
                (f.accumulated, row.accumulated),
                (f.tax_cost, row.tax_cost),
                (f.tax_accumulated, row.tax_accumulated),
            ] {
                if let Some(a) = value {
                    r.write(field, a);
                }
            }
            if let Some(v) = row.output.filter(|v| !v.is_null()) {
                r.insert(f.output.name().into(), v);
            }
            table.push(r);
        }
        Error::check(errors)?;
        let mut doc = Document::new(OPENING, org, draft.opening);
        doc.comment = "Залишки необоротних активів на початок обліку (майстер «Нова організація»)"
            .to_string();
        let assets = OpeningTables::F.assets.name();
        doc.tables.insert(assets.into(), table);
        let prefix = format!("{assets}[");
        let map = |field: &str| match field.strip_prefix(&prefix) {
            Some(rest) => format!("draft.modules.{MODULE}[{rest}"),
            None if field.is_empty() => format!("draft.modules.{MODULE}"),
            None => format!("draft.modules.{MODULE}.{field}"),
        };
        let doc = ctx.recalc_document(doc).map_err(|e| rebind(e, map))?;
        let saved = ctx.save_document(doc, true).map_err(|e| rebind(e, map))?;
        let totals = OpeningTotals::F;
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        let cost = saved.totals.read(totals.cost)?.unwrap_or(Amount::ZERO);
        let accumulated = saved
            .totals
            .read(totals.accumulated)?
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            .unwrap_or(Amount::ZERO);
        state.documents.push(saved.id);
        state.created.push(engine::setup::SetupCreated {
            kind: "document".to_string(),
            object_type: OPENING.to_string(),
            id: saved.id.to_string(),
            name: saved.number.clone(),
        });
        rebalance(state, cost, accumulated);
        Ok(())
    }
}

/// The balances came without the assets of an organization that has them (the profile «Основні
/// засоби», `hasFixedAssets`), and the credit balances exceed the debit ones: the difference may be
/// the residual value of those assets, which the capital already counts. A warning that only sends
/// the accountant to «Перевірте капітал (40, 44)» would miss this, and the wizard of the client has
/// no table of the assets. This warning says by what document, and on what date, the assets are
/// entered; nothing is posted or changed.
fn hint_missing_assets(
    ctx: &mut WriteCtx<'_>,
    draft: &SetupDraft,
    state: &mut SetupState,
) -> Result<()> {
    let Some((_, _, diff)) = state.balance else {
        return Ok(());
    };
    if !diff.is_negative() {
        return Ok(());
    }
    let org = state.org()?;
    let has_assets = ctx
        .read()
        .org_profile(&org)?
        .is_some_and(|p| p.flag("hasFixedAssets"));
    if !has_assets {
        return Ok(());
    }
    state.notice(
        Notice::new(
            AssetsNotice::OpeningAssetsHint,
            format!(
                "Якщо різниця — залишкова вартість основних засобів і НМА, введіть їх документом «Введення залишків необоротних активів» (розділ «ОЗ і НМА») датою {}",
                kernel::format_date_ua(draft.opening)
            ),
        )
        .at("draft.balances"),
    );
    Ok(())
}

/// Adds the asset balances (`cost` as Dt 10x Ct 00, `accumulated` as Dt 00 Ct 13x) to the balance
/// of account 00 that the wizard shows, and replaces the warnings of the opening step about it.
fn rebalance(state: &mut SetupState, cost: Amount, accumulated: Amount) {
    // The core opening document: debit and credit of 00 as debit / credit balances of the other
    // accounts.
    let (dr, cr, _) = state
        .balance
        // saturate: a key without movements has a zero balance
        .unwrap_or((Amount::ZERO, Amount::ZERO, Amount::ZERO));
    let (dr, cr) = (dr + cost, cr + accumulated);
    let diff = dr - cr;
    state.balance = Some((dr, cr, diff));
    // The notices of the core about the balance are made again below, with the assets.
    use engine::notice::NoticeCatalog;
    let of_balance = [
        engine::notice::EngineRecordNotice::OpeningUnbalanced.code(),
        engine::notice::EngineRecordNotice::Opening00Balance.code(),
    ];
    state
        .warnings
        .retain(|w| !w.code.as_deref().is_some_and(|c| of_balance.contains(&c)));
    if !diff.is_zero() {
        let (side, saldo) = if diff.is_positive() {
            ("дебет", "Кт")
        } else {
            ("кредит", "Дт")
        };
        let a = kernel::format_amount_ua(diff.abs());
        state.notice(
            Notice::new(
                AssetsNotice::OpeningUnbalanced,
                format!(
                    "Залишки не збалансовані: {side} більше на {a}. Перевірте капітал (40, 44)"
                ),
            )
            .at("draft.balances"),
        );
        state.notice(
            Notice::new(
                AssetsNotice::Opening00Balance,
                format!("Сальдо рахунку 00 — {a} ({saldo})"),
            )
            .at("draft.balances"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys of a row of the part must be the field names of the document line: the part names
    /// things in the words of the document (one source of the names).
    #[test]
    fn the_row_of_the_part_names_the_fields_of_the_line() {
        let schema = engine::usecase::inline_schema_of::<AssetsPartRow>();
        let mut keys: Vec<String> = schema["properties"]
            .as_object()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        let f = OpeningLine::F;
        let mut line: Vec<String> = [
            f.asset.name(),
            f.commissioned_on.name(),
            f.cost.name(),
            f.accumulated.name(),
            f.tax_cost.name(),
            f.tax_accumulated.name(),
            f.output.name(),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        line.sort();
        assert_eq!(keys, line);
    }

    #[test]
    fn row_paths() {
        assert_eq!(draft_path(2, "cost"), "draft.modules.assets[2].cost");
        assert_eq!(draft_path(0, ""), "draft.modules.assets[0]");
    }

    #[test]
    fn balance_of_00_with_the_assets() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        let mut state = SetupState {
            balance: Some((a("100000"), a("1000000"), a("-900000"))),
            ..SetupState::default()
        };
        use engine::notice::EngineRecordNotice as R;
        state.notice(
            Notice::new(
                R::OpeningUnbalanced,
                "Залишки не збалансовані: кредит більше на 900 000,00. Перевірте капітал (40, 44)",
            )
            .at("draft.balances"),
        );
        state.notice(
            Notice::new(R::Opening00Balance, "Сальдо рахунку 00 — 900 000,00 (Дт)")
                .at("draft.balances"),
        );
        state.notice(
            Notice::new(R::OpeningRegisterMismatch, "Інше попередження").at("draft.balances"),
        );
        rebalance(&mut state, a("1200000"), a("300000"));
        assert_eq!(
            state.balance,
            Some((a("1300000"), a("1300000"), Amount::ZERO))
        );
        assert_eq!(state.warnings.len(), 1);
        assert_eq!(state.warnings[0].message, "Інше попередження");
    }
}
