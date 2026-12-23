//! Fictional companies: a legal form and a coined two-part name from curated roots, unique in the
//! database; a ЄДРПОУ from the block `59…`, the ІПН of a VAT payer, an IBAN and an address
//! ([`super::requisites`], [`super::addresses`]). A ФОП is an individual ([`super::people`]) whose
//! code is the РНОКПП. A coined name can coincide with a real company's; the design accepts this
//! residual risk.

use serde::Serialize;

use super::super::rng::{DemoRng, count_u64, nth_of_permutation};
use super::addresses::{Address, address};
use super::requisites;

/// The legal form of a legal entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Form {
    /// Товариство з обмеженою відповідальністю.
    Tov,
    /// Приватне підприємство.
    Pp,
    /// Приватне акціонерне товариство.
    Prat,
}

impl Form {
    /// The abbreviation in the name (`ТОВ`, `ПП`, `ПрАТ`).
    pub fn short(self) -> &'static str {
        match self {
            Form::Tov => "ТОВ",
            Form::Pp => "ПП",
            Form::Prat => "ПрАТ",
        }
    }

    /// The full name of the form.
    pub fn full(self) -> &'static str {
        match self {
            Form::Tov => "Товариство з обмеженою відповідальністю",
            Form::Pp => "Приватне підприємство",
            Form::Prat => "Приватне акціонерне товариство",
        }
    }
}

/// The first parts of the coined names.
pub const ROOTS: [&str; 40] = [
    "Зерно",
    "Ясно",
    "Злато",
    "Дубо",
    "Липо",
    "Вербо",
    "Клено",
    "Медо",
    "Хлібо",
    "Соле",
    "Сухо",
    "Лісо",
    "Поле",
    "Водо",
    "Світло",
    "Тепло",
    "Мідно",
    "Камено",
    "Срібло",
    "Буро",
    "Синьо",
    "Зелено",
    "Яро",
    "Добро",
    "Дово",
    "Луго",
    "Степо",
    "Гаєво",
    "Росо",
    "Сонце",
    "Вітро",
    "Хмаро",
    "Ниво",
    "Садо",
    "Ткано",
    "Глино",
    "Гончаро",
    "Мірко",
    "Бджоло",
    "Пряно",
];

/// The second parts of the coined names.
pub const ENDINGS: [&str; 40] = [
    "лан",
    "вир",
    "дар",
    "гай",
    "світ",
    "брід",
    "яр",
    "лад",
    "збір",
    "двір",
    "торг",
    "склад",
    "постач",
    "сервіс",
    "трейд",
    "маркет",
    "буд",
    "тех",
    "пром",
    "агро",
    "плин",
    "ліс",
    "дім",
    "край",
    "шлях",
    "ряд",
    "смак",
    "кошик",
    "запас",
    "обрій",
    "вісь",
    "міст",
    "сад",
    "лука",
    "ріг",
    "гоф",
    "стан",
    "клуб",
    "вежа",
    "ринок",
];

/// Distinct coined names (the size of the permutation).
pub const NAMES: usize = ROOTS.len() * ENDINGS.len();

/// A generated legal entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Company {
    pub form: Form,
    /// The coined name without the form («Зернолан»).
    pub short: String,
    pub edrpou: String,
    /// The ІПН when the company is a VAT payer, else empty.
    pub ipn: String,
    pub iban: String,
    pub address: Address,
}

impl Company {
    /// The name on the counterparty card: «ТОВ «Зернолан»».
    pub fn name(&self) -> String {
        format!("{} «{}»", self.form.short(), self.short)
    }

    /// «Товариство з обмеженою відповідальністю «Зернолан»».
    pub fn full_name(&self) -> String {
        format!("{} «{}»", self.form.full(), self.short)
    }
}

/// The coined name of the `n`-th company of `template` (distinct for `n` below [`NAMES`]).
pub fn coined_name(template: &str, n: u32) -> String {
    let i = nth_of_permutation(
        u64::from(n),
        count_u64(NAMES),
        &[template, "demo.companies"],
    );
    // saturate: the demo: an index of the permutation fits usize (below the size of the space)
    let i = usize::try_from(i).unwrap_or(0);
    let (root, ending) = (ROOTS[i % ROOTS.len()], ENDINGS[i / ROOTS.len()]);
    // «Медо» + «агро» → «Медоагро»; the ending keeps its letters
    format!("{root}{ending}")
}

/// The `n`-th company in the database of `template`: a name, ЄДРПОУ and IBAN derived from `n`
/// (distinct for distinct `n`), the ІПН if `vat_payer`, and an address from the stream of `n`.
pub fn company(template: &str, n: u32, form: Form, vat_payer: bool) -> Company {
    let edrpou = requisites::edrpou(n);
    let mut rng = DemoRng::from_key(&[template, "demo.companies.address", &n.to_string()]);
    Company {
        form,
        short: coined_name(template, n),
        ipn: if vat_payer {
            requisites::ipn(&edrpou)
        } else {
            String::new()
        },
        iban: requisites::iban(n),
        address: address(&mut rng),
        edrpou,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn companies_are_unique_and_valid() {
        let mut names = BTreeSet::new();
        let mut codes = BTreeSet::new();
        for n in 0..NAMES as u32 {
            let c = company("demo_trade", n, Form::Tov, n % 2 == 0);
            assert!(names.insert(c.name()), "{}", c.name());
            assert!(codes.insert(c.edrpou.clone()));
            assert_eq!(kernel::requisites::check_edrpou(&c.edrpou), Ok(()));
            assert_eq!(kernel::requisites::check_iban(&c.iban), Ok(()));
            assert_eq!(c.ipn.is_empty(), n % 2 == 1);
        }
        let c = company("demo_trade", 3, Form::Pp, true);
        assert!(c.name().starts_with("ПП «"), "{}", c.name());
        assert!(c.full_name().starts_with("Приватне підприємство «"));
        assert_eq!(&c.ipn[..7], &c.edrpou[..7]);
        let roots: BTreeSet<&str> = ROOTS.iter().copied().collect();
        let endings: BTreeSet<&str> = ENDINGS.iter().copied().collect();
        assert_eq!((roots.len(), endings.len()), (ROOTS.len(), ENDINGS.len()));
    }
}
