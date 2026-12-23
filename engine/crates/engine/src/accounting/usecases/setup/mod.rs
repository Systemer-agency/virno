//! `setup.*` — drafts of the «Нове підприємство» wizard.

mod balance_tables_get;
mod draft_get;
mod draft_set;
mod preview;
mod profile_default_get;
mod tax_option_list;

pub use balance_tables_get::{BalanceTablesGet, SetupBalanceTables};
pub use draft_get::{SetupDraftGet, SetupDraftGetInput};
pub use draft_set::{SetupDraftSet, SetupDraftSetInput};
pub use preview::{SetupPreview, SetupPreviewInput};
pub use profile_default_get::{ProfileDefaultGet, SetupDefaultsInput, SetupDefaultsOutput};
pub use tax_option_list::{SetupTaxOptions, SetupTaxOptionsInput, TaxOptionList};

use serde_json::{Map, Value, json};

use crate::accounting::setup::model::{VAT_REGIME_COMPONENT, VatRegime};
use crate::accounting::setup::{
    DRAFT_PART_COMPONENT, MODULES_COMPONENT, NEW_COUNTERPARTY_COMPONENT, OrgSetupDraft,
};
use crate::app::{App, CoreBuilder};
use crate::platform::api::openrpc::ApiCatalog;
use crate::platform::api::openrpc::bodies;
use crate::platform::api::openrpc::extensions::Ext;
use crate::usecase::inline_schema_of;

/// Parameter labels of the draft methods.
pub(crate) const LABELS: &[(&str, &str)] =
    &[("key", "Ключ чернетки"), ("draft", "Чернетка майстра")];

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(SetupDraftGet)
        .usecase(SetupDraftSet)
        .usecase(TaxOptionList)
        .usecase(BalanceTablesGet)
        .usecase(ProfileDefaultGet)
        .usecase(SetupPreview);
    ApiCatalog::of(app.app()).schema(DRAFT_PART_COMPONENT, org_setup_draft_part_schema);
    ApiCatalog::of(app.app()).schema(MODULES_COMPONENT, org_setup_modules_schema);
    ApiCatalog::of(app.app()).schema(
        NEW_COUNTERPARTY_COMPONENT,
        org_setup_new_counterparty_schema,
    );
    // `vatRegime` of a row of «Покупці» / «Постачальники»: the codes and the names of the type
    // that reads the row ([`VatRegime`])
    ApiCatalog::of(app.app()).schema(VAT_REGIME_COMPONENT, |_| inline_schema_of::<VatRegime>());
}

/// The details of a new counterparty in the balances that the wizard passes to the catalog.
const PARTY_FIELDS: &[&str] = &[
    "kind",
    "edrpou",
    "country",
    "ipn",
    "vatPayer",
    "vatPayerFrom",
];

/// `OrgSetupDraftPart` ([`crate::accounting::setup::OrgSetupDraftPart`]): the schema of
/// [`OrgSetupDraft`] with nothing required at any level. It is a draft that the wizard keeps step
/// by step (`setup.draft.set` checks its structure and keeps it as it is); `org.create` takes it
/// whole.
pub(crate) fn org_setup_draft_part_schema(_: &App) -> Value {
    /// Removes `required` from the object and from every schema inside it, and allows other keys: a
    /// part keeps the state of the client's wizard as it is (`OrgSetupDraftPart`).
    fn nothing_required(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.remove("required");
                if m.get("additionalProperties") == Some(&Value::Bool(false)) {
                    m.remove("additionalProperties");
                }
                m.values_mut().for_each(nothing_required);
            }
            Value::Array(items) => items.iter_mut().for_each(nothing_required),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
    let mut schema = inline_schema_of::<OrgSetupDraft>();
    nothing_required(&mut schema);
    if let Value::Object(m) = &mut schema {
        m.insert(
            "title".into(),
            json!("Чернетка майстра «Нова організація» (заповнюється частинами)"),
        );
        m.insert(
            "description".into(),
            json!("Стан майстра клієнта, що заповнюється частинами: сервер зберігає його як є (інші ключі — форма клієнта), будову відомих частин перевіряє; суворо, з помилкою на невідомий ключ, чернетку перевіряють org.create і setup.preview"),
        );
    }
    schema
}

/// `OrgSetupModules`: the modules' parts of the draft, each described by the type of the step that
/// reads it ([`crate::platform::setup::SetupPart`]), keyed by the code of the module (so the
/// description does not depend on the order of the modules, D12).
pub(crate) fn org_setup_modules_schema(app: &App) -> Value {
    let module_parts: Map<String, Value> = app
        .setup_steps()
        .iter()
        .filter_map(|s| s.part())
        .map(|part| (part.module().to_string(), part.schema()))
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect();
    json!({
        "type": "object",
        "title": "Частини модулів",
        "description": "Частини модулів: modules.<код модуля>; кожну описує модуль, що її читає",
        "properties": module_parts,
        "additionalProperties": false,
    })
}

/// `OrgSetupNewCounterparty`: a new counterparty in a row of the balances. It holds the details of
/// the build's `counterparty` catalog that the wizard may pass, with their labels and rules; the
/// rest of `data` is kept too.
pub(crate) fn org_setup_new_counterparty_schema(app: &App) -> Value {
    let mut new_party = Map::new();
    new_party.insert(
        "name".into(),
        json!({"type": "string", "title": "Найменування"}),
    );
    if let Some(meta) = app.catalog_meta("counterparty") {
        for name in PARTY_FIELDS {
            if let Some(f) = meta.fields.iter().find(|f| f.name == *name) {
                new_party.insert((*name).to_string(), bodies::field(f));
            }
        }
    }
    json!({
        "type": "object", "title": "Новий контрагент",
        "description": "Новий контрагент: найменування і реквізити довідника counterparty (api.schema {ref: \"catalog:counterparty\"}, data); платнику ПДВ (vatPayer: true) потрібен ipn — помилка поля …counterparty.ipn",
        "required": ["name"], "properties": new_party, "additionalProperties": true,
        (Ext::BodyRef.key()): "catalog:counterparty",
    })
}
