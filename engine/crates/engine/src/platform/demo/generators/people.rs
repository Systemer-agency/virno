//! Fictional people: unique full names in Ukrainian, an explicit sex, a birth date in the age range
//! of the role, a РНОКПП that encodes both ([`super::requisites::rnokpp`]), a phone in the
//! fictional block `+38044555xxxx` and an e-mail at `example.com`. Nothing is taken from real
//! people, though a full name can still coincide with a real one, as the names in the story can (a
//! residual risk the design accepts).

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::rng::{DemoRng, count_u64, nth_of_permutation};

/// A person's sex (the card `person`: `MALE` / `FEMALE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Sex {
    Male,
    Female,
}

impl Sex {
    /// The value of the `sex` field of the card `person`.
    pub fn code(self) -> &'static str {
        match self {
            Sex::Male => "MALE",
            Sex::Female => "FEMALE",
        }
    }
}

/// A generated person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub last_name: String,
    pub first_name: String,
    pub middle_name: String,
    pub sex: Sex,
    pub birth_date: NaiveDate,
    pub rnokpp: String,
    pub phone: String,
    pub email: String,
}

impl Person {
    /// The person's name as a value object ([`kernel::PersonName`]): the demo and the cards share
    /// one rule for the full and the short name.
    pub fn name(&self) -> kernel::PersonName {
        kernel::PersonName::new(&self.last_name, &self.first_name, &self.middle_name)
    }

    /// The card name, «Прізвище Ім'я По батькові» ([`kernel::PersonName::full`]).
    pub fn full_name(&self) -> String {
        self.name().full()
    }

    /// The card data for the core catalog `person`.
    pub fn card(&self) -> Value {
        json!({"lastName": self.last_name, "firstName": self.first_name,
               "middleName": self.middle_name, "sex": self.sex.code(),
               "birthDate": self.birth_date, "rnokpp": self.rnokpp,
               "phone": self.phone, "email": self.email})
    }
}

/// The number of names of one sex: `surnames × first names × patronymics`.
fn space() -> u64 {
    count_u64(SURNAMES.len() * MALE_NAMES.len() * PATRONYMICS.len())
}

/// Distinct full names of one sex (the size of the permutation).
pub const NAMES_PER_SEX: usize = SURNAMES.len() * MALE_NAMES.len() * PATRONYMICS.len();

/// The `n`-th person in the database: the `n`-th name of the permutation for the sex (distinct for
/// distinct `n` of one sex below [`NAMES_PER_SEX`]), born so that the age on `on` is in `ages`
/// (inclusive), with the РНОКПП, phone and e-mail of `n`. `template` keys the permutation, so two
/// templates give different people.
pub fn person(
    template: &str,
    n: u32,
    sex: Sex,
    on: NaiveDate,
    ages: std::ops::RangeInclusive<u32>,
) -> Person {
    let sex_key = sex.code();
    let i = nth_of_permutation(u64::from(n), space(), &[template, "demo.people", sex_key]);
    // saturate: the demo: an index of the permutation fits usize (below the size of the space)
    let i = usize::try_from(i).unwrap_or(0);
    let (s, rest) = (i % SURNAMES.len(), i / SURNAMES.len());
    let (f, p) = (rest % MALE_NAMES.len(), rest / MALE_NAMES.len());
    let (last, first, middle) = match sex {
        Sex::Male => (SURNAMES[s].0, MALE_NAMES[f], PATRONYMICS[p].0),
        Sex::Female => (SURNAMES[s].1, FEMALE_NAMES[f], PATRONYMICS[p].1),
    };
    let mut rng = DemoRng::from_key(&[template, "demo.people.birth", sex_key, &n.to_string()]);
    let birth = birth_date(&mut rng, on, ages);
    let rnokpp = super::requisites::rnokpp(birth, n, sex);
    let number = (n + if sex == Sex::Female { 5000 } else { 0 }) % 10_000;
    let mail = |s: &str| {
        kernel::translit::latin(s)
            .to_lowercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
    };
    Person {
        last_name: last.to_string(),
        first_name: first.to_string(),
        middle_name: middle.to_string(),
        sex,
        birth_date: birth,
        rnokpp,
        phone: format!("+38044555{number:04}"),
        email: format!("{}.{}{n}@example.com", mail(first), mail(last)),
    }
}

/// A birth date for which the age on `on` is in `ages` (inclusive; reversed bounds are swapped).
pub fn birth_date(
    rng: &mut DemoRng,
    on: NaiveDate,
    ages: std::ops::RangeInclusive<u32>,
) -> NaiveDate {
    let (lo, hi) = if ages.start() <= ages.end() {
        (*ages.start(), *ages.end())
    } else {
        (*ages.end(), *ages.start())
    };
    // Born between (on − hi − 1 year + 1 day) and (on − lo years).
    let years_back = |y: u32| {
        // saturate: the demo: an age in years fits i32
        let year = on.year() - i32::try_from(y).unwrap_or(0);
        NaiveDate::from_ymd_opt(year, on.month(), on.day())
            .or_else(|| NaiveDate::from_ymd_opt(year, on.month(), 28))
            // saturate: the demo: the 28th of a month always exists (the date itself otherwise)
            .unwrap_or(on)
    };
    let latest = years_back(lo);
    // saturate: the demo: the day after a date in range exists
    let earliest = years_back(hi + 1).succ_opt().unwrap_or(latest);
    let span = (latest - earliest).num_days().max(0);
    earliest + chrono::Duration::days(rng.range(0, span))
}

/// The age on `on` of a person born on `birth`.
pub fn age(birth: NaiveDate, on: NaiveDate) -> u32 {
    let mut years = on.year() - birth.year();
    if (on.month(), on.day()) < (birth.month(), birth.day()) {
        years -= 1;
    }
    // saturate: the demo: a non-negative age fits u32
    u32::try_from(years.max(0)).unwrap_or(0)
}

/// Surnames in the male and female forms (the same for -енко, -ук, -ик…). Surnames that point to
/// one well-known public figure are left out.
pub const SURNAMES: [(&str, &str); 224] = [
    ("Коваленко", "Коваленко"),
    ("Бондаренко", "Бондаренко"),
    ("Ткаченко", "Ткаченко"),
    ("Кравченко", "Кравченко"),
    ("Савченко", "Савченко"),
    ("Руденко", "Руденко"),
    ("Петренко", "Петренко"),
    ("Іваненко", "Іваненко"),
    ("Марченко", "Марченко"),
    ("Мельниченко", "Мельниченко"),
    ("Павленко", "Павленко"),
    ("Харченко", "Харченко"),
    ("Левченко", "Левченко"),
    ("Климченко", "Климченко"),
    ("Остапенко", "Остапенко"),
    ("Тарасенко", "Тарасенко"),
    ("Кириленко", "Кириленко"),
    ("Пономаренко", "Пономаренко"),
    ("Онищенко", "Онищенко"),
    ("Мартиненко", "Мартиненко"),
    ("Литвиненко", "Литвиненко"),
    ("Захарченко", "Захарченко"),
    ("Яковенко", "Яковенко"),
    ("Демченко", "Демченко"),
    ("Сидоренко", "Сидоренко"),
    ("Карпенко", "Карпенко"),
    ("Стасенко", "Стасенко"),
    ("Дмитренко", "Дмитренко"),
    ("Мирошниченко", "Мирошниченко"),
    ("Корнієнко", "Корнієнко"),
    ("Василенко", "Василенко"),
    ("Борисенко", "Борисенко"),
    ("Федоренко", "Федоренко"),
    ("Головченко", "Головченко"),
    ("Нестеренко", "Нестеренко"),
    ("Гордієнко", "Гордієнко"),
    ("Семененко", "Семененко"),
    ("Філоненко", "Філоненко"),
    ("Ярошенко", "Ярошенко"),
    ("Степаненко", "Степаненко"),
    ("Кузьменко", "Кузьменко"),
    ("Антоненко", "Антоненко"),
    ("Давиденко", "Давиденко"),
    ("Гавриленко", "Гавриленко"),
    ("Волошенко", "Волошенко"),
    ("Рибаченко", "Рибаченко"),
    ("Ковтуненко", "Ковтуненко"),
    ("Самойленко", "Самойленко"),
    ("Довгаленко", "Довгаленко"),
    ("Тимченко", "Тимченко"),
    ("Пилипенко", "Пилипенко"),
    ("Опанасенко", "Опанасенко"),
    ("Хоменко", "Хоменко"),
    ("Юрченко", "Юрченко"),
    ("Кучеренко", "Кучеренко"),
    ("Дяченко", "Дяченко"),
    ("Тесленко", "Тесленко"),
    ("Ничипоренко", "Ничипоренко"),
    ("Бабенко", "Бабенко"),
    ("Гуменюк", "Гуменюк"),
    ("Ковальчук", "Ковальчук"),
    ("Савчук", "Савчук"),
    ("Поліщук", "Поліщук"),
    ("Мельничук", "Мельничук"),
    ("Бойчук", "Бойчук"),
    ("Ничипорук", "Ничипорук"),
    ("Кушнірук", "Кушнірук"),
    ("Остапчук", "Остапчук"),
    ("Дячук", "Дячук"),
    ("Романюк", "Романюк"),
    ("Панчук", "Панчук"),
    ("Мартинюк", "Мартинюк"),
    ("Дмитрук", "Дмитрук"),
    ("Сидорук", "Сидорук"),
    ("Козачук", "Козачук"),
    ("Пархомчук", "Пархомчук"),
    ("Юрчук", "Юрчук"),
    ("Филипчук", "Филипчук"),
    ("Прокопчук", "Прокопчук"),
    ("Онищук", "Онищук"),
    ("Павлюк", "Павлюк"),
    ("Стасюк", "Стасюк"),
    ("Демчук", "Демчук"),
    ("Фещук", "Фещук"),
    ("Головчук", "Головчук"),
    ("Михайлюк", "Михайлюк"),
    ("Климчук", "Климчук"),
    ("Ткачук", "Ткачук"),
    ("Петрук", "Петрук"),
    ("Гаврилюк", "Гаврилюк"),
    ("Ящук", "Ящук"),
    ("Олійник", "Олійник"),
    ("Мельник", "Мельник"),
    ("Бойко", "Бойко"),
    ("Кравець", "Кравець"),
    ("Коваль", "Коваль"),
    ("Бондар", "Бондар"),
    ("Ткач", "Ткач"),
    ("Кучер", "Кучер"),
    ("Сокур", "Сокур"),
    ("Бабич", "Бабич"),
    ("Гуцул", "Гуцул"),
    ("Ковтун", "Ковтун"),
    ("Пономар", "Пономар"),
    ("Головко", "Головко"),
    ("Сорока", "Сорока"),
    ("Ворона", "Ворона"),
    ("Зозуля", "Зозуля"),
    ("Соловей", "Соловей"),
    ("Горобець", "Горобець"),
    ("Дзюба", "Дзюба"),
    ("Сагайдак", "Сагайдак"),
    ("Козак", "Козак"),
    ("Галушка", "Галушка"),
    ("Чумак", "Чумак"),
    ("Бурлака", "Бурлака"),
    ("Щербак", "Щербак"),
    ("Свистун", "Свистун"),
    ("Химич", "Химич"),
    ("Шаповал", "Шаповал"),
    ("Шульга", "Шульга"),
    ("Приходько", "Приходько"),
    ("Гребенюк", "Гребенюк"),
    ("Кармазин", "Кармазин"),
    ("Лемешко", "Лемешко"),
    ("Нечай", "Нечай"),
    ("Дорош", "Дорош"),
    ("Гуртовенко", "Гуртовенко"),
    ("Жук", "Жук"),
    ("Карась", "Карась"),
    ("Марусяк", "Марусяк"),
    ("Скиба", "Скиба"),
    ("Осадчук", "Осадчук"),
    ("Рябоконь", "Рябоконь"),
    ("Білоус", "Білоус"),
    ("Чередниченко", "Чередниченко"),
    ("Вовк", "Вовк"),
    ("Лисенчук", "Лисенчук"),
    ("Гайдук", "Гайдук"),
    ("Ступак", "Ступак"),
    ("Козловенко", "Козловенко"),
    ("Сторожук", "Сторожук"),
    ("Шинкаренко", "Шинкаренко"),
    ("Гончарук", "Гончарук"),
    ("Кошовенко", "Кошовенко"),
    ("Перепелиця", "Перепелиця"),
    ("Колісник", "Колісник"),
    ("Мазур", "Мазур"),
    ("Мирошник", "Мирошник"),
    ("Пасічник", "Пасічник"),
    ("Пушкаренко", "Пушкаренко"),
    ("Різник", "Різник"),
    ("Стельмащук", "Стельмащук"),
    ("Тесля", "Тесля"),
    ("Шкурат", "Шкурат"),
    ("Яцюк", "Яцюк"),
    ("Явтушенко", "Явтушенко"),
    ("Залізняк", "Залізняк"),
    ("Дубина", "Дубина"),
    ("Гладун", "Гладун"),
    ("Деркач", "Деркач"),
    ("Кулик", "Кулик"),
    ("Лебідь", "Лебідь"),
    ("Підлісний", "Підлісний"),
    ("Білий", "Біла"),
    ("Сірий", "Сіра"),
    ("Рудий", "Руда"),
    ("Малий", "Мала"),
    ("Великий", "Велика"),
    ("Задорожний", "Задорожна"),
    ("Заболотний", "Заболотна"),
    ("Підгорний", "Підгорна"),
    ("Лановий", "Ланова"),
    ("Береговий", "Берегова"),
    ("Луговий", "Лугова"),
    ("Степовий", "Степова"),
    ("Лісовий", "Лісова"),
    ("Гаєвий", "Гаєва"),
    ("Дубовий", "Дубова"),
    ("Тихий", "Тиха"),
    ("Гладкий", "Гладка"),
    ("Ковальський", "Ковальська"),
    ("Вишневський", "Вишневська"),
    ("Яворський", "Яворська"),
    ("Зарицький", "Зарицька"),
    ("Ліщинський", "Ліщинська"),
    ("Садовський", "Садовська"),
    ("Дубовський", "Дубовська"),
    ("Сосновський", "Сосновська"),
    ("Грабовський", "Грабовська"),
    ("Ольшевський", "Ольшевська"),
    ("Тарнавський", "Тарнавська"),
    ("Павловський", "Павловська"),
    ("Красовський", "Красовська"),
    ("Турянський", "Турянська"),
    ("Жураківський", "Жураківська"),
    ("Хмелевський", "Хмелевська"),
    ("Ясінський", "Ясінська"),
    ("Яницький", "Яницька"),
    ("Кульчицький", "Кульчицька"),
    ("Залуцький", "Залуцька"),
    ("Бродецький", "Бродецька"),
    ("Савицький", "Савицька"),
    ("Ружицький", "Ружицька"),
    ("Гринецький", "Гринецька"),
    ("Левицький", "Левицька"),
    ("Боровський", "Боровська"),
    ("Ступницький", "Ступницька"),
    ("Островський", "Островська"),
    ("Пасічний", "Пасічна"),
    ("Кривий", "Крива"),
    ("Довгий", "Довга"),
    ("Рибальський", "Рибальська"),
    ("Новицький", "Новицька"),
    ("Гірняк", "Гірняк"),
    ("Петрів", "Петрів"),
    ("Гнатів", "Гнатів"),
    ("Іванів", "Іванів"),
    ("Федорів", "Федорів"),
    ("Стецьків", "Стецьків"),
    ("Дмитрів", "Дмитрів"),
    ("Мартинів", "Мартинів"),
    ("Кузьмів", "Кузьмів"),
    ("Семенів", "Семенів"),
];

/// Male first names.
pub const MALE_NAMES: [&str; 48] = [
    "Олександр",
    "Андрій",
    "Сергій",
    "Олег",
    "Дмитро",
    "Іван",
    "Василь",
    "Петро",
    "Микола",
    "Юрій",
    "Володимир",
    "Віктор",
    "Богдан",
    "Тарас",
    "Роман",
    "Максим",
    "Ігор",
    "Анатолій",
    "Михайло",
    "Євген",
    "Павло",
    "Олексій",
    "Артем",
    "Денис",
    "Віталій",
    "Руслан",
    "Ярослав",
    "Степан",
    "Григорій",
    "Леонід",
    "Валерій",
    "Станіслав",
    "Костянтин",
    "Вадим",
    "Антон",
    "Назар",
    "Остап",
    "Федір",
    "Матвій",
    "Данило",
    "Кирило",
    "Захар",
    "Тимофій",
    "Святослав",
    "Орест",
    "Любомир",
    "Мирослав",
    "Зіновій",
];

/// Female first names.
pub const FEMALE_NAMES: [&str; 48] = [
    "Олена",
    "Ірина",
    "Наталія",
    "Оксана",
    "Тетяна",
    "Світлана",
    "Юлія",
    "Людмила",
    "Марія",
    "Галина",
    "Ольга",
    "Катерина",
    "Анна",
    "Вікторія",
    "Надія",
    "Лариса",
    "Інна",
    "Алла",
    "Валентина",
    "Ганна",
    "Христина",
    "Мар'яна",
    "Софія",
    "Дарина",
    "Яна",
    "Леся",
    "Зоряна",
    "Богдана",
    "Уляна",
    "Василина",
    "Соломія",
    "Олександра",
    "Анастасія",
    "Вероніка",
    "Діана",
    "Єлизавета",
    "Злата",
    "Іванна",
    "Лілія",
    "Мирослава",
    "Неля",
    "Поліна",
    "Раїса",
    "Тамара",
    "Ярослава",
    "Аліна",
    "Віра",
    "Любов",
];

/// Patronymics: the male and the female form (the female one ends with «івна» / «ївна», as the
/// story's `person_card` of `mod-demo` expects).
pub const PATRONYMICS: [(&str, &str); 40] = [
    ("Олександрович", "Олександрівна"),
    ("Андрійович", "Андріївна"),
    ("Сергійович", "Сергіївна"),
    ("Олегович", "Олегівна"),
    ("Дмитрович", "Дмитрівна"),
    ("Іванович", "Іванівна"),
    ("Васильович", "Василівна"),
    ("Петрович", "Петрівна"),
    ("Миколайович", "Миколаївна"),
    ("Юрійович", "Юріївна"),
    ("Володимирович", "Володимирівна"),
    ("Вікторович", "Вікторівна"),
    ("Богданович", "Богданівна"),
    ("Тарасович", "Тарасівна"),
    ("Романович", "Романівна"),
    ("Максимович", "Максимівна"),
    ("Ігорович", "Ігорівна"),
    ("Анатолійович", "Анатоліївна"),
    ("Михайлович", "Михайлівна"),
    ("Євгенович", "Євгенівна"),
    ("Павлович", "Павлівна"),
    ("Олексійович", "Олексіївна"),
    ("Віталійович", "Віталіївна"),
    ("Ярославович", "Ярославівна"),
    ("Степанович", "Степанівна"),
    ("Григорович", "Григорівна"),
    ("Леонідович", "Леонідівна"),
    ("Валерійович", "Валеріївна"),
    ("Станіславович", "Станіславівна"),
    ("Костянтинович", "Костянтинівна"),
    ("Вадимович", "Вадимівна"),
    ("Антонович", "Антонівна"),
    ("Федорович", "Федорівна"),
    ("Борисович", "Борисівна"),
    ("Йосипович", "Йосипівна"),
    ("Остапович", "Остапівна"),
    ("Назарович", "Назарівна"),
    ("Русланович", "Русланівна"),
    ("Геннадійович", "Геннадіївна"),
    ("Аркадійович", "Аркадіївна"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn the_lists_have_no_repeats_and_the_forms_agree() {
        let males: BTreeSet<&str> = SURNAMES.iter().map(|s| s.0).collect();
        let females: BTreeSet<&str> = SURNAMES.iter().map(|s| s.1).collect();
        assert_eq!(males.len(), SURNAMES.len());
        assert_eq!(females.len(), SURNAMES.len());
        assert_eq!(MALE_NAMES.iter().collect::<BTreeSet<_>>().len(), 48);
        assert_eq!(FEMALE_NAMES.iter().collect::<BTreeSet<_>>().len(), 48);
        for (m, f) in PATRONYMICS {
            assert!(m.ends_with("ич"), "{m}");
            assert!(f.ends_with("івна") || f.ends_with("ївна"), "{f}");
        }
        // The famous surnames the design names are not in the list.
        for famous in [
            "Шевченко",
            "Франко",
            "Кравчук",
            "Ющенко",
            "Зеленський",
            "Порошенко",
        ] {
            assert!(!males.contains(famous), "{famous}");
        }
    }

    #[test]
    fn people_are_unique_and_consistent() {
        let on = d("2025-01-01");
        let mut names = BTreeSet::new();
        let mut codes = BTreeSet::new();
        let mut mails = BTreeSet::new();
        for n in 0..3000 {
            let sex = if n % 3 == 0 { Sex::Female } else { Sex::Male };
            let p = person("demo_trade", n, sex, on, 21..=62);
            assert!(names.insert(p.full_name()), "{}", p.full_name());
            assert!(codes.insert(p.rnokpp.clone()), "{}", p.rnokpp);
            assert!(mails.insert(p.email.clone()), "{}", p.email);
            assert!((21..=62).contains(&age(p.birth_date, on)), "{p:?}");
            assert_eq!(kernel::requisites::check_rnokpp(&p.rnokpp), Ok(()));
            assert_eq!(
                kernel::requisites::rnokpp_birth_date(&p.rnokpp),
                Some(p.birth_date)
            );
            assert_eq!(
                kernel::requisites::rnokpp_is_female(&p.rnokpp),
                Some(sex == Sex::Female)
            );
            assert_eq!(sex == Sex::Female, p.middle_name.ends_with("вна"));
            assert!(
                p.email.is_ascii() && p.email.ends_with("@example.com"),
                "{}",
                p.email
            );
            assert!(p.phone.starts_with("+38044555") && p.phone.len() == 13);
        }
        // The same arguments give the same person; another template gives another one.
        let a = person("demo_trade", 7, Sex::Male, on, 21..=62);
        assert_eq!(a, person("demo_trade", 7, Sex::Male, on, 21..=62));
        assert_ne!(
            a.full_name(),
            person("demo_fop3", 7, Sex::Male, on, 21..=62).full_name()
        );
        assert_eq!(a.card()["sex"], "MALE");
    }

    proptest! {
        #[test]
        fn ages_stay_in_range(seed: u64, lo in 16u32..60, extra in 0u32..30, days in 0i64..4000) {
            let on = d("2020-01-01") + chrono::Duration::days(days);
            let mut rng = DemoRng::new(seed);
            let b = birth_date(&mut rng, on, lo..=lo + extra);
            prop_assert!((lo..=lo + extra).contains(&age(b, on)), "{b} {on}");
        }
    }
}
