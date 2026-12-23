//! The register of the acts that the norms cite: it maps an act as a [`Basis`] writes it («ПКУ»,
//! «Закон № 2464-VI», «Порядок № 1266») to the address of its text on zakon.rada.gov.ua. It is the
//! only place that holds these addresses: a norm takes the address of its act from here
//! ([`Basis::url`]), so the explanation of a number (`norms[].url`) and the registry of the
//! calculation rules open the act the same way.
//!
//! An address points to the act, without an article anchor, because the site has no anchors that
//! stay the same across redactions. The Cyrillic in a code is percent-encoded («п» → `%D0%BF`), so
//! the address is a valid URI. Every address was checked: HTTP 200, and the page title is the act
//! (`curl -sI`, the text of `…/print`). An act that is not listed here has no address (`url`
//! absent): add it here and check it the same way.

use super::meta::Basis;

/// `(act as the norms write it, address of its text)`.
pub const ACTS: &[(&str, &str)] = &[
    // Податковий кодекс України від 02.12.2010 № 2755-VI
    ("ПКУ", "https://zakon.rada.gov.ua/laws/show/2755-17"),
    // НП(С)БО 21 «Вплив змін валютних курсів», наказ Мінфіну від 10.08.2000 № 193 (z0515-00);
    // перевірено запитом 20.11.2026
    ("НП(С)БО 21", "https://zakon.rada.gov.ua/laws/show/z0515-00"),
    // Кодекс законів про працю України від 10.12.1971 № 322-VIII
    ("КЗпП", "https://zakon.rada.gov.ua/laws/show/322-08"),
    // Сімейний кодекс України від 10.01.2002 № 2947-III
    ("СК", "https://zakon.rada.gov.ua/laws/show/2947-14"),
    // Про збір та облік єдиного внеску на загальнообов'язкове державне соціальне страхування
    (
        "Закон № 2464-VI",
        "https://zakon.rada.gov.ua/laws/show/2464-17",
    ),
    // Про загальнообов'язкове державне соціальне страхування
    (
        "Закон № 1105-XIV",
        "https://zakon.rada.gov.ua/laws/show/1105-14",
    ),
    // Про виконавче провадження
    (
        "Закон № 1404-VIII",
        "https://zakon.rada.gov.ua/laws/show/1404-19",
    ),
    // Про індексацію грошових доходів населення
    (
        "Закон № 1282-XII",
        "https://zakon.rada.gov.ua/laws/show/1282-12",
    ),
    // Про професійні спілки, їх права та гарантії діяльності
    (
        "Закон № 1045-XIV",
        "https://zakon.rada.gov.ua/laws/show/1045-14",
    ),
    // Про організацію трудових відносин в умовах воєнного стану
    (
        "Закон № 2136-IX",
        "https://zakon.rada.gov.ua/laws/show/2136-20",
    ),
    // Про внесення змін до Податкового кодексу … (військовий збір 5 %)
    (
        "Закон № 4015-IX",
        "https://zakon.rada.gov.ua/laws/show/4015-20",
    ),
    (
        "Закон «Про оплату праці»",
        "https://zakon.rada.gov.ua/laws/show/108/95-%D0%B2%D1%80",
    ),
    (
        "Закон «Про відпустки»",
        "https://zakon.rada.gov.ua/laws/show/504/96-%D0%B2%D1%80",
    ),
    // Про Державний бюджет України на 2026 рік від 03.12.2025 № 4695-IX (two spellings)
    (
        "Закон про Держбюджет-2026 № 4695-IX",
        "https://zakon.rada.gov.ua/laws/show/4695-20",
    ),
    (
        "Закон про Державний бюджет України на 2026 рік № 4695-IX",
        "https://zakon.rada.gov.ua/laws/show/4695-20",
    ),
    // постанови КМУ
    (
        "Порядок № 100",
        "https://zakon.rada.gov.ua/laws/show/100-95-%D0%BF",
    ),
    (
        "Порядок № 1266",
        "https://zakon.rada.gov.ua/laws/show/1266-2001-%D0%BF",
    ),
    (
        "Порядок № 1078",
        "https://zakon.rada.gov.ua/laws/show/1078-2003-%D0%BF",
    ),
    // Порядок проведення компенсації громадянам втрати частини грошових доходів у зв'язку з
    // порушенням термінів їх виплати, постанова КМУ від 21.02.2001 № 159
    // (`poryadok-159`)
    (
        "Порядок № 159",
        "https://zakon.rada.gov.ua/laws/show/159-2001-%D0%BF",
    ),
    // Про компенсацію громадянам втрати частини доходів у зв'язку з порушенням строків їх виплати
    // від 19.10.2000 № 2050-III (`zakon-2050`)
    (
        "Закон № 2050-III",
        "https://zakon.rada.gov.ua/laws/show/2050-14",
    ),
    (
        "Перелік № 1170",
        "https://zakon.rada.gov.ua/laws/show/1170-2010-%D0%BF",
    ),
    (
        "Перелік № 146",
        "https://zakon.rada.gov.ua/laws/show/146-93-%D0%BF",
    ),
    // накази Мінфіну
    (
        "Інструкція № 291",
        "https://zakon.rada.gov.ua/laws/show/z0893-99",
    ),
    (
        "Інструкція № 449",
        "https://zakon.rada.gov.ua/laws/show/z0508-15",
    ),
    // наказ від 13.01.2015 № 4: форма й порядок податкового розрахунку (4ДФ)
    (
        "Порядок № 4",
        "https://zakon.rada.gov.ua/laws/show/z0111-15",
    ),
    // наказ від 28.09.2015 № 841: звіт про використання коштів, виданих на відрядження
    (
        "Порядок № 841",
        "https://zakon.rada.gov.ua/laws/show/z1248-15",
    ),
    // наказ Держкомстату від 05.12.2008 № 489: типові форми з обліку праці (П-5)
    (
        "Наказ Держкомстату № 489",
        "https://zakon.rada.gov.ua/rada/show/v0489202-08",
    ),
];

/// The act with its spaces made single («Закон  № 2464-VI» is «Закон № 2464-VI»).
fn normalized(act: &str) -> String {
    act.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The address of the text of `act` (`None` if the register does not know the act).
pub fn act_url(act: &str) -> Option<&'static str> {
    let act = normalized(act);
    ACTS.iter().find(|(a, _)| *a == act).map(|(_, url)| *url)
}

/// The text address of the act that a basis cites ([`Basis`] is a kernel type, and the kernel knows
/// no register of acts).
pub trait ActUrl {
    /// The address of the norm's act text on zakon.rada.gov.ua ([`ACTS`]).
    fn url(&self) -> Option<&'static str>;
}

impl ActUrl for Basis {
    fn url(&self) -> Option<&'static str> {
        act_url(&self.act)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_norm_takes_the_address_of_its_act() {
        assert_eq!(
            Basis::new("ПКУ", "п. 167.1").url(),
            Some("https://zakon.rada.gov.ua/laws/show/2755-17")
        );
        assert_eq!(
            Basis::new("Закон  № 2464-VI", "ст. 8").url(),
            Basis::new("Закон № 2464-VI", "ст. 8").url()
        );
        assert_eq!(Basis::new("Невідомий акт", "ст. 1").url(), None);
        let mut acts: Vec<&str> = ACTS.iter().map(|(a, _)| *a).collect();
        acts.sort_unstable();
        acts.dedup();
        assert_eq!(acts.len(), ACTS.len(), "an act is listed twice");
        for (act, url) in ACTS {
            assert!(
                url.starts_with("https://zakon.rada.gov.ua/")
                    && !url.contains('#')
                    && url.is_ascii(),
                "{act}: {url}"
            );
        }
    }
}
