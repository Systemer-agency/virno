//! The encoding of a text file that a module gives the accountant for another program (the
//! client-bank file of `cash.bankPayments.export`, the salary project register of
//! `payroll.bankRegister.export`): one list of codes for both, as the API accepts them.

/// The encoding of a text file: windows-1251 (the default of the Ukrainian banks) or UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, crate::CodeEnum)]
pub enum FileEncoding {
    #[default]
    #[value(code = "windows-1251", label = "windows-1251")]
    Windows1251,
    #[value(code = "UTF-8", label = "UTF-8")]
    Utf8,
}
