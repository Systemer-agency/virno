//! The level of the КАТОТТГ code in рядок 032 of the payroll report (J0500111, J0500110, F0500111)
//! and of its 4ДФ annexes. The form (наказ № 4) asks for the code without saying which level. The
//! ДПС position (ЗІР, категорія 103.25, № 44733; a supporting source, not a norm) asks for the
//! fourth level (місто, селище, село) and, only for Київ and Кривий Ріг among the cities with
//! districts, the code of the city district. The organization card keeps one code for every form
//! (Держстат also wants the district of Київ), so the program does not change it; it warns when the
//! code is of a level the ДПС does not expect.

use kernel::Katottg;

/// The settlement Кривий Ріг (категорія «М»; Кодифікатор, редакції 14.01.2025 і 07.07.2026) is
/// oblast 12, district 06, community 017, settlement 001: the first 10 digits of its own code and
/// of the codes of its districts.
const KRYVYI_RIH: &str = "1206017001";

/// A warning about the organization card's КАТОТТГ code `code` for рядок 032 and 4ДФ. `None` if the
/// code has the level the ДПС expects, is not well formed (the card checks that), or is a code of
/// Севастополь, about which the position says nothing.
pub fn level_warning(code: &str) -> Option<String> {
    let k = Katottg::parse(code.trim()).ok()?;
    let city = if k.oblast() == "80" {
        Some(("Києва", "UA80000000000719633 — Подільський район м. Києва"))
    } else if k.digits().starts_with(KRYVYI_RIH) {
        Some((
            "Кривого Рогу",
            "UA12060170010585703 — Саксаганський район м. Кривого Рогу",
        ))
    } else {
        None
    };
    let level = k.level();
    let problem = match (city, level) {
        (Some(_), 5) => return None,
        (Some((name, example)), _) => format!(
            "це код міста {name} в цілому, а для Києва й Кривого Рогу ДПС чекає код району міста (колонка «Додатковий рівень» Кодифікатора), наприклад {example}"
        ),
        (None, 4) => return None,
        _ if k.special_status_city() => return None,
        (None, 5) => "це код району міста, а для міст з районним поділом, крім Києва й Кривого Рогу, ДПС чекає код самого міста (четвертий рівень Кодифікатора, категорія «М»)".to_string(),
        (None, l) => {
            let what = match l {
                1 => "області",
                2 => "району",
                _ => "територіальної громади",
            };
            format!(
                "це код {what}, а ДПС чекає код населеного пункту (четвертий рівень Кодифікатора: місто, селище чи село)"
            )
        }
    };
    Some(format!(
        "Код за КАТОТТГ у картці організації {code}: {problem}. Його вписано в рядок 032 розрахунку і в додатки 4ДФ. Рівня коду форма (наказ № 4) не визначає — це позиція ДПС (ЗІР, категорія 103.25, № 44733), не норма; щоб дотриматися її, змініть код у картці організації",
        code = k
    ))
}

#[cfg(test)]
mod tests {
    use super::level_warning;

    #[test]
    fn levels_the_dps_expects_pass() {
        // A district of Київ and of Кривий Ріг, a city, a village (Кодифікатор 07.07.2026).
        for code in [
            "UA80000000000719633",
            "UA12060170010585703",
            "UA07060190010068509",
            "UA12080010070022628",
            "UA85000000000065278",
            "не код",
        ] {
            assert_eq!(level_warning(code), None, "{code}");
        }
    }

    #[test]
    fn other_levels_warn() {
        let kyiv = level_warning("UA80000000000093317").unwrap();
        assert!(kyiv.contains("код міста Києва в цілому"), "{kyiv}");
        assert!(kyiv.contains("UA80000000000719633"), "{kyiv}");
        assert!(kyiv.contains("№ 44733"), "{kyiv}");
        let kr = level_warning("UA12060170010065850").unwrap();
        assert!(kr.contains("Кривого Рогу в цілому"), "{kr}");
        // This is the code of Центральний район м. Дніпра, so the code of the city is wanted.
        let dnipro = level_warning("UA12020010010639502").unwrap();
        assert!(dnipro.contains("код району міста"), "{dnipro}");
        // Криворізька громада
        let community = level_warning("UA12060170000091033").unwrap();
        assert!(community.contains("територіальної громади"), "{community}");
    }
}
