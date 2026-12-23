//! Report of the return: `vat.declaration_lines` «Розшифровка декларації з ПДВ».

pub mod vat_declaration_lines;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(vat_declaration_lines::DeclarationLines)
        .place("vat", 50);
}
