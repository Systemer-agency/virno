//! The registration number of a customs declaration, checked the same way in every document that
//! carries it: the customs declaration of an import (the tax credit of п. 198.6 ПКУ), a sale for
//! export and its tax invoice (п. 187.1, 201.1 пп. «к» ПКУ).
//!
//! **Basis.** Порядок заповнення митних декларацій за формою ЄАД (наказ Мінфіну від 30.05.2012
//! № 651, z1372-12), розд. II гл. 4, графа A: «проставляється 18-значний реєстраційний номер МД, що
//! формується за такою схемою: «PPUAММММММНННННННК», де «РР» — останні 2 цифри року …; «UAММММММ» —
//! код згідно з Класифікатором митних органів підрозділу митного оформлення …; «ННННННН» — 7-значна
//! цифрова (цифрово-літерна) складова …; «К» — контрольний символ» (text checked on
//! zakon.rada.gov.ua, ред. від 03.11.2026). The scheme has been in force since the редакція of
//! 01.11.2022 (накази z1207-22, z1255-22); before it the number was «МММММММММ/РРРР/НННННН» (ред.
//! від 08.09.2020). The type `DGNUM_MD` of the DPS schemas
//! (`engine/crates/regforms/xsd/J1201016/common_types.xsd`) has the same 18 positions:
//! `[0-9]{2}UA[0-9]{3}[K0-9][0-9]{2}[A-Z0-9]{7}.`.
//!
//! The program accepts only the current scheme, so a declaration accepted before 01.11.2022 in the
//! old format cannot be entered. This limitation is described in `engine/docs/help/04-purchases.md`
//! (the program keeps no accounting for those years).

/// Returns whether `s` is an 18-character registration number of a customs declaration (see the
/// module doc): 2 digits of the year, `UA`, the 6-character code of the customs clearance unit (3
/// digits, a digit or `K`, 2 digits), 7 digits or Latin capitals and the check character (a digit
/// or a Latin capital), e.g. `26UA100026000123A1`.
pub fn customs_number_ok(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    if c.len() != 18 {
        return false;
    }
    let digit = |i: usize| c[i].is_ascii_digit();
    let digit_or_capital = |i: usize| c[i].is_ascii_digit() || c[i].is_ascii_uppercase();
    digit(0)
        && digit(1)
        && c[2] == 'U'
        && c[3] == 'A'
        && (4..7).all(digit)
        && (c[7] == 'K' || digit(7))
        && digit(8)
        && digit(9)
        && (10..18).all(digit_or_capital)
}

/// The only error text for a rejected number (наказ Мінфіну № 651, розд. II гл. 4, графа A).
pub const CUSTOMS_NUMBER_FORMAT: &str = "Номер митної декларації — 18 знаків: 2 цифри року, «UA», 3 цифри митниці, цифра або K, 2 цифри, 7 цифр чи латинських великих літер і контрольний знак (наприклад, 26UA100026000123A1; наказ Мінфіну № 651, розд. II гл. 4, графа A)";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scheme_of_graph_a() {
        assert!(customs_number_ok("26UA100026000123A1"));
        assert!(customs_number_ok("26UA100100004512E0"));
        assert!(customs_number_ok("26UA100K01000001A1"));
        // The format before 01.11.2022 and other texts.
        assert!(!customs_number_ok("UA209170/2026/004512"));
        assert!(!customs_number_ok("26UA10002600012"));
        assert!(!customs_number_ok("26ua100026000123A1"));
        assert!(!customs_number_ok("26UA100026000123a1"));
        assert!(!customs_number_ok("26UA10002600012 A1"));
        assert!(!customs_number_ok(""));
    }
}
