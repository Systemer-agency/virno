//! Defines [`ExtRow`], what [`super::Extension::fill`] writes: the extension's own fields and
//! tables on the target object, and the blank owner fields it declares in `FILLS`.

use std::marker::PhantomData;

use super::{Extension, OwnerFields, Subject, Target};
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::posting::PostingReads;
use crate::typed::{FieldId, FieldSet, FieldValue, TableId, TypedRow};

type SubjectOf<E> = <<E as Extension>::On as Target>::Subject;

/// The target object as [`super::Extension::fill`] writes it: only the fields of `E::Fields` and
/// the tables of `E::Tables`, which the types enforce (`FieldId<T, E::Fields>`,
/// `TableId<R, E::Tables>`: a field of another structure does not compile), and the owner fields of
/// `E::FILLS` when they are blank. An owner field outside `FILLS` is an internal error naming the
/// extension (the engine remembers the misuse even if the module drops the error).
///
/// ```compile_fail,E0308
/// use engine::extension::{ExtRow, Extension, Of};
/// use engine::kinds::Counterparty;
/// use engine::core_catalogs::CounterpartyData;
/// use engine::typed::{CatalogFields, NoTables};
///
/// #[derive(CatalogFields, Debug, Clone, PartialEq)]
/// pub struct Own {
///     #[field(label = "Своє")]
///     pub own: Option<String>,
/// }
///
/// pub struct OnCounterparty;
///
/// impl Extension for OnCounterparty {
///     type On = Of<Counterparty>;
///     type Fields = Own;
///     type Tables = NoTables;
/// }
///
/// fn wrong(ext: &mut ExtRow<'_, OnCounterparty>) {
///     // a field of the owner is not a field of the extension (a derived field)
///     ext.write(CounterpartyData::F.address, "вул. Хрещатик, 1".to_string());
/// }
/// ```
pub struct ExtRow<'s, E: Extension> {
    subject: &'s mut SubjectOf<E>,
    pub(super) misuse: Vec<String>,
    _e: PhantomData<fn() -> E>,
}

impl<'s, E: Extension> ExtRow<'s, E> {
    pub(super) fn new(subject: &'s mut SubjectOf<E>) -> Self {
        ExtRow {
            subject,
            misuse: Vec::new(),
            _e: PhantomData,
        }
    }

    fn refuse(&mut self, problem: String) -> Error {
        let e = super::hooks::misuse(std::any::type_name::<E>(), std::slice::from_ref(&problem));
        self.misuse.push(problem);
        e
    }

    /// The value of the extension's own field, `None` if blank (a malformed value is the error of
    /// reading it).
    // surface: The value of the extension's own field
    pub fn read<T: FieldValue>(&self, field: FieldId<T, E::Fields>) -> Result<Option<T>> {
        TypedRow::read(self.subject.head(), field)
    }

    /// Sets the extension's own field (a value equal to the stored one keeps the stored JSON).
    // surface: Sets the extension's own field (a value equal to the stored one keeps the stored
    // JSON)
    pub fn write<T: FieldValue>(&mut self, field: FieldId<T, E::Fields>, value: T) {
        self.subject.head_mut().write(field, value);
    }

    /// Sets the extension's own field; `None` removes a filled value.
    // surface: Sets the extension's own field; `None` removes a filled value
    pub fn write_opt<T: FieldValue>(&mut self, field: FieldId<T, E::Fields>, value: Option<T>) {
        self.subject.head_mut().write_opt(field, value);
    }

    /// Removes the extension's own field.
    // surface: Removes the extension's own field
    pub fn unset<T: ?Sized>(&mut self, field: FieldId<T, E::Fields>) {
        self.subject.head_mut().unset(field);
    }

    /// Whether the extension's own field is blank (missing, `null`, spaces).
    // surface: Whether the extension's own field is blank (missing, `null`, spaces)
    pub fn blank_at<T: ?Sized>(&self, field: FieldId<T, E::Fields>) -> bool {
        self.subject.head().blank_at(field)
    }

    /// The rows of the extension's own table part; a missing table (or `null`) has none. If a table
    /// of a card is not a list, or a row is not a set of fields, the result is `Error::Validation`
    /// with the same texts and paths as the check on card save («Права на щорічні додаткові
    /// відпустки, рядок 1: очікується набір полів» on `data.vacationRights[0]`, ««…»: очікується
    /// список рядків» on `data.vacationRights`). No row is ever left out: a `fill` that writes the
    /// rows back ([`Self::set_rows`]) would save the card without the row the check rejects
    /// (`engine/tests/it/extension_rows.rs`). Propagate the error with `?`: its path is a table of
    /// the extension, so `fill` may return it.
    ///
    /// A table of another structure does not compile (only `TableId<R, E::Tables>`):
    ///
    /// ```compile_fail,E0308
    /// use engine::extension::{ExtRow, Extension, Of};
    /// use engine::kinds::Counterparty;
    /// use engine::prelude::*;
    /// use engine::typed::{DocFields, DocTables, NoFields};
    ///
    /// #[derive(DocFields, Debug, Clone, PartialEq)]
    /// pub struct Line {
    ///     #[field(label = "Текст")]
    ///     pub text: Option<String>,
    /// }
    ///
    /// #[derive(DocTables, Debug, Clone, PartialEq)]
    /// pub struct Own {
    ///     #[table(label = "Свої")]
    ///     pub own: Vec<Line>,
    /// }
    ///
    /// #[derive(DocTables, Debug, Clone, PartialEq)]
    /// pub struct Other {
    ///     #[table(label = "Чужі")]
    ///     pub other: Vec<Line>,
    /// }
    ///
    /// pub struct OnCounterparty;
    ///
    /// impl Extension for OnCounterparty {
    ///     type On = Of<Counterparty>;
    ///     type Fields = NoFields;
    ///     type Tables = Own;
    /// }
    ///
    /// fn wrong(ext: &ExtRow<'_, OnCounterparty>) -> Result<Vec<Row>> {
    ///     // a table of another structure (another extension of the same card)
    ///     ext.rows(Other::F.other)
    /// }
    /// ```
    // surface: The rows of the extension's own table part
    pub fn rows<R>(&self, table: TableId<R, E::Tables>) -> Result<Vec<Row>> {
        self.subject.rows(table.name(), table.label())
    }

    /// The rows of the extension's own table part ([`Self::rows`]) with their drafts by the row
    /// structure (every field may be blank). A malformed value is rejected with the path and label
    /// of its row as the object names them (`data.vacationRights[0].kind`, «Права на щорічні
    /// додаткові відпустки, рядок 1: …»), all of them at once. It is an error in the value the user
    /// typed, so the save returns it as 1001 with the other field errors, not as a message on a
    /// bare key outside the extension's declaration (an internal error).
    // surface: The rows of the extension's own table part with their drafts
    pub fn row_drafts<R: FieldSet>(
        &self,
        table: TableId<R, E::Tables>,
    ) -> Result<Vec<(Row, R::Draft)>> {
        let rows = self.rows(table)?;
        let path = format!("{}{}", <SubjectOf<E> as Subject>::PREFIX, table.name());
        let mut problems = Vec::new();
        let mut out = Vec::with_capacity(rows.len());
        for (i, row) in rows.into_iter().enumerate() {
            let mut row_problems = Vec::new();
            let draft = R::read_draft_from(&row, &mut row_problems);
            problems.extend(crate::typed::__private::in_row(
                &path,
                table.label(),
                i,
                row_problems,
            ));
            out.push((row, draft));
        }
        Error::check(problems)?;
        Ok(out)
    }

    /// Replaces the rows of the extension's own table part. It takes only sets of fields ([`Row`]),
    /// so any other row does not compile, and only a table of `E::Tables`:
    ///
    /// ```compile_fail,E0308
    /// use engine::extension::{ExtRow, Extension, Of};
    /// use engine::kinds::Counterparty;
    /// use engine::prelude::*;
    /// use engine::typed::{DocFields, DocTables, NoFields};
    ///
    /// #[derive(DocFields, Debug, Clone, PartialEq)]
    /// pub struct Line {
    ///     #[field(label = "Текст")]
    ///     pub text: Option<String>,
    /// }
    ///
    /// #[derive(DocTables, Debug, Clone, PartialEq)]
    /// pub struct Own {
    ///     #[table(label = "Свої")]
    ///     pub own: Vec<Line>,
    /// }
    ///
    /// pub struct OnCounterparty;
    ///
    /// impl Extension for OnCounterparty {
    ///     type On = Of<Counterparty>;
    ///     type Fields = NoFields;
    ///     type Tables = Own;
    /// }
    ///
    /// fn wrong(ext: &mut ExtRow<'_, OnCounterparty>) {
    ///     // a row that is not a set of fields
    ///     ext.set_rows(Own::F.own, vec![json!("рядок")]);
    /// }
    /// ```
    ///
    /// ```compile_fail,E0308
    /// use engine::extension::{ExtRow, Extension, Of};
    /// use engine::kinds::Counterparty;
    /// use engine::prelude::*;
    /// use engine::typed::{DocFields, DocTables, NoFields};
    ///
    /// #[derive(DocFields, Debug, Clone, PartialEq)]
    /// pub struct Line {
    ///     #[field(label = "Текст")]
    ///     pub text: Option<String>,
    /// }
    ///
    /// #[derive(DocTables, Debug, Clone, PartialEq)]
    /// pub struct Own {
    ///     #[table(label = "Свої")]
    ///     pub own: Vec<Line>,
    /// }
    ///
    /// #[derive(DocTables, Debug, Clone, PartialEq)]
    /// pub struct Other {
    ///     #[table(label = "Чужі")]
    ///     pub other: Vec<Line>,
    /// }
    ///
    /// pub struct OnCounterparty;
    ///
    /// impl Extension for OnCounterparty {
    ///     type On = Of<Counterparty>;
    ///     type Fields = NoFields;
    ///     type Tables = Own;
    /// }
    ///
    /// fn wrong(ext: &mut ExtRow<'_, OnCounterparty>) {
    ///     // a table of another structure
    ///     ext.set_rows(Other::F.other, Vec::new());
    /// }
    /// ```
    // surface: Replaces the rows of the extension's own table part
    pub fn set_rows<R>(&mut self, table: TableId<R, E::Tables>, rows: Vec<Row>) {
        self.subject.set_rows(table.name(), rows);
    }

    /// Removes the extension's own table part (a table the extension maintains itself, such as the
    /// history of a fixed asset's estimates, may have no rows at all). It takes only a table of
    /// `E::Tables`:
    ///
    /// ```compile_fail,E0308
    /// use engine::extension::{ExtRow, Extension, Of};
    /// use engine::kinds::Counterparty;
    /// use engine::prelude::*;
    /// use engine::typed::{DocFields, DocTables, NoFields};
    ///
    /// #[derive(DocFields, Debug, Clone, PartialEq)]
    /// pub struct Line {
    ///     #[field(label = "Текст")]
    ///     pub text: Option<String>,
    /// }
    ///
    /// #[derive(DocTables, Debug, Clone, PartialEq)]
    /// pub struct Own {
    ///     #[table(label = "Свої")]
    ///     pub own: Vec<Line>,
    /// }
    ///
    /// #[derive(DocTables, Debug, Clone, PartialEq)]
    /// pub struct Other {
    ///     #[table(label = "Чужі")]
    ///     pub other: Vec<Line>,
    /// }
    ///
    /// pub struct OnCounterparty;
    ///
    /// impl Extension for OnCounterparty {
    ///     type On = Of<Counterparty>;
    ///     type Fields = NoFields;
    ///     type Tables = Own;
    /// }
    ///
    /// fn wrong(ext: &mut ExtRow<'_, OnCounterparty>) {
    ///     // a table of another structure
    ///     ext.unset_rows(Other::F.other);
    /// }
    /// ```
    // surface: Removes the extension's own table part (a table the extension maintains itself, such
    // as the history of a fixed asset's estimates, may have no rows at all)
    pub fn unset_rows<R>(&mut self, table: TableId<R, E::Tables>) {
        self.subject.unset_rows(table.name());
    }

    /// Puts the value of the **stored** card back into an owner field that `E::FILLS` names and
    /// whose value the extension computes on read ([`super::Values::owner_value`]), so that a save
    /// does not store the value the card showed. The stored value is the fallback for the dates the
    /// computation does not cover (the tax status of an organization). The engine reads the stored
    /// card itself, so the extension never writes its own value into an owner field. If the card is
    /// not stored yet, or the stored card has no such field, the field stays as the request gave
    /// it. A field outside `FILLS`, or a document, is an internal error.
    ///
    /// **Only the core may call it** (`pub(crate)`). It drops the request's value silently, so a
    /// module extension that had it could make a filled field of a core card read-only without the
    /// accountant knowing, the opposite of what `FILLS` promises a module. A module writes no owner
    /// field (a dependent value of an owner field is a derived field);
    /// `engine-seal/tests/seal_ui/extension_keep_stored.rs` enforces this.
    pub(crate) fn keep_stored<T: ?Sized>(
        &mut self,
        r: &dyn PostingReads,
        owner_field: FieldId<T, OwnerFields<E>>,
    ) -> Result<()> {
        let name = owner_field.name();
        if !E::FILLS.iter().any(|f| f.name() == name) {
            return Err(self.refuse(format!(
                "поле власника «{name}» не назване в FILLS розширення"
            )));
        }
        let Some(stored) = self.subject.stored_head(r) else {
            return Err(self.refuse(format!(
                "у документа немає обчислюваних полів власника («{name}»)"
            )));
        };
        if let Some(value) = stored?.and_then(|mut data| data.remove(name)) {
            self.subject.head_mut().insert(name.to_string(), value);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    //! Only the core may call `keep_stored` (`pub(crate)`), so it is tested here, on the `ExtRow`
    //! of an extension over a core card. If a module of this crate registered the extension, it
    //! would be D06 «its own type»; the core's extension, `TaxStatusOnCard`, is of its own type.
    use serde_json::{Value, json};

    use super::ExtRow;
    use crate::accounting::people::person::{Person, PersonData};
    use crate::catalog::CatalogItem;
    use crate::extension::{Extension, Of, TargetField};
    use crate::testing::TestApp;
    use crate::typed::{NoFields, NoTables};

    /// Computes a person's phone on read (`FILLS`), the way the tax status on an organization card
    /// is computed.
    struct KeepsPhone;

    impl Extension for KeepsPhone {
        type On = Of<Person>;
        type Fields = NoFields;
        type Tables = NoTables;
        const FILLS: &'static [TargetField<Of<Person>>] =
            &[TargetField::owner(PersonData::F.phone)];
    }

    /// Saves a new person with a phone (`None` saves one without a phone) and returns the stored
    /// card.
    fn stored_person(t: &mut TestApp, phone: Option<&str>) -> CatalogItem {
        let mut data = json!({
            "lastName": "Петренко", "firstName": "Петро", "noRnokpp": true, "passport": "КК000001"
        });
        if let Some(p) = phone {
            data["phone"] = json!(p);
        }
        let saved = t.ok(
            "catalog.save",
            json!({"type": "person", "item": {"name": "Петренко Петро", "data": data}}),
        );
        let id = kernel::Id::parse(saved["id"].as_str().expect("id")).expect("id");
        t.read(|ctx| ctx.catalog_item(&id))
    }

    /// `keep_stored` of the phone over `item` with the phone `phone` of the request.
    fn kept(t: &TestApp, mut item: CatalogItem, phone: &str) -> (crate::Result<()>, Value) {
        item.data.insert("phone".into(), json!(phone));
        let result = t.read(|ctx| {
            let mut row = ExtRow::<KeepsPhone>::new(&mut item);
            Ok(row.keep_stored(ctx, PersonData::F.phone))
        });
        (
            result,
            item.data.get("phone").cloned().unwrap_or(Value::Null),
        )
    }

    #[test]
    fn an_extension_keeps_the_stored_value_of_a_field_it_computes() {
        let mut t = TestApp::new();
        // A stored card: the stored value comes back and the request's value is gone.
        let stored = stored_person(&mut t, Some("+380440000001"));
        let (r, phone) = kept(&t, stored.clone(), "+380440000002");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(phone, json!("+380440000001"));
        // A stored card without the field: the field as the request gave it.
        let bare = stored_person(&mut t, None);
        let (r, phone) = kept(&t, bare, "+380440000003");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(phone, json!("+380440000003"));
        // A card not stored yet: the field as the request gave it.
        let mut new = stored.clone();
        new.id = kernel::Id::new();
        let (r, phone) = kept(&t, new, "+380440000004");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(phone, json!("+380440000004"));
        // A field outside FILLS: an internal error naming the extension.
        let mut item = stored;
        let e = t
            .read(|ctx| {
                let mut row = ExtRow::<KeepsPhone>::new(&mut item);
                Ok(row.keep_stored(ctx, PersonData::F.passport))
            })
            .expect_err("outside FILLS");
        let text = e.to_string();
        assert!(
            text.contains("KeepsPhone") && text.contains("passport"),
            "{text}"
        );
    }
}
