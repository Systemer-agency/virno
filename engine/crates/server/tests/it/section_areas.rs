//! The accounting area of every section of the full application (`SectionMeta::accent`): the
//! section's owner, the core or its module, names the area, and the client draws each area in its
//! own colour («Ролі `DsColors`»). The areas below are the design system's table: one area covers
//! several sections, so the colour shows where the user is working.

use engine::AccountingArea;

#[test]
fn every_section_has_the_area_of_the_design_system() {
    let app = crate::app_builder().build().expect("app builds");
    let got: Vec<(String, AccountingArea)> = app
        .sections()
        .iter()
        .map(|s| (s.code.clone(), s.accent))
        .collect();
    let want: Vec<(String, AccountingArea)> = [
        ("main", AccountingArea::General),
        ("sales", AccountingArea::Sales),
        ("purchases", AccountingArea::Purchases),
        ("inventory", AccountingArea::Stock),
        ("production", AccountingArea::Stock),
        ("retail", AccountingArea::Stock),
        ("cash", AccountingArea::Money),
        ("assets", AccountingArea::Stock),
        ("hr", AccountingArea::People),
        ("payroll", AccountingArea::People),
        ("vat", AccountingArea::Taxes),
        ("localtax", AccountingArea::Taxes),
        ("reporting", AccountingArea::Reporting),
        ("closing", AccountingArea::Reporting),
        ("catalogs", AccountingArea::Service),
        ("admin", AccountingArea::Service),
    ]
    .into_iter()
    .map(|(code, area)| (code.to_string(), area))
    .collect();
    assert_eq!(got, want);
}

/// `meta.sections` carries the area as an UPPER_SNAKE_CASE value, like every enumeration value.
#[test]
fn the_area_is_on_the_wire_in_upper_snake_case() {
    let app = crate::app_builder().build().expect("app builds");
    let menu = engine::sections::sections_json(&app, None, true);
    let areas: Vec<&str> = menu
        .as_array()
        .expect("sections")
        .iter()
        .map(|s| s["accent"].as_str().expect("accent of every section"))
        .collect();
    assert_eq!(areas.len(), app.sections().len());
    assert_eq!(areas[0], "GENERAL");
    assert!(
        areas
            .iter()
            .all(|a| a.chars().all(|c| c.is_ascii_uppercase() || c == '_')),
        "{areas:?}"
    );
}
