//! D05 checks the views of capabilities. A consumer reads another module's document by a marker of
//! its capability (`ByCap<C>`) through the marker's view (`C::View`). So every document type with
//! the capability has every field of the view in its header, with the same kind and reference. The
//! exception is fields the marker names optional (`CapKind::OPTIONAL`): a type may lack them (they
//! read blank) but must not have them with another kind. A type without a field the consumer reads
//! is a `build` error, not a blank read at run time.
//!
//! The markers are those the application registered (`AppBuilder::cap_view`: the core next to its
//! markers, `from_basis::<T, ByCap<C>>()` for a consumer's marker). Each marker is checked on its
//! own: one capability read through several views is checked against each of them.
//!
//! The deal party of a view (its field declared `party(settles)`: `DealView`, `PaidDealView`,
//! `MoneyDocView`, where it is `counterparty`) is the deal party of every type with the capability:
//! the field the type declares `party(…, settles)` is that field. A consumer reads a document's
//! deal through the view, while the core reads it by the role of the field
//! (`document::party::deal_party_id`); a type whose deal party is another field would give the two
//! readers two parties (a purchase whose supplier is not in `counterparty` would be read as a
//! nonresident and drop out of line 10.4 of the VAT return).

use super::{Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::meta::{DocumentTypeMeta, FieldMeta};
use crate::platform::typed::aggregate::{CapView, CapViews};

/// A type that does not fit the view is an error right away (the view is the core's).
pub(crate) const MODE: Mode = Mode::Error;

pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    let Some(views) = b.slot_ref::<CapViews>() else {
        return;
    };
    for (code, entry) in &b.documents {
        for v in views
            .0
            .iter()
            .filter(|v| entry.meta.capabilities.contains(&v.capability))
        {
            for (field, body) in problems(code, &entry.meta, v) {
                out.push(finding(
                    Check::D05,
                    MODE,
                    &entry.meta.module,
                    format!(
                        "document:{code}:cap_view:{}:{}.{field}",
                        v.capability.code(),
                        v.view
                    ),
                    body,
                ));
            }
        }
    }
}

/// The fields of view `v` that the document type lacks, or has with a different kind or reference,
/// each with its message. An optional field may be absent but must not have another kind.
fn problems(code: &str, meta: &DocumentTypeMeta, v: &CapView) -> Vec<(String, String)> {
    let cap = v.capability.code();
    let view = v.view;
    let mut out = Vec::new();
    let fields = (v.fields)();
    for f in &fields {
        match meta.header_field(&f.name) {
            None if v.optional.contains(&f.name.as_str()) => {}
            None => out.push((
                f.name.clone(),
                format!(
                    "тип документа «{code}» має можливість «{cap}»: у шапці немає поля «{}» вигляду «{view}»",
                    f.name
                ),
            )),
            Some(h) if !same(h, f) => out.push((
                f.name.clone(),
                format!(
                    "тип документа «{code}» має можливість «{cap}»: поле «{}» — {}, а вигляд «{view}» читає {}",
                    f.name,
                    kind_of(h),
                    kind_of(f)
                ),
            )),
            Some(_) => {}
        }
    }
    let deal = crate::document::party::deal_field(Some(meta));
    for f in fields
        .iter()
        .filter(|f| f.party.as_ref().is_some_and(|p| p.settles))
        .filter(|f| deal != Some(f.name.as_str()))
    {
        let declared = match deal {
            Some(d) => format!("поле «{d}»"),
            None => "не оголошена".to_string(),
        };
        out.push((
            format!("{}:deal", f.name),
            format!(
                "тип документа «{code}» має можливість «{cap}»: вигляд «{view}» читає сторону угоди з поля «{}», а сторона угоди типу (поле з `party(…, settles)`) — {declared}",
                f.name
            ),
        ));
    }
    out
}

/// Whether the header field has the same kind and reference as the view field.
fn same(header: &FieldMeta, view: &FieldMeta) -> bool {
    header.kind == view.kind && header.ref_type == view.ref_type
}

/// How a finding shows a field's kind: `Ref → «contract»`, `Money`.
fn kind_of(f: &FieldMeta) -> String {
    match &f.ref_type {
        Some(t) => format!("{:?} → «{t}»", f.kind),
        None => format!("{:?}", f.kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cap;
    use crate::accounting::caps::refs::{MoneyPaymentBankDoc, SupplyCustomerPaid};
    use crate::cash::{DealView, HolderKind, MoneyDocView, PaidDealView};
    use crate::settlements::Side;
    use crate::typed::{CapKind, FieldSet};

    fn view_of<C: CapKind>() -> CapView {
        let mut b = AppBuilder::new();
        b.cap_view::<C>();
        let mut views = std::mem::take(&mut b.slot_mut::<CapViews>().0);
        views.remove(0)
    }

    fn texts(code: &str, meta: &DocumentTypeMeta, v: &CapView) -> Vec<String> {
        problems(code, meta, v)
            .into_iter()
            .map(|(_, t)| t)
            .collect()
    }

    #[test]
    fn a_money_document_has_the_fields_of_its_view() {
        let v = view_of::<MoneyPaymentBankDoc>();
        let full = DocumentTypeMeta::new("payment", "Оплата", "Оплати", "test")
            .fields(MoneyDocView::field_metas())
            .capability(Cap::MoneyPayment(HolderKind::Bank));
        assert!(texts("payment", &full, &v).is_empty());
        // The amount missing, the contract a reference to another catalog.
        let fields: Vec<FieldMeta> = MoneyDocView::field_metas()
            .into_iter()
            .filter(|f| f.name != MoneyDocView::F.amount.name())
            .map(|f| {
                if f.name == MoneyDocView::F.contract.name() {
                    FieldMeta::reference(&f.name, &f.label, "deal")
                } else {
                    f
                }
            })
            .collect();
        let broken = DocumentTypeMeta::new("payment", "Оплата", "Оплати", "test").fields(fields);
        let errors = texts("payment", &broken, &v);
        assert_eq!(
            errors,
            [
                "тип документа «payment» має можливість «MONEY_PAYMENT_BANK»: у шапці немає поля «amount» вигляду «MoneyDocView»",
                "тип документа «payment» має можливість «MONEY_PAYMENT_BANK»: поле «contract» — Ref → «deal», а вигляд «MoneyDocView» читає Ref → «contract»",
            ]
        );
    }

    /// A test module: `code` plus the registrations `f`.
    struct M<F: Fn(&mut crate::app::CoreBuilder<'_>)>(&'static str, F);

    impl<F: Fn(&mut crate::app::CoreBuilder<'_>)> crate::app::Module for M<F> {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .of_tests()
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            (self.1)(&mut m.app().core())
        }
    }

    /// A purchase of the module `shop` with the deal party only: no contract. The field is
    /// declared by its code (without the marker of the catalog, which this build lacks).
    fn purchase() -> crate::testing::FnDocument {
        let party = DealView::F.counterparty.name();
        let meta = DocumentTypeMeta::new("shop_purchase", "Закупівля", "Закупівлі", "shop")
            .fields(vec![FieldMeta::reference(
                party,
                "Контрагент",
                "counterparty",
            )])
            .capability(Cap::Supply(Side::Supplier));
        crate::testing::FnDocument::new(meta, |_, _| Ok(crate::document::MovementSet::new()))
    }

    /// The gap the views close («`ByCap<C, V>`»): without them, a consumer reading another module's
    /// document through a view the type lacks would get a blank field at run time. The marker the
    /// consumer names (`from_basis::<T, ByCap<C>>()` registers it, as `Basis::declare` does here)
    /// turns the missing field into a `build` error that names the module that declared the
    /// capability.
    #[test]
    fn a_type_without_a_field_of_the_view_a_consumer_reads_fails_the_build() {
        use crate::typed::{Basis, ByCap};
        let built = AppBuilder::new()
            .module(M("shop", |app| {
                app.document(purchase());
            }))
            .module(M("tax", |app| {
                <ByCap<crate::accounting::caps::refs::SupplySupplierDeal> as Basis>::declare(
                    app.app(),
                );
            }))
            .build();
        let err = match built {
            Err(e) => e.to_string(),
            Ok(_) => panic!("the build must fail"),
        };
        assert!(
            err.contains(
                "D05 [shop] тип документа «shop_purchase» має можливість «SUPPLY_SUPPLIER»: у шапці немає поля «contract» вигляду «DealView»"
            ),
            "{err}"
        );
        // The same type read only as a document (`NoFields`), or with no consumer, gives no
        // finding.
        AppBuilder::new()
            .module(M("shop", |app| {
                app.document(purchase());
            }))
            .module(M("tax", |app| {
                <ByCap<crate::accounting::caps::refs::SupplySupplier> as Basis>::declare(app.app());
            }))
            .build()
            .expect("no view, nothing to check");
    }

    /// The markers of the core (`caps::register_views`) check the types without a consumer: the
    /// purchase lacks the contract of `DealView` and of `PaidDealView`, each marker reports it.
    #[test]
    fn the_markers_of_the_core_check_every_type_with_their_capability() {
        let built = AppBuilder::new()
            .module(M("shop", |app| {
                app.document(purchase());
                crate::accounting::caps::register_views(app);
            }))
            .build();
        let err = match built {
            Err(e) => e.to_string(),
            Ok(_) => panic!("the build must fail"),
        };
        for view in ["PaidDealView", "DealView"] {
            let text = format!(
                "D05 [shop] тип документа «shop_purchase» має можливість «SUPPLY_SUPPLIER»: у шапці немає поля «contract» вигляду «{view}»"
            );
            assert!(err.contains(&text), "{err}");
        }
    }

    /// The deal party a consumer reads through the view (`counterparty`, `party(settles)` on the
    /// view) is the deal party the type declares, the field the core reads by its role
    /// (`deal_party_id`). A purchase whose supplier is in another field, with `counterparty` beside
    /// it, or one that declares no deal party, fails the build: otherwise the VAT return would read
    /// the blank `counterparty` of such a purchase as a nonresident.
    #[test]
    fn the_deal_party_of_the_view_is_the_deal_party_of_the_type() {
        use crate::meta::{PartyMeta, PartyRole};
        let v = view_of::<crate::accounting::caps::refs::SupplySupplierDeal>();
        let (party, contract) = (DealView::F.counterparty.name(), DealView::F.contract.name());
        let purchase = |fields: Vec<FieldMeta>| {
            let meta = DocumentTypeMeta::new("receipt", "Надходження", "Надходження", "test")
                .fields(fields)
                .capability(Cap::Supply(Side::Supplier));
            texts("receipt", &meta, &v)
        };
        let deal_party = |name: &str| {
            FieldMeta::reference(name, "Постачальник", "counterparty")
                .party(PartyMeta::of(PartyRole::SUPPLIER).settles())
        };
        let contract_field = || FieldMeta::reference(contract, "Договір", "contract");
        // The deal party is `counterparty`: fine.
        assert!(purchase(vec![deal_party(party), contract_field()]).is_empty());
        // The supplier in another field, `counterparty` an ordinary reference beside it.
        let other = purchase(vec![
            deal_party("supplier"),
            FieldMeta::reference(party, "Контрагент", "counterparty"),
            contract_field(),
        ]);
        assert_eq!(
            other,
            [
                "тип документа «receipt» має можливість «SUPPLY_SUPPLIER»: вигляд «DealView» читає сторону угоди з поля «counterparty», а сторона угоди типу (поле з `party(…, settles)`) — поле «supplier»"
            ]
        );
        // No deal party at all.
        let none = purchase(vec![
            FieldMeta::reference(party, "Контрагент", "counterparty"),
            contract_field(),
        ]);
        assert_eq!(none.len(), 1, "{none:?}");
        assert!(none[0].ends_with("— не оголошена"), "{none:?}");
    }

    #[test]
    fn a_paid_deal_has_its_party_and_contract_its_bank_account_may_be_absent() {
        let v = view_of::<SupplyCustomerPaid>();
        assert_eq!(v.optional, [PaidDealView::F.bank_account.name()]);
        let deal = |fields: Vec<FieldMeta>| {
            let meta = DocumentTypeMeta::new("sale", "Реалізація", "Реалізації", "test")
                .fields(fields)
                .capability(Cap::Supply(Side::Customer));
            texts("sale", &meta, &v)
        };
        // The party and the contract, no bank account: fine.
        assert!(deal(DealView::field_metas()).is_empty());
        assert!(deal(PaidDealView::field_metas()).is_empty());
        // No contract: an error; a bank account of another catalog: an error.
        let broken: Vec<FieldMeta> = PaidDealView::field_metas()
            .into_iter()
            .filter(|f| f.name != PaidDealView::F.contract.name())
            .map(|f| {
                if f.name == PaidDealView::F.bank_account.name() {
                    FieldMeta::reference(&f.name, &f.label, "cash_desk")
                } else {
                    f
                }
            })
            .collect();
        let errors = deal(broken);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].contains("немає поля «contract»"), "{errors:?}");
        assert!(errors[0].contains("«SUPPLY_CUSTOMER»"), "{errors:?}");
        assert!(errors[1].contains("поле «bankAccount»"), "{errors:?}");
        assert!(errors[1].contains("вигляд «PaidDealView»"), "{errors:?}");
    }
}
