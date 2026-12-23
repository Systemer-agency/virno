//! Fictional addresses in real cities: a city with its postal code range, a street from a list of
//! plain names (they exist in many cities, none is meant to be a particular one), a building and an
//! office.

use serde::Serialize;

use super::super::rng::DemoRng;

/// Cities: the name, the first three digits of their postal codes and the weight of the city
/// among the counterparties.
pub const CITIES: [(&str, &str, u32); 20] = [
    ("Київ", "021", 300),
    ("Львів", "790", 80),
    ("Харків", "610", 70),
    ("Дніпро", "490", 70),
    ("Одеса", "650", 60),
    ("Запоріжжя", "690", 40),
    ("Вінниця", "210", 35),
    ("Полтава", "360", 30),
    ("Чернігів", "140", 25),
    ("Житомир", "100", 25),
    ("Рівне", "330", 20),
    ("Луцьк", "430", 20),
    ("Тернопіль", "460", 20),
    ("Івано-Франківськ", "760", 20),
    ("Ужгород", "880", 15),
    ("Чернівці", "580", 15),
    ("Хмельницький", "290", 20),
    ("Черкаси", "180", 20),
    ("Суми", "400", 15),
    ("Біла Церква", "091", 15),
];

/// Streets.
pub const STREETS: [&str; 40] = [
    "вул. Яблунева",
    "вул. Світанкова",
    "вул. Кленова",
    "вул. Ясенева",
    "вул. Липова",
    "вул. Каштанова",
    "вул. Вишнева",
    "вул. Березова",
    "вул. Соснова",
    "вул. Горіхова",
    "вул. Калинова",
    "вул. Ромашкова",
    "вул. Волошкова",
    "вул. Джерельна",
    "вул. Озерна",
    "вул. Річкова",
    "вул. Лугова",
    "вул. Польова",
    "вул. Садова",
    "вул. Виноградна",
    "вул. Сонячна",
    "вул. Зоряна",
    "вул. Тиха",
    "вул. Затишна",
    "вул. Весняна",
    "вул. Літня",
    "вул. Осіння",
    "вул. Зимова",
    "вул. Ремісницька",
    "вул. Гончарна",
    "вул. Ковальська",
    "вул. Млинова",
    "вул. Пасічна",
    "вул. Хлібна",
    "вул. Ткацька",
    "вул. Купецька",
    "пров. Тополиний",
    "пров. Вербовий",
    "пров. Дубовий",
    "пров. Бузковий",
];

/// A generated address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Address {
    pub zip: String,
    pub city: String,
    pub street: String,
    pub building: u32,
    pub office: Option<u32>,
}

impl Address {
    /// «02100, м. Київ, вул. Кленова, 14, оф. 3».
    pub fn text(&self) -> String {
        let office = self
            .office
            .map(|o| format!(", оф. {o}"))
            // saturate: the demo: an address without an office has none
            .unwrap_or_default();
        format!(
            "{}, м. {}, {}, {}{office}",
            self.zip, self.city, self.street, self.building
        )
    }
}

impl Address {
    /// The address split into the parts of the value object ([`kernel::Address`]), for a card whose
    /// address is a composite field. Its presentation names the building and the office («…, вул.
    /// Кленова, буд. 14, офіс 3»), while the line on the demo cards ([`Address::text`]) keeps the
    /// form that the demo databases already have.
    pub fn to_value(&self) -> kernel::Address {
        kernel::Address::from_parts(kernel::AddressParts {
            postal_code: self.zip.clone(),
            locality: format!("м. {}", self.city),
            street: self.street.clone(),
            building: self.building.to_string(),
            premises_kind: self.office.map(|_| kernel::PremisesKind::Office),
            // saturate: the demo: an address without an office has none
            premises: self.office.map(|o| o.to_string()).unwrap_or_default(),
            ..kernel::AddressParts::default()
        })
    }
}

/// An address drawn from `rng`: a city by its weight, a street, a building 1–120, an office in
/// two of three addresses.
pub fn address(rng: &mut DemoRng) -> Address {
    let weights: Vec<u32> = CITIES.iter().map(|c| c.2).collect();
    // saturate: the demo: the table of cities is not empty (the first otherwise)
    let (city, zip, _) = CITIES[rng.weighted(&weights).unwrap_or(0)];
    // saturate: the demo: the table of streets is not empty (the first otherwise)
    let street = *rng.pick(&STREETS).unwrap_or(&STREETS[0]);
    Address {
        zip: format!("{zip}{:02}", rng.below(100)),
        city: city.to_string(),
        street: street.to_string(),
        building: rng.range_u32(1, 120),
        office: rng.chance(667).then(|| rng.range_u32(1, 60)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_complete() {
        let mut rng = DemoRng::from_key(&["addresses"]);
        for _ in 0..200 {
            let a = address(&mut rng);
            assert_eq!(a.zip.len(), 5, "{a:?}");
            assert!(a.zip.bytes().all(|b| b.is_ascii_digit()));
            assert!((1..=120).contains(&a.building));
            assert!(a.text().contains(&format!("м. {}", a.city)), "{}", a.text());
            // The value object has the same parts: a valid postal code, the city, the street.
            let v = a.to_value();
            assert_eq!(v.postal_code().map(|c| c.to_string()), Some(a.zip.clone()));
            assert!(v.presentation().contains(&a.street), "{}", v.presentation());
        }
    }
}
