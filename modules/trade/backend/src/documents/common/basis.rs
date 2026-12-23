//! Fills the rows of a document from the base document chosen in a header field, with the same rows
//! that «Ввести на підставі» gives (like «Заповнити» of a form in BAS): a return is filled from its
//! sale or receipt (what is left to return), an adjustment from the rows of its sale. A customs
//! declaration names its receipt in its rows, not in a header field, so its own command
//! `trade.customsDeclaration.fill` asks for the receipt
//! ([`crate::usecases::CustomsDeclarationFill`]).
//!
//! One typed «на підставі» factory (`impl FromBasis<…>` of each type) fills the document in three
//! ways. The type registers the field that names its base document with `basis_field` of the type's
//! handle, next to `from_basis`, and the platform calls the factory:
//! * on «Ввести на підставі» (`doc.new {basedOn}`);
//! * on its own, when the user chooses the base document in the field while the tables have no
//!   filled rows (`doc.recalculate {changed}`), so nothing the user entered is replaced;
//! * on the form's command «Заповнити за …» (Alt+F, `trade.basis.fill`,
//!   [`crate::usecases::BasisFill`], `engine::typed::fill_from_basis_field`): the rows are replaced
//!   by those of the base document.
