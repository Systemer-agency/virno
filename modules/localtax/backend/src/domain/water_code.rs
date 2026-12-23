//! The code of a water body of додаток 16 до декларації з рентної плати («Кодифікація водних
//! об'єктів за типом водного об'єкта та напрямом використання води», наказ Мінфіну від 17.08.2015
//! № 719 у ред. наказу № 927 від 07.11.2016): `група.значення.вид`. The first digit is the use of
//! the water: it determines the rate (пп. 255.5.1–255.5.7, п. 255.6, 255.7 ПКУ) and the divisor V
//! of р. 11 додатка 5. The third digit tells surface water from underground water. Each code gets
//! its own annex 5 (примітка 9 до додатка 5).

/// The use of the water: the first digit of the code (додаток 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterUse {
    /// 1: abstraction for central water supply and economic activity (пп. 255.5.1–255.5.2).
    Abstraction,
    /// 2: water that goes solely into beverages (пп. 255.5.6).
    Beverages,
    /// 3: thermal power plants with once-through water supply (п. 255.6).
    Thermal,
    /// 4: housing and utility enterprises (п. 255.7).
    Housing,
    /// 5: fish farming needs (пп. 255.5.5).
    Fishery,
    /// 6: quarry, mine and drainage water (пп. 255.5.7).
    MineWater,
    /// 7: hydropower (пп. 255.5.3; додаток 7, not додаток 5).
    Hydro,
    /// 8: water transport (пп. 255.5.4; додаток 6, not додаток 5).
    Transport,
}

/// Whether the code marks a surface or an underground water body; `None` if the code does not say
/// (групи 3, 6, 7, 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    Surface,
    Underground,
}

/// A valid code of додаток 16 (a code `x.x.0` is the heading of a group, not a code of a water
/// body, примітка 9 до додатка 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaterBodyCode {
    group: u32,
    significance: u32,
    kind: u32,
}

impl WaterBodyCode {
    /// Parses a code from a text like `1.2.3`; `None` if it is not a code of додаток 16.
    pub fn parse(text: &str) -> Option<WaterBodyCode> {
        let mut parts = text.trim().split('.');
        let mut digit = || -> Option<u32> {
            let p = parts.next()?;
            let mut chars = p.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => c.to_digit(10),
                (Some(_), Some(_)) | (None, _) => None,
            }
        };
        let (group, significance, kind) = (digit()?, digit()?, digit()?);
        if parts.next().is_some() {
            return None;
        }
        let code = WaterBodyCode {
            group,
            significance,
            kind,
        };
        code.is_listed().then_some(code)
    }

    /// Whether додаток 16 has the code.
    fn is_listed(self) -> bool {
        let (s, k) = (self.significance, self.kind);
        match self.group {
            // 1.1.1–1.2.4, 2.1.1–2.2.4, 4.1.1–4.2.4
            1 | 2 | 4 => matches!(s, 1 | 2) && (1..=4).contains(&k),
            // 3.1.1, 3.2.1
            3 => matches!(s, 1 | 2) && k == 1,
            // 5.1.1–5.2.2
            5 => matches!(s, 1 | 2) && matches!(k, 1 | 2),
            // 6.1.1, 6.1.2, 7.1.1, 7.1.2, 8.1.1, 8.1.2
            6..=8 => s == 1 && matches!(k, 1 | 2),
            _ => false,
        }
    }

    /// The use of the water (the first digit).
    pub fn water_use(self) -> WaterUse {
        match self.group {
            1 => WaterUse::Abstraction,
            2 => WaterUse::Beverages,
            3 => WaterUse::Thermal,
            4 => WaterUse::Housing,
            5 => WaterUse::Fishery,
            6 => WaterUse::MineWater,
            7 => WaterUse::Hydro,
            _ => WaterUse::Transport,
        }
    }

    /// Surface or underground, by the code. In groups 1, 2 and 4, a third digit of 1–2 means a
    /// surface water body (2: one that forms a mixed source of supply) and 3–4 an underground one.
    /// In group 5, 1 is surface and 2 is underground. The other groups do not say.
    pub fn kind(self) -> Option<CodeKind> {
        match (self.group, self.kind) {
            (1 | 2 | 4, 1 | 2) | (5, 1) => Some(CodeKind::Surface),
            (1 | 2 | 4, 3 | 4) | (5, 2) => Some(CodeKind::Underground),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(s: &str) -> WaterBodyCode {
        WaterBodyCode::parse(s).unwrap()
    }

    #[test]
    fn the_codes_of_annex_16_and_only_them() {
        for ok in [
            "1.1.1", "1.2.4", "2.2.3", "3.1.1", "3.2.1", "4.2.3", "5.2.2", "6.1.2", "7.1.1",
            "8.1.2",
        ] {
            assert!(WaterBodyCode::parse(ok).is_some(), "{ok}");
        }
        for bad in [
            "1.0.0", "1.1.0", "1.3.1", "1.1.5", "3.1.2", "5.1.3", "6.2.1", "9.1.1", "1.1",
            "1.1.1.1", "11.1.1", "", "a.b.c",
        ] {
            assert!(WaterBodyCode::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_first_digit_is_the_use_and_the_third_the_kind() {
        assert_eq!(code("2.2.3").water_use(), WaterUse::Beverages);
        assert_eq!(code("2.2.3").kind(), Some(CodeKind::Underground));
        assert_eq!(code("2.1.1").kind(), Some(CodeKind::Surface));
        assert_eq!(code("4.2.3").water_use(), WaterUse::Housing);
        assert_eq!(code("1.2.2").kind(), Some(CodeKind::Surface));
        assert_eq!(code("5.1.2").kind(), Some(CodeKind::Underground));
        assert_eq!(code("6.1.2").kind(), None);
        assert_eq!(code("3.1.1").water_use(), WaterUse::Thermal);
    }
}
