//! The accountant cannot change a classifier card that a pack brought («картки класифікаторів
//! незмінні для бухгалтера»): its code, name and fields come from the set, and the next version of
//! the pack would overwrite a change anyway. The deletion mark can still be set (for a code the
//! organization does not use), and a card the accountant created, with any code, is the
//! accountant's own.

use crate::catalog::{CatalogItem, CatalogItemInput};
use crate::error::{Error, FieldError, Result};

/// The rejection message.
pub const REFUSAL: &str = "Запис класифікатора з пакета довідкових даних; змінити його не можна. \
                           Якщо потрібен інший запис, додайте свій";

/// Rejects a change that `input` makes to the card `stored` of the catalog `catalog_type` when the
/// card belongs to the program (created by «Система») and a reference data set fills the catalog. A
/// save that changes nothing (the form saved as it was) passes.
pub fn refuse_change(
    app: &crate::app::App,
    catalog_type: &str,
    stored: &CatalogItem,
    input: &CatalogItemInput,
) -> Result<()> {
    if stored.created_by != Some(crate::users::SYSTEM_USER)
        || app.reference_set_of_catalog(catalog_type).is_none()
    {
        return Ok(());
    }
    let mut fields = Vec::new();
    if input
        .code
        .as_deref()
        .is_some_and(|c| c.trim() != stored.code)
    {
        fields.push("code".to_string());
    }
    if input
        .name
        .as_deref()
        .is_some_and(|n| n.trim() != stored.name)
    {
        fields.push("name".to_string());
    }
    if input.parent.is_some() && input.parent != stored.parent {
        fields.push("parent".to_string());
    }
    if let Some(data) = &input.data {
        let mut data = data.clone();
        crate::catalog::strip_display(&mut data);
        for (k, v) in &data {
            // saturate: a field missing from the card is empty
            let was = stored.data.get(k).unwrap_or(&serde_json::Value::Null);
            if was != v && !(v.is_null() && !stored.data.contains_key(k)) {
                fields.push(format!("data.{k}"));
            }
        }
    }
    if fields.is_empty() {
        return Ok(());
    }
    Err(Error::Validation {
        messages: fields
            .into_iter()
            .map(|f| FieldError::new(f, REFUSAL))
            .collect(),
    })
}
