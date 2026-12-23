//! Formats of the codes in the declarations of local taxes (the XSD types of the forms) and of the
//! classifiers that the checks of the catalogs rely on: the cadastral number, КВЦПЗ and the section
//! of КВЕД. The КАТОТТГ code is `kernel::Katottg` (тип DGKATOTTG: `UA` + 17 digits), and a share of
//! the ownership is parsed by `kernel::Share::parse_ratio` (`a/b` with `0 < a ≤ b`).

/// A non-empty string of ASCII digits.
pub fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `хххххххххх:хх:ххх:хххх` (тип DGKNEA).
pub fn cadastral_ok(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    parts.len() == 4
        && parts
            .iter()
            // not-a-norm: technical: the shape of a cadastral number 10:2:3:4, a structure of the
            // identifier (like ЄДРПОУ or IBAN), not a norm
            .zip([10, 2, 3, 4])
            .all(|(p, n)| p.len() == n && digits(p))
}

/// КВЦПЗ code `хх.хх` (постанова КМУ від 28.07.2021 № 821); `allow_section` also accepts the
/// section `хх`.
pub fn purpose_ok(s: &str, allow_section: bool) -> bool {
    match s.split_once('.') {
        Some((a, b)) => a.len() == 2 && b.len() == 2 && digits(a) && digits(b),
        None => allow_section && s.len() == 2 && digits(s),
    }
}

/// Division of the KVED code (`25.11` → 25).
fn kved_division(kved: &str) -> Option<u32> {
    // saturate: a КВЕД that does not start with two digits has no section
    kved.trim().get(..2)?.parse().ok()
}

/// Sections B–F of КВЕД ДК 009:2010: divisions 05–43 (B 05–09, C 10–33, D 35, E 36–39,
/// F 41–43).
pub fn kved_in_b_to_f(kved: &str) -> bool {
    kved_division(kved).is_some_and(|d| (5..=43).contains(&d))
}

/// Letter of the KVED section of a division (for messages).
pub fn kved_section(kved: &str) -> &'static str {
    match kved_division(kved) {
        Some(1..=3) => "A",
        Some(5..=9) => "B",
        Some(10..=33) => "C",
        Some(35) => "D",
        Some(36..=39) => "E",
        Some(41..=43) => "F",
        Some(45..=47) => "G",
        Some(49..=53) => "H",
        Some(55..=56) => "I",
        Some(58..=63) => "J",
        Some(64..=66) => "K",
        Some(68) => "L",
        Some(69..=75) => "M",
        Some(77..=82) => "N",
        Some(84) => "O",
        Some(85) => "P",
        Some(86..=88) => "Q",
        Some(90..=93) => "R",
        Some(94..=96) => "S",
        _ => "—",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::core_catalogs::vin_ok;
    use kernel::{Katottg, Share};

    #[test]
    fn formats_of_the_codes() {
        assert!(Katottg::parse("UA80000000000093317").is_ok());
        assert!(Katottg::parse("UA123").is_err());
        assert!(cadastral_ok("8000000000:91:123:0045"));
        assert!(!cadastral_ok("8000000000:91:123"));
        assert!(purpose_ok("03.07", false));
        assert!(!purpose_ok("3.07", false));
        assert!(!purpose_ok("03", false));
        assert!(purpose_ok("03", true));
        assert!(vin_ok("WDD0000000000T001"));
        assert!(!vin_ok("WDD0000000000T00"));
        assert!(!vin_ok("WDD000000000OT001"));
        assert_eq!(Share::parse_ratio("1/2").unwrap(), Share::fraction(5, 1));
        assert!(Share::parse_ratio("3/2").is_err());
        assert!(kved_in_b_to_f("25.11"));
        assert!(!kved_in_b_to_f("46.69"));
        assert_eq!(kved_section("46.69"), "G");
    }
}
