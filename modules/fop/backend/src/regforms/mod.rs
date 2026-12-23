//! The module's tax forms through the crate `regforms` (XML for ДПС by the official XSD), one file
//! per form: `f0103309` is the quarterly declaration of a FOP with annex 1 F0133109, `f0103407` the
//! annual declaration of a FOP of groups 1–2 with annex 1 F0134107, `j0103509` the declaration of a
//! legal entity of the 3rd group; `legal_editions` holds its editions before 2025 (J0103507,
//! J0103508) and the monthly declaration of the 2 % regime (J0103203); `common` holds what they
//! share.

pub mod common;
pub mod f0103309;
pub mod f0103407;
pub mod j0103509;
pub mod legal_editions;

use engine::{ModuleBuilder, Visibility};
use regforms::FormPackage;

/// Declares for `regforms` who files a single tax declaration ([`regforms::audience`]): a ФОП or a
/// single tax payer (ПКУ п. 296.2, 296.3) of the kind the code names: a ФОП for F0103309 /
/// F0103407, a legal entity for J0103509.
pub(crate) fn filed_by_single_tax_payers(package: FormPackage) -> FormPackage {
    let kind = regforms::PayerKind::of_code(&package.code);
    package.for_payer(kind).filed_when(
        Visibility::any([Visibility::fop(), regforms::audience::single_tax()]),
        "Організація не є платником єдиного податку (гл. 1 розд. XIV ПКУ)",
    )
}

/// Registers the tax forms.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The tab «Єдиний податок» of «Регламентована звітність».
    m.contribute::<regforms::FormAreas>(regforms::FormArea::new("fop", "Єдиний податок"));
    f0103309::register(m);
    f0103407::register(m);
    j0103509::register(m);
    legal_editions::register(m);
}

#[cfg(test)]
mod tests {
    /// For the single tax declarations, every tag of the XSD body of F0103309, F0103407, J0103509
    /// and annex 1 F0133109 / F0134107 is a detail of the header or stands on the form by its line
    /// and name, with no exceptions. The legal entity editions before 2025 (`legal_editions`) are
    /// described with the rest of the forms.
    #[test]
    fn every_tag_of_the_declarations_of_the_single_tax_is_described() {
        for p in [
            super::f0103309::package(),
            super::f0103407::package(),
            super::j0103509::package(),
        ] {
            assert!(p.problems().is_empty(), "{}: {:#?}", p.code, p.problems());
            for code in std::iter::once(&p.code).chain(&p.annexes) {
                let left = regforms::blank::undescribed_xsd(&p, code).expect("XSD");
                assert!(left.is_empty(), "{code}: без опису бланка — {left:?}");
            }
        }
    }
}
