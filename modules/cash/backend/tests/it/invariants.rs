//! Property tests of the module's invariants.

use crate::common::*;
use engine::prelude::*;
use mod_cash::statement::parser;
use proptest::prelude::*;

fn kop(k: i64) -> Amount {
    Amount::from_scaled(k)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// A customer payment is split exactly: debt part = min(debt, payment), the rest is an
    /// advance, and the settlements balance moves by the payment.
    #[test]
    fn payment_split_is_exact(debt in 0i64..=500_000, pay in 1i64..=500_000) {
        let mut f = Fx::new();
        if debt > 0 {
            f.sale("2026-03-01", &kop(debt).to_string());
        }
        let id = f.post(
            "cash.bank_receipt",
            "2026-03-02",
            json!({"counterparty": f.customer, "contract": f.sale, "amount": kop(pay)}),
        );
        let entries = f.t.entry_triples(id);
        // The money entries (Дт 311) add up to the payment. The VAT of the advance (Дт 643 Кт 641)
        // is ≈ advance / 6, within a kopeck because of the two roundings (the VAT of the payment,
        // then the advance's share of it).
        let total: Amount = entries.iter().filter(|(d, _, _)| d == "311").map(|(_, _, a)| *a).sum();
        prop_assert_eq!(total, kop(pay));
        let advance = pay - debt.min(pay);
        let vat643: Amount = entries.iter().filter(|(d, c, _)| d == "643" && c == "641").map(|(_, _, a)| *a).sum();
        prop_assert!((6 * vat643.to_scaled() - advance).abs() <= 6, "VAT {} of the advance {}", vat643, kop(advance));
        let to_361: Amount = entries.iter().filter(|(_, c, _)| c == "361").map(|(_, _, a)| *a).sum();
        let to_681: Amount = entries.iter().filter(|(_, c, _)| c == "681").map(|(_, _, a)| *a).sum();
        prop_assert_eq!(to_361, kop(debt.min(pay)));
        prop_assert_eq!(to_681, kop(pay - debt.min(pay)));
        prop_assert_eq!(f.customer_balance("2026-03-31"), kop(debt - pay));
        let gl = f.t.net(f.org, "361", "2026-03-31") + f.t.net(f.org, "681", "2026-03-31");
        prop_assert_eq!(gl, kop(debt - pay));
    }

    /// Money never goes below zero: an outflow is accepted exactly when the balance covers it,
    /// and the register and the ledger agree with a simple model.
    #[test]
    fn cash_balance_never_negative(ops in prop::collection::vec((any::<bool>(), 1i64..=100_000), 1..10)) {
        let mut f = Fx::new();
        let mut model = 0i64;
        for (incoming, amt) in ops {
            if incoming {
                f.post(
                    "cash.bank_receipt",
                    "2026-03-05",
                    json!({"operation": "OTHER", "corrAccount": "719", "amount": kop(amt)}),
                );
                model += amt;
            } else {
                let doc = f.money(
                    "cash.bank_payment",
                    "2026-03-05",
                    json!({"operation": "BANK_FEE", "amount": kop(amt)}),
                );
                let r = f.t.call("doc.save", json!({"doc": doc, "post": true}));
                if amt <= model {
                    prop_assert!(r.is_ok(), "{:?}", r.err());
                    model -= amt;
                } else {
                    prop_assert_eq!(r.err().map(|e| e.code), Some(1003));
                }
            }
        }
        prop_assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), kop(model));
        prop_assert_eq!(f.t.net(f.org, "311", "2026-03-31"), kop(model));
    }

    /// A statement written in Windows-1251 and in UTF-8 parses to the same documents.
    #[test]
    fn statement_round_trip(
        docs in prop::collection::vec(
            (1u32..=28, 1i64..=10_000_000, "[А-ЯІЇЄҐа-яіїєґ0-9 №«».,;-]{0,60}", "[0-9]{1,6}"),
            1..6,
        )
    ) {
        let mut text = String::from("1CClientBankExchange\nВерсияФормата=1.02\nКодировка=Windows\n");
        for (day, k, purpose, number) in &docs {
            text.push_str(&format!(
                "СекцияДокумент=Платежное поручение\nНомер={number}\nДата={day:02}.03.2026\nСумма={}\n\
                 ПлательщикСчет={CUSTOMER_IBAN}\nПлательщик=ТОВ «Альфа»\nПлательщикОКПО=41000001\n\
                 ПолучательСчет={ORG_IBAN}\nНазначениеПлатежа={purpose}\nКонецДокумента\n",
                kop(*k)
            ));
        }
        text.push_str("КонецФайла\n");
        let (cp1251, _, unmappable) = encoding_rs::WINDOWS_1251.encode(&text);
        prop_assert!(!unmappable);
        let a = parser::parse(&cp1251).unwrap();
        let b = parser::parse(text.as_bytes()).unwrap();
        prop_assert_eq!(&a.encoding, "windows-1251");
        prop_assert_eq!(&b.encoding, "UTF-8");
        prop_assert_eq!(&a.documents, &b.documents);
        prop_assert_eq!(a.documents.len(), docs.len());
        for (d, (day, k, purpose, number)) in a.documents.iter().zip(&docs) {
            prop_assert_eq!(d.amount, kop(*k));
            prop_assert_eq!(&d.number, number);
            prop_assert_eq!(&d.purpose, purpose.trim());
            prop_assert_eq!(d.date, Date::from_ymd_opt(2026, 3, *day).unwrap());
        }
    }
}
