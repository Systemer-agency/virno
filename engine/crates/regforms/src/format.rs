//! The two electronic report formats this crate writes.
//!
//! Both are XML documents (`DECLAR` / `DECLARHEAD` / `DECLARBODY`) in windows-1251, validated
//! against the official XSD of the form. They differ in the file name, the head and the correction
//! rules:
//!
//! | | [`XmlFormat::Dps`] | [`XmlFormat::Derzhstat`] |
//! |---|---|---|
//! | Basis | наказ Міндоходів від 29.11.2013 № 729 | додаток 2 до Порядку, затвердженого наказом Держкомстату від 12.01.2011 № 3 (у ред. наказу Держстату від 28.03.2023 № 124) |
//! | File name | 43 positions, ends with `C_STI_ORIG` | 37 positions, ends with `PERIOD_YEAR` ([`crate::derzhstat`]) |
//! | `C_REG`, `C_RAJ` | of the tax office (`SPR_STI`) | of the territory, by КАТОТТГ |
//! | Head | `C_STI_ORIG`, `C_DOC_STAN`, `LINKED_DOCS` | neither: the XSD of the form lacks them |
//! | Corrections | «звітний новий» before the deadline, «уточнюючий» after (п. 50.1 ПКУ) | the report is sent again: the last one sent is the original (п. 3.8 Порядку) |

use serde::Serialize;

/// The electronic document format of a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformXmlFormat")]
pub enum XmlFormat {
    /// The DPS format (наказ № 729): tax returns, tax invoices, the payroll tax report, the
    /// financial statements filed to the DPS.
    #[default]
    Dps,
    /// The Derzhstat format (додаток 2 до Порядку подання електронної звітності до органів
    /// державної статистики): state statistical reports (`S…` forms).
    Derzhstat,
}

impl XmlFormat {
    /// Who receives the documents of the format, for messages: «ДПС», «Держстат».
    pub fn recipient(self) -> &'static str {
        match self {
            XmlFormat::Dps => "ДПС",
            XmlFormat::Derzhstat => "Держстат",
        }
    }

    /// The norm that sets the format, for messages.
    pub fn norm(self) -> &'static str {
        match self {
            XmlFormat::Dps => "наказ № 729",
            XmlFormat::Derzhstat => "формат Держстату (додаток 2 до наказу Держкомстату № 3)",
        }
    }
}
