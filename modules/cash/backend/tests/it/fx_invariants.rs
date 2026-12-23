//! Property tests of the exchange difference at settlement. For any sequence of partial payments of
//! a currency debt and any rates on their dates, after every payment the hryvnia balance of 631 (a
//! domestic supplier under a USD contract) equals the `settlements` register, the currency balance
//! equals the remaining debt, and a fully paid debt has no hryvnia balance (П(С)БО 21 п. 7–8).

use crate::common::*;
use engine::prelude::*;
use proptest::prelude::*;

fn kop(k: i64) -> Amount {
    Amount::from_scaled(k)
}

/// Rate with 4 decimals from an integer of ten-thousandths.
fn rate(r: i64) -> String {
    format!("{}.{:04}", r / 10_000, r % 10_000)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    #[test]
    fn settled_currency_debt_has_no_hryvnia_left(
        // Debt in cents of USD and its booking rate.
        debt in 1_000i64..=1_000_000,
        book in 380_000i64..=450_000,
        // Up to four payments: share of the remaining debt (‰) and the rate of the day.
        payments in prop::collection::vec((1i64..=1000, 380_000i64..=450_000), 1..5),
    ) {
        let mut f = Fx::new();
        let usd = f.t.currency("USD");
        let usd_acc = f.t.catalog(
            "bank_account",
            "Валютний рахунок USD",
            json!({"org": f.org, "iban": USD_IBAN, "currency": usd}),
        );
        f.t.set_rate("USD", "2026-02-01", &rate(book));
        let contract = f.t.catalog(
            "contract",
            "Контракт USD",
            json!({"org": f.org, "counterparty": f.supplier, "kind": "PURCHASE", "currency": usd, "vatMode": "NONE"}),
        );
        let (org, supplier) = (f.org, f.supplier);
        // 100 000 USD on the account, the debt booked at the booking rate
        f.t.post_doc(
            "opening_balance",
            org,
            "2026-02-28",
            json!({}),
            json!({"cash": [{"kind": "BANK", "bankAccount": usd_acc, "currency": usd,
                             "curAmount": "100000", "amount": kop(100_000 * book / 100).to_string()}]}),
        );
        let book_uah = kernel::FxRate::entered(kernel::Currency::USD, rate(book).parse().unwrap())
            .unwrap()
            .convert(kernel::CurAmount::new(kop(debt), kernel::Currency::USD))
            .unwrap();
        f.t.post_doc(
            "trade.purchase_receipt",
            org,
            "2026-03-01",
            json!({"counterparty": supplier, "contract": contract,
                   "amount": book_uah.to_string(), "curAmount": kop(debt).to_string()}),
            json!({}),
        );
        let mut left = debt;
        for (i, (share, r)) in payments.iter().enumerate() {
            if left == 0 {
                break;
            }
            let day = format!("2026-03-{:02}", 2 + i);
            f.t.set_rate("USD", &day, &rate(*r));
            // The last payment settles the rest.
            let pay = if i + 1 == payments.len() { left } else { (left * share / 1000).max(1) };
            f.post(
                "cash.bank_payment",
                &day,
                json!({"bankAccount": usd_acc, "operation": "SUPPLIER_PAYMENT",
                       "counterparty": supplier, "contract": contract,
                       "amount": kop(pay).to_string(), "purpose": "Payment"}),
            );
            left -= pay;
            let ledger = f.t.read(|ctx| {
                ctx.account_balance(
                    &org,
                    &AccountQuery::new("631").by_currency(),
                    MomentBound::end_of_day(engine::testing::date(&day)),
                )
            });
            let (uah, cur) = ledger
                .first()
                .map(|r| (r.net(), r.cur().map_or(Amount::ZERO, |c| c.amount())))
                .unwrap_or((Amount::ZERO, Amount::ZERO));
            let reg = |res: &str| {
                f.reg(
                    "settlements",
                    DimFilter::new().eq("counterparty", supplier).eq("contract", contract),
                    res,
                    &day,
                )
            };
            // The register follows the ledger in hryvnias and in currency.
            prop_assert_eq!(-uah, reg("amount"));
            prop_assert_eq!(-cur, reg("curAmount"));
            prop_assert_eq!(-cur, kop(left));
            if left == 0 {
                prop_assert_eq!(uah, Amount::ZERO);
            }
        }
    }
}
