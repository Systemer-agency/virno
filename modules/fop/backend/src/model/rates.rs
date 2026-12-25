//! Statutory parameters of the single tax: the module's legal norms (their typed keys and
//! [`NORM_DEFS`]; the built-in versions are in the data file `norms/fop.yaml`) on top of the
//! engine's minimum wage, subsistence minimum and ЄСВ. The base values of a year are the minimum
//! wage and the subsistence minimum on **1 January** (п. 291.4, п. 293.2 ПКУ; п. 16¹ підрозд. 10
//! розд. XX ПКУ). The minimum ЄСВ uses the minimum wage of the month itself (ст. 8 Закону
//! № 2464-VI).

use engine::norms::keys as norms;
use engine::norms::keys::{Multiple, Norm, NormChoice, NormSwitch, NormVariants, NotInForce, def};
use engine::norms::{Gather, Halt, NormOn, NormSource, gather};
use engine::norms::{
    NUMBER as KD, NormDef, NormGroup, NormKind::Integer as KI, NormVariant, in_group,
};
use engine::prelude::*;
use kernel::Year;
use kernel::{Percent, Rounding, Share};

use crate::model::status::Group;

/// The income limit of single tax group 1 as a number of minimum wages (п. 291.4 ПКУ as amended by
/// Закону № 1017-IX, from 01.01.2021). Before 01.01.2021 it is not in force: the limit was an
/// amount in hryvnias, [`FOP_LIMIT_AMOUNT_G1`].
pub const FOP_LIMIT_MULT_G1: Norm<Multiple, NotInForce> = Norm::multiple(
    def(
        "fop.limit_mult_g1",
        "Ліміт доходу ЄП групи 1, кількість МЗП",
        KD,
        None,
    )
    .single_tax(),
)
.or_not_in_force();
/// The income limit of single tax group 1 in hryvnias, 2012–2020 (п. 291.4 ПКУ before Закону
/// № 1017-IX). From 01.01.2021 it is not in force: the limit is a multiple of the minimum wage,
/// [`FOP_LIMIT_MULT_G1`].
pub const FOP_LIMIT_AMOUNT_G1: Norm<Amount, NotInForce> = Norm::amount(
    def(
        "fop.limit_amount_g1",
        "Ліміт доходу ЄП групи 1, гривень (до 31.12.2020)",
        engine::norms::NormKind::Amount,
        Some(2),
    )
    .single_tax(),
)
.or_not_in_force();
/// The income limit of single tax group 2 as a number of minimum wages (п. 291.4 ПКУ as amended by
/// Закону № 1017-IX, from 01.01.2021). Before 01.01.2021 it is not in force: the limit was an
/// amount in hryvnias, [`FOP_LIMIT_AMOUNT_G2`].
pub const FOP_LIMIT_MULT_G2: Norm<Multiple, NotInForce> = Norm::multiple(
    def(
        "fop.limit_mult_g2",
        "Ліміт доходу ЄП групи 2, кількість МЗП",
        KD,
        None,
    )
    .single_tax(),
)
.or_not_in_force();
/// The income limit of single tax group 2 in hryvnias, 2012–2020 (п. 291.4 ПКУ before Закону
/// № 1017-IX). From 01.01.2021 it is not in force: the limit is a multiple of the minimum wage,
/// [`FOP_LIMIT_MULT_G2`].
pub const FOP_LIMIT_AMOUNT_G2: Norm<Amount, NotInForce> = Norm::amount(
    def(
        "fop.limit_amount_g2",
        "Ліміт доходу ЄП групи 2, гривень (до 31.12.2020)",
        engine::norms::NormKind::Amount,
        Some(2),
    )
    .single_tax(),
)
.or_not_in_force();
/// The income limit of single tax group 3 as a number of minimum wages (п. 291.4 ПКУ as amended by
/// Закону № 1017-IX, from 01.01.2021). Before 01.01.2021 it is not in force: the limit was an
/// amount in hryvnias, [`FOP_LIMIT_AMOUNT_G3`].
pub const FOP_LIMIT_MULT_G3: Norm<Multiple, NotInForce> = Norm::multiple(
    def(
        "fop.limit_mult_g3",
        "Ліміт доходу ЄП групи 3, кількість МЗП",
        KD,
        None,
    )
    .single_tax(),
)
.or_not_in_force();
/// The income limit of single tax group 3 in hryvnias, 2012–2020 (п. 291.4 ПКУ before Закону
/// № 1017-IX). From 01.01.2021 it is not in force: the limit is a multiple of the minimum wage,
/// [`FOP_LIMIT_MULT_G3`].
pub const FOP_LIMIT_AMOUNT_G3: Norm<Amount, NotInForce> = Norm::amount(
    def(
        "fop.limit_amount_g3",
        "Ліміт доходу ЄП групи 3, гривень (до 31.12.2020)",
        engine::norms::NormKind::Amount,
        Some(2),
    )
    .single_tax(),
)
.or_not_in_force();
/// Максимальна ставка ЄП 1 групи, частка бази [`FOP_G1_MAX_RATE_BASE`] (п. 293.2 ПКУ).
pub const FOP_G1_MAX_RATE_SHARE: Norm<Share> = Norm::share(def(
    "fop.g1_max_rate_share",
    "Максимальна ставка ЄП групи 1, частка бази (МЗП до 2017 року, прожитковий мінімум з 2017 року)",
    KD,
    None,
).single_tax());

/// What group 1's maximum rate is a share of (п. 293.1, 293.2 ПКУ): the minimum wage on 1 January
/// in 2012–2016, the subsistence minimum of the able-bodied from 01.01.2017 (Закон № 1791-VIII).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum G1RateBase {
    /// Мінімальна заробітна плата на 1 січня.
    MinWage,
    /// Прожитковий мінімум для працездатних осіб на 1 січня.
    SubsistenceMin,
}

impl NormVariants for G1RateBase {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "MIN_WAGE",
            label: "мінімальна заробітна плата на 1 січня",
        },
        NormVariant {
            code: "SUBSISTENCE_MIN",
            label: "прожитковий мінімум для працездатних осіб на 1 січня",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "MIN_WAGE" => Some(G1RateBase::MinWage),
            "SUBSISTENCE_MIN" => Some(G1RateBase::SubsistenceMin),
            _ => None,
        }
    }
}

/// База максимальної ставки ЄП 1 групи (п. 293.2 ПКУ).
pub const FOP_G1_MAX_RATE_BASE: NormChoice<G1RateBase> = NormChoice::new(def(
    "fop.g1_max_rate_base",
    "База максимальної ставки ЄП групи 1 (п. 293.2 ПКУ): мінімальна заробітна плата чи прожитковий мінімум на 1 січня",
    engine::norms::NormKind::Code,
    None,
).single_tax());
/// Максимальна ставка ЄП 2 групи, частка МЗП (п. 293.2 ПКУ).
pub const FOP_G2_MAX_RATE_SHARE: Norm<Share> = Norm::share(
    def(
        "fop.g2_max_rate_share",
        "Максимальна ставка ЄП групи 2, частка МЗП",
        KD,
        None,
    )
    .single_tax(),
);
/// Ставка ЄП 3 групи (платник ПДВ) (п. 293.3 ПКУ).
pub const FOP_G3_RATE_VAT: Norm<Percent> = Norm::rate(
    def(
        "fop.g3_rate_vat",
        "Ставка ЄП групи 3 (платник ПДВ)",
        KD,
        None,
    )
    .single_tax(),
);
/// Ставка ЄП 3 групи (неплатник ПДВ) (п. 293.3 ПКУ).
pub const FOP_G3_RATE_NOVAT: Norm<Percent> = Norm::rate(
    def(
        "fop.g3_rate_novat",
        "Ставка ЄП групи 3 (неплатник ПДВ)",
        KD,
        None,
    )
    .single_tax(),
);
/// The single tax rate of group 3 under the martial law regime (п. 9 підрозд. 8 розд. XX ПКУ): 2 %
/// of income from 01.04.2022 to 31.07.2023 (laws № 2120-IX, № 2142-IX, № 3219-IX). Outside the
/// version the regime is not in force: a status with the 2 % rate is rejected, and after the
/// version ends the payer returns to the previous rate (п. 9-1;
/// [`crate::model::status::Timeline::load`]).
pub const FOP_G3_RATE_MARTIAL: Norm<Percent, NotInForce> = Norm::rate(def(
    "fop.g3_rate_martial",
    "Ставка ЄП третьої групи в режимі воєнного стану (2 %, п. 9 підрозд. 8 розд. XX ПКУ; податковий період — місяць)",
    KD,
    None,
))
.or_not_in_force();
/// The income limit for 2023 after the 2 % regime (пп. 9-1.4.3 п. 9-1 підрозд. 8 розд. XX ПКУ,
/// Закон № 3219-IX): the limit of п. 291.4 in proportion to the calendar months of the year in
/// which the payer did not apply the regime of п. 9 ([`proportional_limit`]). The switch applies to
/// 2023 only.
pub const FOP_LIMIT_PROPORTIONAL_AFTER_MARTIAL: NormSwitch = NormSwitch::new(def(
    "fop.limit_proportional_after_martial",
    "Ліміт доходу ЄП за рік — пропорційно місяцям без режиму 2 % (пп. 9-1.4.3 п. 9-1 підрозд. 8 розд. XX ПКУ)",
    KI,
    None,
));
/// The income through digital platforms counts toward the income limit whether the person received it
/// as an entrepreneur or not (п. 292.17 ПКУ, added by Закон № 4903-IX, from 01.01.2027).
/// chekchek counts only the income of the book, so from this date the limit says what it leaves out
/// ([`crate::queries::limit::platform_income_notice`]).
pub const FOP_PLATFORM_INCOME_IN_LIMIT: NormSwitch = NormSwitch::new(
    def(
        "fop.platform_income_in_limit",
        "До обсягу доходу для ліміту ЄП входить і дохід через цифрові платформи, отриманий не як підприємець (п. 292.17 ПКУ)",
        KI,
        None,
    )
    .single_tax(),
);
/// A legal entity is a single tax payer of the third group (пп. 3 п. 291.4 ПКУ as amended by Закон
/// № 71-VIII: «третя група — фізичні особи — підприємці … та юридичні особи — суб'єкти
/// господарювання будь-якої організаційно-правової форми»). It is a switch. No version, or `0`,
/// means the years 2012–2014, when a legal entity was a payer of the fourth group (5 000 000
/// гривень, up to 50 employees; 3 % / 5 %) or, from 12.08.2012, of the sixth (20 000 000 гривень; 7
/// % / 10 %, and 5 % / 7 % as amended from 01.01.2013, Закон № 5503-VI). chekchek does not support
/// these groups: it rejects the single tax of a legal entity for those years
/// ([`LEGAL_ENTITY_BEFORE_GROUP3`]) as a limitation of the program.
pub const FOP_LEGAL_ENTITY_GROUP3: NormSwitch = NormSwitch::new(
    def(
        "fop.legal_entity_group3",
        "Юридична особа — платник єдиного податку третьої групи (пп. 3 п. 291.4 ПКУ)",
        KI,
        None,
    )
    .single_tax(),
);

/// The refusal of the single tax of a legal entity on a date [`FOP_LEGAL_ENTITY_GROUP3`] is not in
/// force (the groups 4 and 6 of п. 291.4 ПКУ before Закон № 71-VIII).
pub const LEGAL_ENTITY_BEFORE_GROUP3: &str = "Єдиний податок юридичної особи за періоди до 01.01.2015 програма не веде: до Закону № 71-VIII юридична особа була платником четвертої групи (середньооблікова кількість працівників до 50 осіб, дохід до 5 000 000 гривень, ставки 3 і 5 відсотків — пп. 4 п. 291.4, пп. 293.3.1 ПКУ в редакції від 01.01.2012) або, з 12.08.2012, шостої групи (дохід до 20 000 000 гривень, ставки 7 і 10 відсотків, у редакції від 01.01.2013 (Закон № 5503-VI) — 5 і 7 відсотків — пп. 6 п. 291.4, пп. 293.3.2 ПКУ в редакції Закону № 5083-VI), а не третьої групи, ліміт і ставки якої рахує програма.";

/// Whether the single tax of the organization `org` on `date` is outside what the program keeps:
/// a legal entity while [`FOP_LEGAL_ENTITY_GROUP3`] is not in force.
pub fn legal_entity_before_group3(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
) -> Result<bool> {
    Ok(
        crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal
            && !FOP_LEGAL_ENTITY_GROUP3.in_force(ctx, date)?,
    )
}

/// The edition of the declaration form for a legal entity that pays the single tax (наказ Мінфіну
/// від 19.06.2015 № 578), chosen by the last day of the reporting period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegalDeclarationForm {
    /// The form of the order № 578 as amended by the order № 369 of 17.03.2017 (the order № 752 of
    /// 09.12.2020 changed only the forms of a FOP and of the 4th group).
    Order369,
    /// The edition of the order № 394 of 24.11.2022 with the changes of the order № 438.
    Order394,
    /// The edition of the order № 57 of 31.01.2025 — J0103509 with the military levy.
    Order57,
}

impl LegalDeclarationForm {
    /// The order behind the edition, as the declaration names it.
    pub fn edition(self) -> &'static str {
        match self {
            LegalDeclarationForm::Order369 => {
                "наказ Мінфіну № 578 зі змінами, внесеними наказом № 369 від 17.03.2017"
            }
            LegalDeclarationForm::Order394 => {
                "наказ Мінфіну № 578 у ред. наказу № 394 від 24.11.2022 зі змінами, внесеними наказом № 438"
            }
            LegalDeclarationForm::Order57 => {
                "наказ Мінфіну № 578 у ред. наказу № 57 від 31.01.2025 (J0103509)"
            }
        }
    }
}

impl NormVariants for LegalDeclarationForm {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "ORDER_369",
            label: "форма наказу № 578 зі змінами наказу № 369",
        },
        NormVariant {
            code: "ORDER_394",
            label: "форма наказу № 578 у ред. наказу № 394",
        },
        NormVariant {
            code: "ORDER_57",
            label: "форма наказу № 578 у ред. наказу № 57 (J0103509)",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "ORDER_369" => Some(LegalDeclarationForm::Order369),
            "ORDER_394" => Some(LegalDeclarationForm::Order394),
            "ORDER_57" => Some(LegalDeclarationForm::Order57),
            _ => None,
        }
    }
}

/// The edition of a legal entity's declaration form on the last day of the period.
pub const FOP_LEGAL_DECLARATION_FORM: NormChoice<LegalDeclarationForm, NotInForce> = NormChoice::new(def(
    "fop.legal_declaration_form",
    "Редакція форми декларації платника єдиного податку — юридичної особи (наказ Мінфіну № 578) за останнім днем звітного періоду",
    engine::norms::NormKind::Code,
    None,
).single_tax())
.or_not_in_force();

/// Ставка ЄП із суми перевищення ліміту (п. 293.4 ПКУ).
pub const FOP_EXCESS_RATE: Norm<Percent> = Norm::rate(
    def(
        "fop.excess_rate",
        "Ставка ЄП із суми перевищення ліміту",
        KD,
        None,
    )
    .single_tax(),
);
/// The military levy of a ФОП in groups 1, 2 and 4 as a share of the minimum wage per month (п. 16¹
/// підрозд. 10 розд. XX ПКУ): from 01.01.2025 (Закон № 4015-IX). Before that single tax payers paid
/// no levy, so the norm is not in force then (without a version, the annual values of 2022–2024,
/// which read the norm, would fail).
pub const FOP_ML_G124_SHARE: Norm<Share, NotInForce> = Norm::share(def(
    "fop.ml_g124_share",
    "Військовий збір ФОП 1, 2, 4 груп, частка МЗП на місяць",
    KD,
    None,
))
.or_not_in_force();
/// Військовий збір ФОП 3 групи, частка доходу (п. 16¹ підрозд. 10 розд. XX ПКУ): з 01.01.2025, як
/// [`FOP_ML_G124_SHARE`].
pub const FOP_ML_G3_RATE: Norm<Percent, NotInForce> = Norm::rate(def(
    "fop.ml_g3_rate",
    "Військовий збір ФОП групи 3, частка доходу",
    KD,
    None,
))
.or_not_in_force();
/// Максимальна кількість найманих осіб ЄП 1 групи (п. 291.4 ПКУ).
pub const FOP_G1_MAX_EMPLOYEES: Norm<u32> = Norm::count(
    def(
        "fop.g1_max_employees",
        "Максимальна кількість найманих осіб ЄП групи 1",
        KI,
        None,
    )
    .single_tax(),
);
/// Максимальна кількість найманих осіб ЄП 2 групи (п. 291.4 ПКУ).
pub const FOP_G2_MAX_EMPLOYEES: Norm<u32> = Norm::count(
    def(
        "fop.g2_max_employees",
        "Максимальна кількість найманих осіб ЄП групи 2",
        KI,
        None,
    )
    .single_tax(),
);
/// The right of a ФОП not to charge or pay ЄСВ за себе during martial law (п. 9-19 розд. VIII
/// Закону № 2464-VI). It is a switch: «так» from 01.03.2022 with no end, suspended by the budget
/// laws for 2025 and 2026 (temporary versions «ні»). After a temporary version ends, the right
/// returns by the letter of the law. It is a right, not a duty: the FOP's status chooses it
/// ([`crate::model::status::EsvExemption::Martial`]).
pub const FOP_ESV_MARTIAL_EXEMPTION: NormSwitch = NormSwitch::new(def(
    "fop.esv_martial_exemption",
    "Право ФОП не сплачувати ЄСВ за себе під час воєнного стану (п. 9-19 розд. VIII Закону № 2464-VI)",
    KI,
    None,
));

/// What chekchek says of a quarter before 01.01.2016, when [`FOP_GENERAL_ADVANCE_DAY`] is not in
/// force: the advances of a ФОП on the general system followed another rule (a limitation of
/// chekchek, `engine/docs/help`).
pub const GENERAL_ADVANCE_BEFORE_2016: &str = "Авансові платежі ПДФО підприємця на загальній системі за періоди до 01.01.2016 програма не розраховує: до Закону № 909-VIII їх сплачували по 25 % річної суми податку за минулий рік до 15 березня, 15 травня, 15 серпня і 15 листопада (пп. 177.5.1 ПКУ в редакції до 01.01.2016). Нарахуйте аванс ручною операцією.";

/// A ФОП on the general system pays the ПДФО advances «до» this day of the month after the quarter
/// (п. 177.5.1 ПКУ), so the last day is the day before (`domain::calendar::general_advance`).
pub const FOP_GENERAL_ADVANCE_DAY: Norm<u32, NotInForce> = Norm::whole(def(
    "fop.general_advance_day",
    "Авансові внески ПДФО ФОП на загальній системі — до цього числа місяця, наступного за кварталом; останній день — попереднє число (п. 177.5.1 ПКУ)",
    KI,
    None,
))
.or_not_in_force();

/// The application after the income limit is exceeded is due no later than this day, inclusive, of
/// the month after the quarter of the excess (п. 293.8 ПКУ: «не пізніше 20 числа місяця, наступного
/// за календарним кварталом, у якому допущено перевищення»). The norm is read on the day of the
/// excess; for a date without a version, no deadline for the application is shown.
pub const FOP_LIMIT_EXCESS_APPLICATION_DAY: Norm<u32, NotInForce> = Norm::whole(def(
    "fop.limit_excess_application_day",
    "Заява після перевищення ліміту доходу — не пізніше цього числа місяця, наступного за кварталом перевищення (п. 293.8 ПКУ)",
    KI,
    None,
))
.or_not_in_force();

/// A minimum term of the depreciation of an entrepreneur, whole years (the table of пп. 177.4.9 ПКУ,
/// in force from 01.01.2017); before it an entrepreneur had no depreciation in the expenses.
const fn min_term(code: &'static str, label: &'static str) -> Norm<u32, NotInForce> {
    Norm::whole(def(code, label, KI, None)).or_not_in_force()
}

/// Група 1: «капітальні витрати на поліпшення земель, не пов'язані з будівництвом».
pub const FOP_MIN_TERM_LAND_IMPROVEMENT: Norm<u32, NotInForce> = min_term(
    "fop.min_term_land_improvement",
    "Амортизація ФОП на загальній системі: мінімальний строк групи 1 (поліпшення земель), років (пп. 177.4.9 ПКУ)",
);
/// Група 2: «будівлі, споруди, передавальні пристрої».
pub const FOP_MIN_TERM_BUILDING: Norm<u32, NotInForce> = min_term(
    "fop.min_term_building",
    "Амортизація ФОП на загальній системі: мінімальний строк групи 2 (будівлі, споруди, передавальні пристрої), років (пп. 177.4.9 ПКУ)",
);
/// Група 3: «машини, обладнання, тварини, багаторічні насадження та інше».
pub const FOP_MIN_TERM_EQUIPMENT: Norm<u32, NotInForce> = min_term(
    "fop.min_term_equipment",
    "Амортизація ФОП на загальній системі: мінімальний строк групи 3 (машини, обладнання та інше), років (пп. 177.4.9 ПКУ)",
);
/// Група 4: «нематеріальні активи».
pub const FOP_MIN_TERM_INTANGIBLE: Norm<u32, NotInForce> = min_term(
    "fop.min_term_intangible",
    "Амортизація ФОП на загальній системі: мінімальний строк групи 4 (нематеріальні активи), років (пп. 177.4.9 ПКУ)",
);

/// How ЄСВ за себе of a FOP on the general system is an expense of the year: the
/// variants of [`FOP_GENERAL_ESV_EXPENSE_BASIS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EsvExpenseBasis {
    /// The contribution accrued for the months of the range (the former rule).
    Accrued,
    /// The contribution paid within the range (Порядок № 261, п. 177.2 ПКУ).
    Paid,
}

impl NormVariants for EsvExpenseBasis {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "ACCRUED",
            label: "нарахований за місяці періоду",
        },
        NormVariant {
            code: "PAID",
            label: "сплачений у періоді",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "ACCRUED" => Some(EsvExpenseBasis::Accrued),
            "PAID" => Some(EsvExpenseBasis::Paid),
            _ => None,
        }
    }
}

/// Which ЄСВ за себе of a ФОП on the general system is an expense of the year: the one accrued for
/// its months (ACCRUED) or the one paid in the period (PAID). The year from which chekchek counts
/// by the payment is dated data: the version PAID from 01.01.2026 rests on the accepted reading
/// (п. 177.2, пп. 177.4.3 ПКУ did not change; the way chekchek counts did), and earlier years stay
/// as they were declared.
pub const FOP_GENERAL_ESV_EXPENSE_BASIS: NormChoice<EsvExpenseBasis> = NormChoice::new(def(
    "fop.general_esv_expense_basis",
    "ЄСВ за себе ФОП на загальній системі як витрата",
    engine::norms::NormKind::Code,
    None,
));

/// The module's legal norms, in the group «ФОП» (`m.norms`: `norms.list`, the checks of
/// `norms.versions.set`).
pub const NORM_DEFS: &[NormDef] = &in_group(
    NormGroup::Fop,
    [
        FOP_LIMIT_MULT_G1.def(),
        FOP_LIMIT_MULT_G2.def(),
        FOP_LIMIT_MULT_G3.def(),
        FOP_LIMIT_AMOUNT_G1.def(),
        FOP_LIMIT_AMOUNT_G2.def(),
        FOP_LIMIT_AMOUNT_G3.def(),
        FOP_G1_MAX_RATE_SHARE.def(),
        FOP_G1_MAX_RATE_BASE.def(),
        FOP_G2_MAX_RATE_SHARE.def(),
        FOP_G3_RATE_VAT.def(),
        FOP_G3_RATE_NOVAT.def(),
        FOP_G3_RATE_MARTIAL.def(),
        FOP_LIMIT_PROPORTIONAL_AFTER_MARTIAL.def(),
        FOP_PLATFORM_INCOME_IN_LIMIT.def(),
        FOP_LEGAL_DECLARATION_FORM.def(),
        FOP_EXCESS_RATE.def(),
        FOP_ML_G124_SHARE.def(),
        FOP_ML_G3_RATE.def(),
        FOP_G1_MAX_EMPLOYEES.def(),
        FOP_G2_MAX_EMPLOYEES.def(),
        FOP_ESV_MARTIAL_EXEMPTION.def(),
        FOP_GENERAL_ESV_EXPENSE_BASIS.def(),
        FOP_GENERAL_ADVANCE_DAY.def(),
        FOP_LIMIT_EXCESS_APPLICATION_DAY.def(),
        FOP_LEGAL_ENTITY_GROUP3.def(),
        FOP_MIN_TERM_LAND_IMPROVEMENT.def(),
        FOP_MIN_TERM_BUILDING.def(),
        FOP_MIN_TERM_EQUIPMENT.def(),
        FOP_MIN_TERM_INTANGIBLE.def(),
    ],
);

/// The income limit of a group for `year` (п. 291.4 ПКУ). From 2021 it is a multiple of the minimum
/// wage on 1 January, `mw` (Закон № 1017-IX). In 2012–2020 it is the amount in hryvnias in force at
/// the end of the year (Закон № 540-IX raised the limits from 02.04.2020 without a transitional
/// rule, so the year's income is measured against the raised limit; the ДПС position is
/// unverified). If there is neither, the year is before the single tax profile (01.01.2012), and
/// the error names that earliest date.
fn limit<S: NormSource + ?Sized>(
    g: &mut Gather<'_, S>,
    year: Year,
    mult: Norm<Multiple, NotInForce>,
    amount: Norm<Amount, NotInForce>,
    mw: Amount,
) -> std::result::Result<Amount, Halt> {
    if let Some(m) = g.maybe_on(mult, year.first_day())? {
        return Ok(m.of(mw, Rounding::Kopeck));
    }
    match g.maybe_on(amount, year.last_day())? {
        Some(a) => Ok(a),
        None => {
            let floors = engine::accounting::tax_profile::AccountingFloors::load(g.reads())?;
            Err(Halt::Failed(Error::validation(format!(
                "Ліміт доходу єдиного податку за {} рік програма не визначає: рік раніше за нижню межу обліку платника єдиного податку {}",
                year.get(),
                kernel::format_date_ua(floors.single)
            ))))
        }
    }
}

/// Values of the year that depend on the minimum wage and subsistence minimum on 1 January.
#[derive(Debug, Clone, PartialEq)]
pub struct YearRates {
    pub year: i32,
    /// Мінімальна заробітна плата на 1 січня.
    pub min_wage: Amount,
    /// Прожитковий мінімум для працездатних осіб на 1 січня.
    pub subsistence: Amount,
    /// The income limits of groups 1–3 (167 / 834 / 1167 minimum wages from 2021, amounts in
    /// hryvnias before that, п. 291.4 ПКУ).
    pub limits: [Amount; 3],
    /// The maximum monthly rates of groups 1 and 2: 10 % of the subsistence minimum (before 2017,
    /// 10 % of the minimum wage) and 20 % of the minimum wage (п. 293.2 ПКУ).
    pub max_fixed_rate: [Amount; 2],
    /// Військовий збір 1, 2, 4 груп на місяць (10 % МЗП, п. 16¹ підрозд. 10 розд. XX ПКУ).
    pub military_levy_monthly: Amount,
    /// The rates of group 3: 3 % (a VAT payer) and 5 %; 15 % over the limit (пп. 293.3, 293.4 ПКУ).
    pub rate_vat: Percent,
    pub rate_novat: Percent,
    pub rate_excess: Percent,
    /// The military levy of group 3: 1 % of income.
    pub military_levy_rate: Percent,
    /// Граничні кількості найманих осіб 1 і 2 груп (п. 291.4 ПКУ).
    pub max_employees: [i64; 2],
}

impl YearRates {
    /// The codes of the norms the values of the year are made of (what a rule that reads them
    /// declares, `RuleMeta::reads_norms`).
    pub const NORMS: [&'static str; 17] = [
        norms::MIN_WAGE.code(),
        norms::SUBSISTENCE_MIN_ABLE.code(),
        FOP_LIMIT_MULT_G1.code(),
        FOP_LIMIT_MULT_G2.code(),
        FOP_LIMIT_MULT_G3.code(),
        FOP_LIMIT_AMOUNT_G1.code(),
        FOP_LIMIT_AMOUNT_G2.code(),
        FOP_LIMIT_AMOUNT_G3.code(),
        FOP_G1_MAX_RATE_SHARE.code(),
        FOP_G2_MAX_RATE_SHARE.code(),
        FOP_ML_G124_SHARE.code(),
        FOP_G3_RATE_VAT.code(),
        FOP_G3_RATE_NOVAT.code(),
        FOP_EXCESS_RATE.code(),
        FOP_ML_G3_RATE.code(),
        FOP_G1_MAX_EMPLOYEES.code(),
        FOP_G2_MAX_EMPLOYEES.code(),
    ];

    /// The year's values. Every amount of the year is a multiple or a share of the minimum wage or
    /// the subsistence minimum on 1 January, rounded to the kopeck (the general rule for amounts,
    /// `Rounding::Kopeck`). A norm without a version on 1 January gives «Норму … не задано».
    pub fn load(ctx: &dyn engine::BoundedReads, year: Year) -> Result<Self> {
        Ok(Self::read(ctx, year)?.required()?.into_value())
    }

    /// [`YearRates::load`] as a dated fact: the gap of the first norm without a version on
    /// 1 January is a variant (a rule of the books reads it through the check).
    pub fn read<S: NormSource + ?Sized>(src: &S, year: Year) -> Result<NormOn<Self>> {
        let k = Rounding::Kopeck;
        gather(src, year.first_day(), |g| {
            let d = g.date();
            let mw = g.get(norms::MIN_WAGE)?;
            let pm = g.get(norms::SUBSISTENCE_MIN_ABLE)?;
            Ok(YearRates {
                year: year.get(),
                min_wage: mw,
                subsistence: pm,
                limits: [
                    limit(g, year, FOP_LIMIT_MULT_G1, FOP_LIMIT_AMOUNT_G1, mw)?,
                    limit(g, year, FOP_LIMIT_MULT_G2, FOP_LIMIT_AMOUNT_G2, mw)?,
                    limit(g, year, FOP_LIMIT_MULT_G3, FOP_LIMIT_AMOUNT_G3, mw)?,
                ],
                max_fixed_rate: [
                    // What the share is taken of depends on the date: the minimum wage before 2017,
                    // the subsistence minimum from 2017 (п. 293.2 ПКУ, Закон № 1791-VIII). It is a
                    // choice read from the database; its gap is the «не задано» of the posting.
                    match FOP_G1_MAX_RATE_BASE.on(g.reads(), d)? {
                        G1RateBase::MinWage => mw,
                        G1RateBase::SubsistenceMin => pm,
                    }
                    .part(g.get(FOP_G1_MAX_RATE_SHARE)?, k),
                    mw.part(g.get(FOP_G2_MAX_RATE_SHARE)?, k),
                ],
                // Single tax payers pay the levy from 01.01.2025; before that there is none.
                military_levy_monthly: match g.maybe(FOP_ML_G124_SHARE)? {
                    Some(share) => mw.part(share, k),
                    None => Amount::ZERO,
                },
                rate_vat: g.get(FOP_G3_RATE_VAT)?,
                rate_novat: g.get(FOP_G3_RATE_NOVAT)?,
                rate_excess: g.get(FOP_EXCESS_RATE)?,
                military_levy_rate: match g.maybe(FOP_ML_G3_RATE)? {
                    Some(rate) => rate,
                    None => Percent::ZERO,
                },
                max_employees: [
                    i64::from(g.get(FOP_G1_MAX_EMPLOYEES)?),
                    i64::from(g.get(FOP_G2_MAX_EMPLOYEES)?),
                ],
            })
        })
    }

    /// The single tax of `income` at `rate`, to the kopeck.
    pub fn tax(income: Amount, rate: Percent) -> Amount {
        income.percent(rate, Rounding::Kopeck)
    }

    /// A legal entity's single tax on `income` at double `rate` (п. 293.5 ПКУ: «у подвійному
    /// розмірі ставок, визначених пунктом 293.3»), to the kopeck: the exact tax at the rate,
    /// doubled, then rounded once.
    pub fn double_tax(income: Amount, rate: Percent) -> Amount {
        let once = income.exact() * rate;
        (once + once).round(Rounding::Kopeck)
    }

    /// Income limit of a group (the general system has none).
    pub fn limit(&self, group: Group) -> Option<Amount> {
        match group {
            Group::G1 => Some(self.limits[0]),
            Group::G2 => Some(self.limits[1]),
            Group::G3 => Some(self.limits[2]),
        }
    }
}

/// ЄСВ values of a month: minimum and maximum base and the rate (ст. 7, 8 Закону № 2464-VI).
#[derive(Debug, Clone, PartialEq)]
pub struct EsvRates {
    pub min_wage: Amount,
    pub rate: Percent,
    /// Максимальна база: 20 МЗП (п. 4 ч. 1 ст. 1 Закону № 2464-VI).
    pub max_base: Amount,
    /// Whether the right of a ФОП not to pay ЄСВ за себе during martial law (п. 9-19 розд. VIII
    /// Закону № 2464-VI) is in force this month: from 01.03.2022, suspended by the State Budget
    /// laws for 2025 and 2026. It exempts only a ФОП whose status chose this right.
    pub martial_exemption: bool,
}

impl EsvRates {
    /// The codes of the month's norms (the martial law switch is read from the database).
    pub const NORMS: [&'static str; 3] = [
        norms::MIN_WAGE.code(),
        norms::ESV_RATE.code(),
        norms::ESV_MAX_BASE_MULT.code(),
    ];

    pub fn load(ctx: &dyn engine::BoundedReads, period: Period) -> Result<Self> {
        Ok(Self::read(ctx, period)?.required()?.into_value())
    }

    /// [`EsvRates::load`] as a dated fact.
    pub fn read<S: NormSource + ?Sized>(src: &S, period: Period) -> Result<NormOn<Self>> {
        let d = period.first_day();
        gather(src, d, |g| {
            let mw = g.get(norms::MIN_WAGE)?;
            // The switch is read for the month the contribution is accrued for (ЄСВ for IV квартал
            // 2024 stays under the right although it is paid in January 2025). A value that is not
            // a switch is an error, never «немає права».
            let martial = FOP_ESV_MARTIAL_EXEMPTION.in_force(g.reads(), d)?;
            // The rate is 22 % from 01.01.2016 (Закон № 909-VIII), and the maximum base is counted
            // in minimum wages from 01.01.2018 (Закон № 2148-VIII). Before that the norm had
            // another form, which chekchek does not compute.
            let rate = g
                .maybe(norms::ESV_RATE)?
                .ok_or_else(|| Halt::Failed(Error::business(norms::ESV_SELF_BEFORE_2016)))?;
            let mult = g
                .maybe(norms::ESV_MAX_BASE_MULT)?
                .ok_or_else(|| Halt::Failed(Error::business(norms::ESV_MAX_BASE_BEFORE_2018)))?;
            Ok(EsvRates {
                min_wage: mw,
                rate,
                max_base: mult.of(mw, Rounding::Kopeck),
                martial_exemption: martial,
            })
        })
    }

    /// A month's minimum contribution: 22 % × the minimum wage of that month (п. 5 ч. 1 ст. 1
    /// Закону № 2464-VI: «на місяць»; under п. 3 ч. 1 ст. 7 a FOP on the simplified system pays no
    /// less). The law has no share of a month, so the month of the state registration and the month
    /// of the termination are also paid in full (Інструкція № 449 розд. IV п. 2 пп. 9 абз. 4: «до
    /// місяця, в якому здійснено державну реєстрацію припинення … включно», LAW).
    pub fn minimum(&self) -> Amount {
        self.of(self.min_wage)
    }

    /// The contribution of a base: 22 % of it, to the kopeck (ст. 8 Закону № 2464-VI).
    pub fn of(&self, base: Amount) -> Amount {
        base.percent(self.rate, Rounding::Kopeck)
    }

    /// Minimum base of a month: the minimum wage of the month.
    pub fn min_base(&self) -> Amount {
        self.min_wage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_esv_is_a_full_month() {
        let r = EsvRates {
            min_wage: Amount::from_int(8647),
            rate: Percent::from_int(22),
            max_base: Amount::from_int(172_940),
            martial_exemption: false,
        };
        // Every month pays 8 647,00 × 22 % = 1 902,34, the month of registration (16.03.2026)
        // included: there is no share by days (п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7 Закону № 2464-VI).
        assert_eq!(r.minimum(), "1902.34".parse().unwrap());
        assert_eq!(r.min_base(), Amount::from_int(8647));
    }
}
