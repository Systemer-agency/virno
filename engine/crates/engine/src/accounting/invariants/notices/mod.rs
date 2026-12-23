//! The notice catalog of the accounting core (the framework is [`crate::notice`]). The codes are
//! `engine.<name>`: the cards are here, the closing is in [`closing`], the documents, cards and
//! setup wizard are in [`records`], the accounting policy is in [`policy`], and the helpers that
//! modules show on their documents are in [`vat`] and [`settlements`].

use crate::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

pub(crate) mod closing;
pub(crate) mod policy;
pub(crate) mod records;
pub(crate) mod settlements;
pub(crate) mod vat;
pub use closing::EngineClosingNotice;
pub use vat::EngineVatNotice;

crate::notices! {
    /// The notices of the accounting core.
    pub enum EngineNotice {
        /// The КАТОТТГ code is that of Київ or Севастополь as a whole, while the Держстат reports
        /// and the ЄСВ and ПДФО report need the district of the city.
        /// `regforms::derzhstat::territory` rejects such a code when the report is made; the card
        /// warns earlier.
        OrgKatottgWholeCity = "engine.org_katottg_whole_city" => NoticeSpec {
            label: "Код за КАТОТТГ — місто без району",
            kind: NoticeKind::Warning,
            condition: "У картці організації код за КАТОТТГ міста Києва чи Севастополя в цілому \
                        (цифри району міста — 00), а не району міста",
            norm: NoticeNorm::law(
                "Кодифікатор адміністративно-територіальних одиниць, наказ Мінрегіону від 26.11.2020 № 290",
                "рівень району в місті",
            ),
            fix: Fix::field(
                "organization",
                "katottg",
                "Укажіть у картці організації код за КАТОТТГ району міста, у якому вона розташована",
            ),
        },
        /// A legal entity without a КОАТУУ code cannot file financial statements to ДПС: `HKOATUU`
        /// is required in the XSD of J0900108, J0901107, J0901205 and J0901301. The notice names
        /// the field and which code to enter: the КОАТУУ code of the same territory
        /// (`core_catalogs::KOATUU_HINT`).
        OrgKoatuuMissing = "engine.org_koatuu_missing" => NoticeSpec {
            label: "Не заповнено код за КОАТУУ",
            kind: NoticeKind::Warning,
            condition: "Юридична особа без коду за КОАТУУ в картці організації; ФОП не \
                        попереджається — фінансової звітності за формами № 1-м, № 2-м він не подає",
            norm: NoticeNorm::law(
                "XSD форм фінансової звітності J0900108, J0901107, J0901205, J0901301 (реєстр електронних форм ДПС)",
                "елемент HKOATUU, обов'язковий",
            ),
            fix: Fix::field(
                "organization",
                "koatuu",
                "Заповніть код за КОАТУУ в картці організації",
            ),
        },
        /// The name of the head or the chief accountant is written as in ЄДР («Прізвище Ім'я По
        /// батькові»), not as a signature: the forms build the signature «Власне ім'я ПРІЗВИЩЕ»
        /// from it themselves («ПІБ можна вводити й повністю, як у ЄДР, — формат підпису складає
        /// програма»; `names::signatory_name`). It is only a notice: as a card error it would keep
        /// a ФОП from going on in the wizard.
        OrgSignatoryNameAsEdr = "engine.org_signatory_name_as_edr" => NoticeSpec {
            label: "ПІБ підписанта — як у ЄДР",
            kind: NoticeKind::Warning,
            condition: "У картці організації ПІБ керівника чи головного бухгалтера записано не у \
                        форматі підпису «Власне ім'я ПРІЗВИЩЕ» (наприклад, «Прізвище Ім'я По \
                        батькові», як у ЄДР)",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "organization",
                "directorName",
                "Нічого не робіть, якщо підпис у друкованих формах правильний; інакше запишіть ПІБ у форматі «Власне ім'я ПРІЗВИЩЕ»",
            ),
        },
        /// The organization is outside м. Київ (by its КАТОТТГ code), but its tax cards keep
        /// Treasury accounts in м. Київ, the ones a new database is seeded with (Обмеження 0.21.0
        /// п. 8), while taxes are credited to the budget of the payer's community. The program does
        /// not put accounts of other communities in their place; the notice names the cards
        /// (`catalogs::organization::kyiv_tax_payees`).
        OrgTaxPayeesOfKyiv = "engine.org_tax_payees_of_kyiv" => NoticeSpec {
            label: "Рахунки Казначейства у м. Києві в картках податків організації з іншої громади",
            kind: NoticeKind::Warning,
            condition: "Код за КАТОТТГ організації (картки чи адреси) — не м. Київ, а в картках \
                        податків отримувач — орган Казначейства чи ДПС у м. Києві або рахунок з \
                        переліку рахунків м. Києва",
            norm: NoticeNorm::law(
                "Бюджетний кодекс України",
                "ст. 64 (доходи бюджетів територіальних громад); рахунки — за податковою адресою платника",
            ),
            fix: Fix::catalog(
                "tax",
                "Укажіть у картках цих податків найменування, код і рахунок отримувача з переліку \
                 рахунків ГУ ДПС своєї області",
            ),
        },
    }
}
