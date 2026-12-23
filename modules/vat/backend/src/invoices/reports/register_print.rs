//! The print form of «Реєстр документів (п. 201.11-1 ПКУ)»: the payer's own register (no form of
//! the register is approved; unverified: a letter of the DPS on its form). It has the mandatory
//! details of an accounting register: the title, the organization, the period, the unit of measure,
//! and the job titles, names and signatures of the persons who drew it up (ч. 4 ст. 9 Закону
//! № 996-XIV; наказ МФУ № 356, п. 3 абз. 2, п. 17 абз. 2). It uses the layout of «Регістр обліку
//! (наказ № 356)» ([`print::registers::own_register`]).

use engine::prelude::*;

use super::vat_register_credit_documents::CODE;

/// Code of the form.
pub const CREDIT_DOCUMENTS_REGISTER_FORM: &str = "vat.register_credit_documents";

/// The norm under the form title.
const NOTE: &str = "Документи пп. «а»–«в» п. 201.11 ПКУ, за якими податковий кредит відображено без податкової накладної (п. 201.11-1 ПКУ)";

pub struct CreditDocumentsRegisterForm;

impl PrintForm for CreditDocumentsRegisterForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            CREDIT_DOCUMENTS_REGISTER_FORM,
            "Реєстр документів (п. 201.11-1 ПКУ)",
        )
        .report(CODE)
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, result, .. } = input else {
            return Err(Error::internal(format!(
                "друкована форма «{CREDIT_DOCUMENTS_REGISTER_FORM}» друкує лише звіт"
            )));
        };
        print::registers::own_register(ctx, params, result, NOTE)
    }
}
