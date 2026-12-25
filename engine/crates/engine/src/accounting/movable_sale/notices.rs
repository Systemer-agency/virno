//! What a purchase of movable property from a natural person says to the accountant about its seller
//! (the catalog: [`EngineSettlementNotice`]).

use kernel::{Amount, Date, Id, Percent, Rounding};

use super::{NOT_WITHHELD_FINE_RATE, PersonSaleFields, SaleStatement, Seller, seller_of};
use crate::Row;
use crate::accounting::policy::NonresidentMovableSale;
use crate::core_catalogs::{CounterpartyData, CounterpartyKind};
use crate::error::Result;
use crate::format::amount as format_amount;
use crate::kinds::Counterparty;
use crate::notice::{EngineSettlementNotice, Notice};
use crate::typed::{FieldSet, Ref};

/// What a purchase buys, for the warnings about its seller ([`seller_warnings`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purchase {
    /// No rows of goods or assets: services only.
    NoGoods,
    /// Goods or assets, no vehicle among them.
    Property,
    /// A row is a vehicle by its card: an asset on 105 «Транспортні засоби», goods of УКТ ЗЕД
    /// 8703 / 8711 ([`is_vehicle_item`], [`is_vehicle_asset`]).
    WithVehicle,
}

impl Purchase {
    /// The purchase of `rows`, where `vehicle` says whether a row is a vehicle.
    pub fn of_rows<T>(rows: &[T], mut vehicle: impl FnMut(&T) -> Result<bool>) -> Result<Self> {
        let mut out = if rows.is_empty() {
            Purchase::NoGoods
        } else {
            Purchase::Property
        };
        for row in rows {
            if vehicle(row)? {
                out = Purchase::WithVehicle;
            }
        }
        Ok(out)
    }
}

/// The notices of a purchase of `org` on `date` about its seller (`purchase` is what the document
/// buys). Without the field «Майно фізичної особи»:
///
/// * a natural person, resident or not: the buyer of movable property from a natural person is the
///   tax agent (п. 173.3 ПКУ);
/// * a ФОП selling a vehicle: if it is his personal property and not goods of his business, the
///   income is from a sale of movable property by a natural person (the wording is neutral because
///   the program cannot tell).
///
/// With it: how a nonresident is taxed ([`nonresident_notice`]) and the taxes the seller says he
/// paid himself ([`paid_himself_notice`]), from the taxes [`super::fill`] computed in `header`.
pub fn seller_warnings(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: Date,
    (counterparty, counterparty_field): (Option<Ref<Counterparty>>, &str),
    header: &Row,
    purchase: Purchase,
) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    if let Some(statement) = SaleStatement::of_header(header)? {
        let Some(seller) = seller_of(ctx, org, date, counterparty)? else {
            return Ok(out);
        };
        let sale = PersonSaleFields::read_draft(header).strict()?;
        // The taxes are blank while the statement is incomplete: nothing to explain yet.
        let (Some(income), Some(rate), Some(pdfo), Some(levy)) = (
            sale.seller_income,
            sale.seller_pdfo_rate,
            sale.seller_pdfo,
            sale.seller_military_levy,
        ) else {
            return Ok(out);
        };
        let taxes = Taxes {
            income,
            rate,
            pdfo,
            levy,
        };
        if let Seller::Nonresident(reading) = seller {
            out.extend(nonresident_notice(
                ctx,
                date,
                &statement,
                reading,
                &taxes,
                counterparty_field,
            )?);
        }
        if sale.seller_paid_taxes == Some(true) {
            out.extend(paid_himself_notice(&taxes));
        }
        return Ok(out);
    }
    if purchase == Purchase::NoGoods {
        return Ok(out);
    }
    let Some(card) = counterparty
        .map(|cp| ctx.catalog_item_opt(&cp.id()))
        .transpose()?
        .flatten()
    else {
        return Ok(out);
    };
    // saturate(input): `seller_warnings` reads the input of a form, a card or a draft before it is
    // saved; the generic check on save names a malformed field
    let data = card.data_draft::<CounterpartyData>().value;
    if super::person_kind(data.kind, data.nonresident_kind).is_some() {
        out.push(
            Notice::new(
                EngineSettlementNotice::MovableSalePersonPropertyMissing,
                "Постачальник — фізична особа: покупець рухомого майна у фізичної особи є податковим агентом і утримує з доходу продавця ПДФО і військовий збір (п. 173.3 ПКУ). Вкажіть у полі «Майно фізичної особи», що купується, — програма розрахує податки й покаже дохід у 4ДФ",
            )
            .at(PersonSaleFields::F.person_property.name()),
        );
    } else if data.kind == Some(CounterpartyKind::Fop) && purchase == Purchase::WithVehicle {
        out.push(
            Notice::new(
                EngineSettlementNotice::MovableSaleFopVehicle,
                format!(
                    "«{}» — ФОП, а придбано транспортний засіб. Якщо підприємець продає особисте майно, а не товар своєї діяльності, дохід оподатковується як продаж рухомого майна фізичною особою (п. 173.1–173.3 ПКУ): оформіть продавця карткою виду «Фізична особа» — програма утримає ПДФО і військовий збір",
                    card.name
                ),
            )
            .at(counterparty_field),
        );
    }
    Ok(out)
}

/// The taxes the document computed ([`super::fill`]).
struct Taxes {
    income: Amount,
    rate: Percent,
    pdfo: Amount,
    levy: Amount,
}

/// How the income of a nonresident seller is taxed: under a treaty, by the cautious reading of
/// п. 173.6 ПКУ (the default), or without the taxes by the relief of п. 173.2, with what the
/// enterprise risks. `None` if the relief does not apply to the sale: 18 % is then due under either
/// reading.
fn nonresident_notice(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    statement: &SaleStatement,
    reading: NonresidentMovableSale,
    taxes: &Taxes,
    counterparty_field: &str,
) -> Result<Option<Notice>> {
    let relief = super::relief_applies(ctx, date, statement)?;
    if reading == NonresidentMovableSale::ResidentRelief && relief {
        return Ok(Some(
            relief_risk(ctx, date, statement, taxes)?.at(counterparty_field),
        ));
    }
    if statement.treaty {
        return Ok(Some(
            Notice::new(
                EngineSettlementNotice::MovableSaleTreatyExemption,
                "Звільнення діє, лише якщо договір з країною продавця віддає право оподатковувати дохід від продажу рухомого майна країні резидентства, і лише за наявності довідки (п. 103.4 ПКУ). Військовий збір програма утримує: податкова вважає, що договори на нього не поширюються (ЗІР 103.02 № 43401)",
            )
            .at(PersonSaleFields::F.treaty_exemption.name()),
        ));
    }
    if reading == NonresidentMovableSale::ResidentRelief {
        return Ok(None);
    }
    let levy = if taxes.levy.is_positive() {
        let rate = super::levy_rate(ctx, date)?;
        format!(
            " і військовий збір {} % ({})",
            percent(rate),
            format_amount(taxes.levy)
        )
    } else {
        String::new()
    };
    // The other reading is named only for a sale it would change: a first one, or one whose order
    // the accountant did not state. A van or a second sale bears 18 % under either.
    let unstated = statement.property.is_light_vehicle() && statement.order.is_none();
    let choice = if relief || unstated {
        ", без пільги першого продажу (п. 173.6 ПКУ). Це обережне прочитання: норма допускає й інше, а консультацій податкової саме про перший продаж автомобіля нерезидентом немає. Інше прочитання вибирається в обліковій політиці, розділ «Рішення платника податків»"
    } else {
        " (п. 173.6 ПКУ)"
    };
    Ok(Some(
        Notice::new(
            EngineSettlementNotice::MovableSaleNonresidentPerson,
            format!(
                "Продавець — фізична особа — нерезидент: програма утримала ПДФО {} % ({}){levy} з усього доходу{choice}. Якщо продавець подав довідку про резидентство країни, з якою Україна має договір про уникнення подвійного оподаткування, позначте це в документі",
                percent(taxes.rate),
                format_amount(taxes.pdfo),
            ),
        )
        .at(counterparty_field),
    ))
}

/// The relief of п. 173.2 ПКУ applied to a nonresident: what the enterprise pays if an audit reads
/// п. 173.6 otherwise. Under a treaty that is the military levy alone.
fn relief_risk(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    statement: &SaleStatement,
    taxes: &Taxes,
) -> Result<Notice> {
    let cautious = NonresidentMovableSale::GeneralRate;
    let (pdfo, levy) = super::nonresident_rates(ctx, date, statement, cautious)?;
    let due =
        taxes.income.percent(pdfo, Rounding::Kopeck) + taxes.income.percent(levy, Rounding::Kopeck);
    let fine = match NOT_WITHHELD_FINE_RATE.on(ctx, date)? {
        Some(rate) => format!(
            ", штраф {} % ({}, п. 125¹.1 ПКУ)",
            percent(rate),
            format_amount(due.percent(rate, Rounding::Kopeck))
        ),
        None => String::new(),
    };
    let otherwise = if statement.treaty {
        format!(
            "нерезидент платить податки з кожного продажу, від ПДФО звільнить міжнародний договір, а військовий збір {} підприємство сплатить своїм коштом",
            format_amount(due)
        )
    } else {
        format!(
            "нерезидент платить {} % з кожного продажу, підприємство сплатить {} своїм коштом",
            percent(pdfo),
            format_amount(due)
        )
    };
    Ok(Notice::new(
        EngineSettlementNotice::MovableSaleNonresidentRelief,
        format!(
            "Податки з доходу продавця-нерезидента не утримано: підприємство обрало в обліковій політиці пільгу першого продажу й для нерезидентів (п. 173.2, 173.6 ПКУ). Прочитання небезспірне: якщо перевірка вважатиме, що {otherwise}{fine} і пеню"
        ),
    ))
}

/// The seller says he paid the taxes of the sale himself: the tax agent withholds them all the same
/// (п. 173.3, пп. 168.1.1 ПКУ; ЗІР 103.07 № 39911 is a position), so they are paid twice. `None` if
/// nothing is withheld.
fn paid_himself_notice(taxes: &Taxes) -> Option<Notice> {
    let withheld: Vec<String> = [("ПДФО", taxes.pdfo), ("військовий збір", taxes.levy)]
        .into_iter()
        .filter(|(_, amount)| amount.is_positive())
        .map(|(what, amount)| format!("{what} {}", format_amount(amount)))
        .collect();
    if withheld.is_empty() {
        return None;
    }
    Some(
        Notice::new(
            EngineSettlementNotice::MovableSaleSellerPaidHimself,
            format!(
                "Продавець повідомив, що сам сплатив податки з цього продажу. Обов'язку покупця це не знімає: юридична особа — сторона договору є податковим агентом (п. 173.3, пп. 168.1.1 ПКУ; так читає норму й податкова — ЗІР 103.07 № 39911), тому програма утримує {} із суми до виплати. Податок опиниться в бюджеті двічі: свою сплату продавець повертає сам як помилкову (ст. 43 ПКУ). Попередьте продавця до розрахунку",
                withheld.join(" і ")
            ),
        )
        .at(PersonSaleFields::F.seller_paid_taxes.name()),
    )
}

/// A rate in a sentence: «18», «1,5».
fn percent(rate: Percent) -> String {
    rate.value().normalize().to_string().replace('.', ",")
}
