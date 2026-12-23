//! Document parties, with their roles as data.
//!
//! * The deal party of a document (the one the settlements are with, along with its contract) is
//!   always the field `counterparty`, both in the header and in a row with its own deal. Its
//!   concrete role is **data**: declared on the field ([`PartyMeta::of`]) or taken from the
//!   operation ([`PartyMeta::by_operation`]; the same `counterparty` of a money document may be a
//!   supplier, a buyer, the Treasury or a participant). Additional parties are named by their role
//!   and are [`PartyMeta::extra`].
//! * [`PartyRole`] is an open set of constants: the kernel provides the shared ones
//!   ([`PartyRole::ENGINE`]), and a module may declare its own
//!   (`pub const X: PartyRole = PartyRole::new(…)`). `App::build` collects every role in the
//!   metadata into one registry (one role per code) and checks the codes (`UPPER_SNAKE_CASE`) and
//!   the operations of `roleByOperation`. The label and the norm of every role are in the glossary.
//! * Field metadata carry `party` ([`PartyMeta`]; `x-party` in the API schema has the same shape):
//!   `{role, roleByOperation, side, settles, extra}`.
//! * **Every party is declared** (there is no fallback rule «a reference without a role is a party
//!   by its name»): every document reference to a counterparty or an employee declares `party(…)`,
//!   either with a role or without one (`party()`: the role follows the contract or the document).
//!   The journal, `doc.list {counterparty}`, the VAT of the core and «на підставі» find the deal
//!   party by `settles` only. The lint `metadata_lint::the_parties_of_the_documents_are_consistent`
//!   rejects a reference to a person without `party`.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::{FieldKind, FieldMeta};

/// The side of settlements a role is on (the dimension `side` of the register `settlements`):
/// the party is our customer or our supplier.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PartySide {
    #[value(code = "CUSTOMER")]
    Customer,
    #[value(code = "SUPPLIER")]
    Supplier,
}

/// A role of a document party: an `UPPER_SNAKE_CASE` code, the label of a field in that role
/// (capitalized, because the client shows it instead of the label of a field whose role follows the
/// operation), the norm the role comes from, and the settlement side, if the role has one.
///
/// The set is open: the kernel declares the shared roles as associated constants
/// ([`PartyRole::ENGINE`]), and a module declares its own as a `const` of its crate. Two roles with
/// one code are an `App::build` error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PartyRole {
    pub code: &'static str,
    pub label: &'static str,
    /// The norm the role comes from; a doubtful one ends with «(перевірити)».
    pub norm: &'static str,
    pub side: Option<PartySide>,
}

impl PartyRole {
    /// A role without a side of settlements.
    pub const fn new(code: &'static str, label: &'static str, norm: &'static str) -> Self {
        PartyRole {
            code,
            label,
            norm,
            side: None,
        }
    }

    /// The role is on this side of settlements.
    pub const fn on(mut self, side: PartySide) -> Self {
        self.side = Some(side);
        self
    }

    /// Покупець: our customer (a sale, a refund to the buyer).
    pub const BUYER: PartyRole = PartyRole::new(
        "BUYER",
        "Покупець",
        "ЦКУ, ст. 655 (договір купівлі-продажу)",
    )
    .on(PartySide::Customer);
    /// Постачальник: our supplier (a purchase, a payment to the supplier).
    pub const SUPPLIER: PartyRole = PartyRole::new(
        "SUPPLIER",
        "Постачальник",
        "ЦКУ, ст. 712 (договір поставки)",
    )
    .on(PartySide::Supplier);
    /// Митниця: the customs office of an import declaration.
    pub const CUSTOMS: PartyRole = PartyRole::new(
        "CUSTOMS",
        "Митниця",
        "Митний кодекс України, ст. 544 (митні органи) (норму ще звіряємо)",
    );
    /// Отримувач: the payee of the amounts withheld from the pay of an employee.
    pub const PAYEE: PartyRole = PartyRole::new(
        "PAYEE",
        "Отримувач",
        "КЗпП, ст. 127, 128 (утримання із заробітної плати) (норму ще звіряємо)",
    );
    /// Орендодавець: the party that lets the property.
    pub const LESSOR: PartyRole = PartyRole::new(
        "LESSOR",
        "Орендодавець",
        "ЦКУ, ст. 759 (договір найму (оренди))",
    );
    /// Орендар: the party that rents the property of the organization.
    pub const LESSEE: PartyRole =
        PartyRole::new("LESSEE", "Орендар", "ЦКУ, ст. 759 (договір найму (оренди))");
    /// Казначейство: the payee of a payment of a tax or a fee to the budget.
    pub const TREASURY: PartyRole = PartyRole::new(
        "TREASURY",
        "Казначейство",
        "Бюджетний кодекс України, ст. 43 (казначейське обслуговування бюджетних коштів) (норму ще звіряємо)",
    );
    /// Учасник: the participant dividends are paid to.
    pub const PARTICIPANT: PartyRole = PartyRole::new(
        "PARTICIPANT",
        "Учасник",
        "Закон № 2275-VIII «Про товариства з обмеженою та додатковою відповідальністю», ст. 26 (виплата дивідендів) (норму ще звіряємо)",
    );
    /// Кредитор: the lender of a loan or a credit the organization received.
    pub const LENDER: PartyRole = PartyRole::new(
        "LENDER",
        "Кредитор",
        "ЦКУ, ст. 1046 (договір позики), ст. 1054 (кредитний договір)",
    );
    /// Позичальник: the borrower of a loan the organization issued.
    pub const BORROWER: PartyRole =
        PartyRole::new("BORROWER", "Позичальник", "ЦКУ, ст. 1046 (договір позики)");
    /// Банк: the bank of a deposit of the organization.
    pub const BANK: PartyRole = PartyRole::new(
        "BANK",
        "Банк",
        "ЦКУ, ст. 1058 (договір банківського вкладу)",
    );
    /// Працівник: the employee paid his salary.
    pub const EMPLOYEE: PartyRole =
        PartyRole::new("EMPLOYEE", "Працівник", "КЗпП, ст. 21 (трудовий договір)");
    /// Підзвітна особа: an employee given money for an expense that they must report on.
    pub const ACCOUNTABLE_PERSON: PartyRole = PartyRole::new(
        "ACCOUNTABLE_PERSON",
        "Підзвітна особа",
        "Положення про ведення касових операцій у національній валюті в Україні, постанова НБУ № 148, розд. I (підзвітна особа) (норму ще звіряємо)",
    );
    /// Винна особа: the individual who repays a shortage or spoilage of assets (Dt 375) in
    /// write-offs of stock, of a shop or of fuel.
    pub const CULPABLE_PERSON: PartyRole = PartyRole::new(
        "CULPABLE_PERSON",
        "Винна особа",
        "Інструкція № 291, субрахунок 375 «Розрахунки за відшкодуванням завданих збитків»; КЗпП, ст. 130 (матеріальна відповідальність працівника) (норму ще звіряємо)",
    );
    /// Матеріально відповідальна особа: the employee who keeps the values of a warehouse, a
    /// store, a commissioned asset and signs for them (`engine::people::mvo`).
    pub const MATERIALLY_RESPONSIBLE: PartyRole = PartyRole::new(
        "MATERIALLY_RESPONSIBLE",
        "Матеріально відповідальна особа",
        "КЗпП, ст. 135-1 (письмовий договір про повну матеріальну відповідальність); Положення про інвентаризацію активів та зобов'язань (наказ Мінфіну від 02.09.2014 № 879), розд. II п. 9, 18 (норму ще звіряємо)",
    );
    /// Член комісії: an employee of the commission that counts the values or assesses them and
    /// signs the list or the act (`engine::people::commission`).
    pub const COMMISSION_MEMBER: PartyRole = PartyRole::new(
        "COMMISSION_MEMBER",
        "Член комісії",
        "Положення про інвентаризацію активів та зобов'язань (наказ Мінфіну від 02.09.2014 № 879), розд. II п. 1 (інвентаризаційна комісія), п. 2.4 (матеріально відповідальна особа не входить до робочої комісії), п. 18 (описи підписують усі члени комісії); Закон № 996-XIV, ст. 9 ч. 2 (норму ще звіряємо)",
    );

    /// The kernel roles, in glossary order.
    pub const ENGINE: &'static [PartyRole] = &[
        PartyRole::BUYER,
        PartyRole::SUPPLIER,
        PartyRole::CUSTOMS,
        PartyRole::PAYEE,
        PartyRole::LESSOR,
        PartyRole::LESSEE,
        PartyRole::TREASURY,
        PartyRole::PARTICIPANT,
        PartyRole::LENDER,
        PartyRole::BORROWER,
        PartyRole::BANK,
        PartyRole::EMPLOYEE,
        PartyRole::ACCOUNTABLE_PERSON,
        PartyRole::CULPABLE_PERSON,
        PartyRole::MATERIALLY_RESPONSIBLE,
        PartyRole::COMMISSION_MEMBER,
    ];
}

/// The catalog of the counterparties: a reference to it is a party of a document.
pub const COUNTERPARTY_CATALOG: &str = "counterparty";
/// The employee catalog; a reference to it is a document party.
pub const EMPLOYEE_CATALOG: &str = "employee";
/// The field name of a document's deal party (always `counterparty`). A «на підставі» declaration
/// (`BaseSide`) uses this name for the deal party of a base, which is found by its role.
pub const DEAL_PARTY_FIELD: &str = "counterparty";
/// The `roleByOperation` key for a blank value of the field the role follows
/// ([`PartyMeta::by_value`]: a blank «Тип причини» on a tax invoice means a buyer that is a VAT
/// payer). An operation field never uses it: a draft without an operation has no role.
pub const BLANK_VALUE: &str = "";

/// A field's party (`FieldMeta.party`, `x-party` in the API schema): its role (declared, set by the
/// operation, or `null`, meaning not declared: it follows the contract or the document), the
/// settlement side of a declared role, and whether it is the deal party (`settles`) or an
/// additional one (`extra`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PartyMeta {
    /// The field's role in every operation (`null` if set by the operation or not declared).
    pub role: Option<String>,
    /// Roles by operation code, for a field shared by several operations (an operation with no role
    /// here gives `null`).
    pub role_by_operation: Option<IndexMap<String, String>>,
    /// The settlement side of [`PartyMeta::role`].
    pub side: Option<PartySide>,
    /// The deal party, the one the settlements are with (`doc.list {counterparty}`, the VAT of the
    /// core, the journal).
    pub settles: bool,
    /// An additional party (a payee of withholdings, a lessor, a culpable person).
    pub extra: bool,
    /// The header field of the operation `roleByOperation` is keyed by. Not serialized.
    #[serde(skip)]
    pub operation_field: Option<String>,
    /// `roleByOperation` is keyed by the values of a field in the party's own row
    /// ([`PartyMeta::by_row_field`]: the side of a row of «Введення залишків»), not by the header
    /// operation. Not serialized: the API gives the role of every row (`<field>$role`, `parties`),
    /// and `x-party.roleByOperation` the roles by value.
    #[serde(skip)]
    pub role_in_row: bool,
    /// `roleByOperation` is keyed by the values of header field `operation_field` of the document
    /// that the header field `via` refers to, not of this document's header ([`PartyMeta::via`]:
    /// the recipient of «Розрахунок коригування» follows the reason type of the tax invoice it
    /// adjusts). Not serialized.
    #[serde(skip)]
    pub via: Option<String>,
    /// The roles of the field with their labels, for the registry of `App::build`. Not
    /// serialized.
    #[serde(skip)]
    #[schemars(skip)]
    pub roles: Vec<PartyRole>,
}

impl PartyMeta {
    /// A party with the same role in every operation.
    pub fn of(role: PartyRole) -> Self {
        PartyMeta {
            role: Some(role.code.to_string()),
            side: role.side,
            roles: vec![role],
            ..PartyMeta::default()
        }
    }

    /// A party whose role follows the operation in the header field `operation_field`
    /// ([`PartyMeta::on`]).
    pub fn by_operation(operation_field: &str) -> Self {
        PartyMeta {
            role_by_operation: Some(IndexMap::new()),
            operation_field: Some(operation_field.to_string()),
            ..PartyMeta::default()
        }
    }

    /// A party of a table row whose role follows the value of field `field` in the same row
    /// ([`PartyMeta::on`], a role by value): the counterparty of a «Розрахунки» row of «Введення
    /// залишків» is the buyer or the supplier, depending on the row's side. In the header this is
    /// the same as [`PartyMeta::by_operation`].
    pub fn by_row_field(field: &str) -> Self {
        PartyMeta {
            role_in_row: true,
            ..PartyMeta::by_operation(field)
        }
    }

    /// A header party whose role follows the value of an enum header field (`field`; for the
    /// operation, use [`PartyMeta::by_operation`]). `role_of`, an exhaustive `match` in the module,
    /// gives the role of each offered value and of the blank one (`None`: no role for that value).
    /// The rest is the same: `roleByOperation` (keyed by value code, the blank one by
    /// [`BLANK_VALUE`]), `<field>$role` / `parties` / `doc.list {partyRole}`. By `reasonType`, the
    /// deal party of «Податкова накладна» is the buyer, or the nonresident supplier for a tax
    /// invoice of type 14 (п. 208.2 ПКУ).
    pub fn by_value<E: crate::typed::FieldEnum>(
        field: crate::typed::FieldId<E, impl Sized>,
        role_of: fn(Option<E>) -> Option<PartyRole>,
    ) -> Self {
        let mut p = PartyMeta::by_operation(field.name());
        if let Some(r) = role_of(None) {
            p = p.on(BLANK_VALUE, r);
        }
        for v in E::ALL.iter().copied() {
            if let Some(r) = role_of(Some(v)) {
                p = p.on(v.code(), r);
            }
        }
        p
    }

    /// Takes the role by value ([`PartyMeta::by_value`]) from a header field of the document that
    /// the header field `field` refers to, not from this document's header. The recipient of
    /// «Розрахунок коригування» is the buyer or, for a tax invoice of type 14 (п. 208.2 ПКУ), the
    /// nonresident supplier, as set by the `reasonType` of the tax invoice it adjusts. A blank
    /// reference (or one to a nonexistent document) gives no role; a document without a value in
    /// the field gives the role of [`BLANK_VALUE`]. `App::build` checks that `field` is a header
    /// reference to a document type that has the value field.
    pub fn via(mut self, field: &str) -> Self {
        self.via = Some(field.to_string());
        self
    }

    /// In the operation `code` the party has the role `role`.
    pub fn on(mut self, code: &str, role: PartyRole) -> Self {
        self.role_by_operation
            .get_or_insert_with(IndexMap::new)
            .insert(code.to_string(), role.code.to_string());
        if self.operation_field.is_none() {
            self.operation_field = Some("operation".to_string());
        }
        if !self.roles.contains(&role) {
            self.roles.push(role);
        }
        self
    }

    /// The deal party (the settlements are with it).
    pub fn settles(mut self) -> Self {
        self.settles = true;
        self
    }

    /// An additional party.
    pub fn extra(mut self) -> Self {
        self.extra = true;
        self
    }

    /// The role code for `operation` (the document's operation code). `None` means a draft without
    /// an operation, or a blank value of the field the role follows, and gives the role of
    /// [`BLANK_VALUE`], if declared.
    pub fn role_code(&self, operation: Option<&str>) -> Option<&str> {
        if let Some(r) = &self.role {
            return Some(r);
        }
        let by_op = self.role_by_operation.as_ref()?;
        by_op
            // saturate: a row without an operation reads the role for the blank value
            .get(operation.unwrap_or(BLANK_VALUE))
            .map(String::as_str)
    }

    /// The codes of the operations whose role is `role` (empty for a static role).
    pub fn operations_of(&self, role: &str) -> Vec<&str> {
        self.role_by_operation
            .iter()
            .flatten()
            .filter(|(_, r)| r.as_str() == role)
            .map(|(op, _)| op.as_str())
            .collect()
    }

    /// Whether the field may have the role `role` (statically or in some operation).
    pub fn may_be(&self, role: &str) -> bool {
        self.role.as_deref() == Some(role) || !self.operations_of(role).is_empty()
    }
}

impl FieldMeta {
    /// The field is a party of the document ([`PartyMeta`]).
    pub fn party(mut self, party: PartyMeta) -> Self {
        self.party = Some(party);
        self
    }
}

/// The application's role registry, by code: the kernel roles and every role in the metadata (an
/// application extension slot, [`resolve`]).
#[derive(Debug, Default)]
pub struct PartyRoles(pub IndexMap<&'static str, PartyRole>);

/// `App::build`: collects the roles of the parties of every document into one registry and checks
/// the declarations: one role per code; codes in `UPPER_SNAKE_CASE`; a party is a reference; at
/// most one deal party in a form (the header, a table part); not both `settles` and `extra`; the
/// operations of `roleByOperation` are values of the operation field they are read from.
pub(crate) fn resolve(app: &mut crate::AppBuilder, errors: &mut Vec<String>) {
    let mut roles: IndexMap<&'static str, PartyRole> = IndexMap::new();
    let mut add = |r: PartyRole, place: &str, errors: &mut Vec<String>| {
        if !crate::codes::is_value_code(r.code) {
            errors.push(format!(
                "{place}: the code of the party role `{}` is not UPPER_SNAKE_CASE",
                r.code
            ));
        }
        match roles.get(r.code) {
            Some(known) if *known != r => errors.push(format!(
                "{place}: the party role `{}` is declared twice, as «{}» and as «{}»: one code — one role",
                r.code, known.label, r.label
            )),
            Some(_) => {}
            None => {
                roles.insert(r.code, r);
            }
        }
    };
    for r in PartyRole::ENGINE {
        add(*r, "engine", errors);
    }
    for (code, e) in &app.documents {
        let header = &e.meta.fields;
        let forms = std::iter::once((None, header.as_slice())).chain(
            e.meta
                .tables
                .iter()
                .map(|t| (Some(t.name.as_str()), t.fields.as_slice())),
        );
        for (table, fields) in forms {
            let form = match table {
                None => format!("document `{code}`"),
                Some(t) => format!("document `{code}`, table `{t}`"),
            };
            let mut deal: Vec<&str> = Vec::new();
            for f in fields {
                let Some(p) = &f.party else { continue };
                let place = format!("{form}: field `{}`", f.name);
                if f.kind != FieldKind::Ref {
                    errors.push(format!(
                        "{place}: a party is a reference, the field is {:?}",
                        f.kind
                    ));
                }
                if p.settles && p.extra {
                    errors.push(format!("{place}: a party is the deal party (`settles`) or an additional one (`extra`), not both"));
                }
                if p.settles {
                    deal.push(&f.name);
                }
                for r in &p.roles {
                    add(*r, &place, errors);
                }
                for code in [&p.role]
                    .into_iter()
                    .flatten()
                    .chain(p.role_by_operation.iter().flat_map(|m| m.values()))
                {
                    if !p.roles.iter().any(|r| r.code == code) {
                        errors.push(format!(
                            "{place}: the party role `{code}` is not a declared role"
                        ));
                    }
                }
                if let Some(by_op) = &p.role_by_operation {
                    // saturate: a party declaration without its own operation field reads
                    // «operation»
                    let op_field = p.operation_field.as_deref().unwrap_or("operation");
                    // A role taken from a field in the party's row: the field is in the same form;
                    // from a field of the document a header reference names: in that document's
                    // header.
                    let referenced = p.via.as_deref().map(|via| {
                        let fields = header
                            .iter()
                            .find(|h| h.name == via && h.kind == FieldKind::Ref)
                            .and_then(|h| h.ref_type.as_deref())
                            .and_then(|t| app.documents.get(t))
                            .map(|d| d.meta.fields.as_slice());
                        (via, fields)
                    });
                    let (owner, which) = match referenced {
                        Some((via, None)) => {
                            errors.push(format!(
                                "{place}: the role follows a field of the document `{via}` refers to, which is not a reference of the header to a document type"
                            ));
                            continue;
                        }
                        Some((_, Some(fields))) => (fields, "the referenced document"),
                        None if p.role_in_row => (fields, "its form"),
                        None => (header.as_slice(), "the header"),
                    };
                    match owner.iter().find(|h| h.name == op_field) {
                        None => errors.push(format!(
                            "{place}: the role follows the field `{op_field}`, which {which} does not have"
                        )),
                        Some(op) => {
                            // saturate: an operation field without values allows none
                            let values = op.enum_values.as_deref().unwrap_or_default();
                            // The blank value of the field ([`PartyMeta::by_value`]).
                            for c in by_op.keys().filter(|c| c.as_str() != BLANK_VALUE) {
                                if !values.is_empty() && !values.iter().any(|v| &v.value == c) {
                                    errors.push(format!(
                                        "{place}: the role of the operation `{c}`, which is not a value of `{op_field}`"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            if deal.len() > 1 {
                errors.push(format!(
                    "{form}: two deal parties (`settles`) {deal:?}: the deal party is one field, the others are additional ones (`extra`)"
                ));
            }
        }
    }
    app.slot_mut::<PartyRoles>().0 = roles;
}

impl crate::App {
    /// The role of a party by its code ([`PartyRoles`]).
    pub fn party_role(&self, code: &str) -> Option<&PartyRole> {
        self.slot::<PartyRoles>().and_then(|r| r.0.get(code))
    }

    /// All roles of the application: the kernel roles first, then the module roles in the order of
    /// their documents.
    pub fn party_roles(&self) -> Vec<PartyRole> {
        self.slot::<PartyRoles>()
            .map(|r| r.0.values().copied().collect())
            // saturate: a build without roles of parties has none
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_party_serializes_with_every_key() {
        let p = PartyMeta::of(PartyRole::BUYER).settles();
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({"role": "BUYER", "roleByOperation": null, "side": "CUSTOMER", "settles": true, "extra": false})
        );
        let p = PartyMeta::by_operation("operation")
            .on("SUPPLIER_PAYMENT", PartyRole::SUPPLIER)
            .on("CUSTOMER_REFUND", PartyRole::BUYER)
            .settles();
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({"role": null, "roleByOperation": {"SUPPLIER_PAYMENT": "SUPPLIER", "CUSTOMER_REFUND": "BUYER"}, "side": null, "settles": true, "extra": false})
        );
        assert_eq!(p.role_code(Some("CUSTOMER_REFUND")), Some("BUYER"));
        assert_eq!(p.role_code(Some("TAX_PAYMENT")), None);
        assert_eq!(p.role_code(None), None);
        assert_eq!(p.operations_of("SUPPLIER"), vec!["SUPPLIER_PAYMENT"]);
        assert!(p.may_be("BUYER") && !p.may_be("LESSOR"));
    }

    #[test]
    fn the_roles_of_the_kernel_are_upper_snake_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for r in PartyRole::ENGINE {
            assert!(crate::codes::is_value_code(r.code), "{}", r.code);
            assert!(seen.insert(r.code), "{}", r.code);
            assert!(
                r.label.starts_with(|c: char| c.is_uppercase()),
                "{}",
                r.label
            );
            assert!(!r.norm.is_empty(), "{}", r.code);
        }
    }
}
