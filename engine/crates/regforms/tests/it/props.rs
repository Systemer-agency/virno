//! Properties of the pure functions: file names, periods, numbers, encoding, ZIP, formatting.

use chrono::NaiveDate;
use proptest::prelude::*;
use regforms::TaxPeriodKind;
use regforms::filename::FileName;
use regforms::period::ReportPeriod;
use regforms::values::{FieldType, FieldValue, format};
use regforms::xsd::Num;
use regforms::{cp1251, round_uah, to_units, zip};
use rust_decimal::Decimal;

const LETTERS: &[char] = &[
    'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Є', 'Ж', 'З', 'И', 'І', 'К', 'Л', 'М', 'Н', 'О', 'П', 'Р', 'С',
    'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ю', 'Я',
];

fn tin() -> impl Strategy<Value = String> {
    prop_oneof![
        "[1-9][0-9]{7}",
        "[1-9][0-9]{9}",
        (0..LETTERS.len(), 0..LETTERS.len(), 0u32..1_000_000)
            .prop_map(|(a, b, n)| format!("{}{}{n:06}", LETTERS[a], LETTERS[b])),
    ]
}

fn period() -> impl Strategy<Value = ReportPeriod> {
    (2000i32..2099, 0u8..5, 1u32..=12).prop_map(|(y, k, m)| {
        let month = kernel::Period::new(y, m).unwrap();
        let y = month.year_of();
        match k {
            0 => ReportPeriod::month(month),
            1 => ReportPeriod::quarter_of(month),
            2 => ReportPeriod::half_year(y),
            3 => ReportPeriod::nine_months(y),
            _ => ReportPeriod::year(y),
        }
    })
}

proptest! {
    #[test]
    fn file_name_round_trips(
        tin in tin(),
        sti in prop::sample::select(vec![2650u32, 2651, 3100, 101, 2010]),
        stan in 1u32..=3,
        doc_type in 0u32..=99,
        cnt in 1u32..=9_999_999,
        p in period(),
    ) {
        let f = FileName {
            c_reg: sti / 100,
            c_raj: sti % 100,
            tin: tin.clone(),
            c_doc: "J02".into(),
            c_doc_sub: "001".into(),
            c_doc_ver: 26,
            c_doc_stan: stan,
            c_doc_type: doc_type,
            c_doc_cnt: cnt,
            period_type: u32::from(p.kind().code()),
            period_month: p.end().month(),
            period_year: p.year_of().get(),
            c_sti_orig: sti,
        };
        let name = f.render().unwrap();
        prop_assert_eq!(name.chars().count(), 47);
        let back = FileName::parse(&name).unwrap();
        // A numeric TIN comes back zero-padded to 10.
        let expected_tin = if tin.chars().all(|c| c.is_ascii_digit()) { format!("{tin:0>10}") } else { tin };
        prop_assert_eq!(back.tin.clone(), expected_tin);
        prop_assert_eq!(FileName { tin: f.tin.clone(), ..back }, f);
    }

    #[test]
    fn period_string_round_trips(p in period()) {
        prop_assert_eq!(ReportPeriod::parse(&p.to_string()).ok(), Some(p));
        prop_assert_eq!(
            ReportPeriod::from_codes(p.kind().code(), p.end().month(), p.year_of().get()),
            Some(p)
        );
        prop_assert!(p.first_day() <= p.last_day());
        if p.kind() != TaxPeriodKind::Month && p.kind() != TaxPeriodKind::Quarter {
            prop_assert_eq!(p.first_day(), NaiveDate::from_ymd_opt(p.year_of().get(), 1, 1).unwrap());
        }
    }

    #[test]
    fn exact_numbers_order_like_decimals(a in -10_000_000_000i64..10_000_000_000, b in -10_000_000_000i64..10_000_000_000, sa in 0u32..6, sb in 0u32..6) {
        let da = Decimal::new(a, sa);
        let db = Decimal::new(b, sb);
        let na = Num::parse(&da.to_string()).unwrap();
        let nb = Num::parse(&db.to_string()).unwrap();
        prop_assert_eq!(na.cmp(&nb), da.cmp(&db));
    }

    #[test]
    fn kopecks_always_have_two_decimals(cents in -100_000_000_000_i64..100_000_000_000) {
        let d = Decimal::new(cents, 2);
        let s = format(&FieldValue::Number(d), FieldType::Kop).unwrap().unwrap();
        let (_, frac) = s.split_once('.').unwrap();
        prop_assert_eq!(frac.len(), 2);
        prop_assert_eq!(s.parse::<Decimal>().unwrap(), d);
    }

    #[test]
    fn whole_hryvnias_accept_only_integers(cents in -100_000_000_000_i64..100_000_000_000) {
        let d = Decimal::new(cents, 2);
        let r = format(&FieldValue::Number(d), FieldType::IntUah);
        prop_assert_eq!(r.is_ok(), cents % 100 == 0);
        // After round_uah it is always accepted and differs by at most 0.50.
        let rounded = round_uah(d);
        prop_assert!(format(&FieldValue::Number(rounded), FieldType::IntUah).is_ok());
        prop_assert!((rounded - d).abs() <= Decimal::new(50, 2));
    }

    #[test]
    fn thousands_step_is_respected(cents in -100_000_000_000_i64..100_000_000_000) {
        let d = Decimal::new(cents, 2);
        let t1 = to_units(d, Decimal::from(100));
        prop_assert!(t1.normalize().scale() <= 1);
        prop_assert!(format(&FieldValue::Number(t1), FieldType::Thousand1).is_ok());
        prop_assert!((t1 * Decimal::from(1000) - d).abs() <= Decimal::from(50));
        let t0 = to_units(d, Decimal::from(1000));
        prop_assert!(t0.normalize().scale() == 0);
        prop_assert!((t0 * Decimal::from(1000) - d).abs() <= Decimal::from(500));
    }

    #[test]
    fn prepared_text_encodes_and_decodes_back(s in "\\PC{0,40}") {
        match cp1251::prepare(&s) {
            Ok(t) => {
                let bytes = cp1251::encode(&t);
                let (back, _, err) = encoding_rs::WINDOWS_1251.decode(&bytes);
                prop_assert!(!err);
                prop_assert_eq!(back.as_ref(), t.as_str());
            }
            Err(bad) => prop_assert!(!bad.is_empty()),
        }
    }

    #[test]
    fn zip_round_trips(files in prop::collection::vec(("[A-Z0-9]{1,12}\\.xml", prop::collection::vec(any::<u8>(), 0..300)), 1..5)) {
        let d = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let z = zip::write(&files, d).unwrap();
        prop_assert_eq!(zip::read(&z).unwrap(), files);
    }
}
