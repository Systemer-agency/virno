//! This module's part of the demo template `demo_it_diia` (`engine::demo`): in the third month the
//! participants decide on the previous year's dividends with the document «Нарахування дивідендів».
//! The cash part pays them on the 23rd (`payable.dividends`), and the closing part enters the tax
//! on withdrawn capital «на підставі» each payment (`payment.dividends`). The part spans several
//! years: in a volume database the participants decide on dividends once a year, in the same month.

use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::demo::{Demo, DemoPart, amount_of, id_in};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use kernel::{Address, Percent};
use serde::Serialize;

use crate::documents::dividends_accrual::{
    DividendsAccrual, DividendsHeader as Dh, DividendsTables, ParticipantRow,
};

const IT_DIIA: &str = "demo_it_diia";
/// The role of the founder, an individual, among the participants.
const FOUNDER: &str = "cp.founder";
/// The dividends of the story's decision (грн).
const STORY_DIVIDENDS: i64 = 600_000;
/// The object of taxation of the profit tax for the year before the story (line 04 of its return,
/// fictional). The story's dividends exceed it by 150 000.00, which is the base of the tax on
/// withdrawn capital (п. 60 підрозд. 4 розд. XX ПКУ).
const STORY_PROFIT_OBJECT: i64 = 450_000;
/// A later year distributes at most this share of the retained earnings, in ‰.
const PAYOUT_PER_MILLE: i64 = 500;
/// …rounded down to whole tens of thousands (грн).
const DIVIDEND_STEP: i64 = 10_000;

/// The dividends to pay a participant (`payable.dividends`, paid by the cash part).
#[derive(Serialize)]
struct DividendDue {
    counterparty: Id,
    amount: Amount,
}

/// A tax withheld from the dividends (`payable.dividend_taxes`, paid by the cash part).
#[derive(Serialize)]
struct TaxWithheld {
    tax: Id,
    amount: Amount,
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::month(IT_DIIA, 140, "Нарахування дивідендів", it_diia_dividends).multi_year());
}

/// `demo_it_diia`, the third month, the 22nd: distributes 600 000.00 of the previous year's profit.
/// The holding (70 %) gets 420 000.00 without withholdings. The founder, an individual (30 %), gets
/// 180 000.00, with ПДФО 5 % 9 000.00 and the military levy 5 % 9 000.00 withheld at the accrual
/// (пп. 167.5.2, 170.5.4 ПКУ: a resident on the special conditions is a payer of the profit tax,
/// п. 136.5; пп. 170.5.5 does not apply because the special conditions run from 1 January of the
/// demo year). To pay: 420 000.00 and 162 000.00. The profit is that of the year before the special
/// conditions, so the decision states its object of taxation, 450 000.00 (п. 60 підрозд. 4 розд. XX
/// ПКУ).
fn it_diia_dividends(demo: &mut Demo<'_, '_>) -> Result<()> {
    let later = demo.year > demo.story_year();
    // The story uses the third month; a later year of a volume database uses the same month of the
    // year.
    let due = if later {
        demo.month == demo.first + 2
    } else {
        demo.index() == 2
    };
    if !due {
        return Ok(());
    }
    let d22 = demo.day(22)?;
    let distributed = if later {
        let amount = yearly_dividends(demo, d22)?;
        if !amount.is_positive() {
            return Ok(());
        }
        amount
    } else {
        Amount::from_int(STORY_DIVIDENDS)
    };
    let holding = demo.r("cp.holding")?;
    // A fictional founder with a РНОКПП of the right check digit (created by the story's decision,
    // found by its role in a later year).
    let founder = match demo.find_ref(FOUNDER) {
        Some(id) => id,
        None => {
            let f = CounterpartyData::F;
            let card = Body::new()
                .set(f.kind, CounterpartyKind::Person)
                .set(f.edrpou, "3077788895".to_string())
                .set(
                    f.address,
                    Address::from_text("01001, м. Київ, вул. Прикладна, 3"),
                );
            let id = demo.catalog(
                Counterparty::CODE,
                "Остапчук Андрій Вікторович",
                card.into(),
            )?;
            demo.set_ref(FOUNDER, id);
            id
        }
    };
    let year = chrono::Datelike::year(&d22);
    // The minutes are numbered from the story's № 3, one meeting a year.
    let minutes = 3 + (year - demo.story_year());
    let header = Body::new()
        .set(
            Dh::F.decision,
            format!(
                "Протокол загальних зборів учасників № {minutes} від {}",
                kernel::format_date_ua(d22)
            ),
        )
        .set(Dh::F.profit_period, super::samples::profit_year(year - 1)?)
        .set(Dh::F.distributed, distributed);
    // The story's profit is that of the year before the special conditions (which run from 1
    // January of the demo year). Its object of taxation (line 04 of that year's return, fictional,
    // below the net profit because of a loss carried from earlier years) reduces the base of the
    // tax on withdrawn capital once (ПКУ абз. 2 п. 60 підрозд. 4 розд. XX).
    let header = if later {
        header
    } else {
        header.set(Dh::F.profit_object, Amount::from_int(STORY_PROFIT_OBJECT))
    };
    let participant = |counterparty: Id, share: i64| {
        Body::new()
            .set(ParticipantRow::F.counterparty, Ref::new(counterparty))
            .set(ParticipantRow::F.share, Percent::from_int(share))
    };
    let tables = Body::new().table(
        DividendsTables::F.participants,
        [participant(holding, 70), participant(founder, 30)],
    );
    let doc = demo.post(DividendsAccrual::CODE, d22, header.into(), tables.into())?;
    let mut payable = Vec::new();
    for r in doc["tables"]["participants"]
        .as_array()
        .into_iter()
        .flatten()
    {
        payable.push(DividendDue {
            counterparty: id_in(&r["counterparty"])?,
            amount: amount_of(r, "net")?,
        });
    }
    demo.put("payable.dividends", payable)?;
    // The ПДФО and the military levy withheld are paid to the budget with the payment of the
    // dividends (ПКУ пп. 168.1.2: «під час виплати оподатковуваного доходу»).
    let totals = &doc["totals"];
    let taxes = [
        TaxWithheld {
            tax: demo.by_code("tax", "pdfo")?,
            amount: amount_of(totals, "pdfo")?,
        },
        TaxWithheld {
            tax: demo.by_code("tax", "military_levy")?,
            amount: amount_of(totals, "militaryLevy")?,
        },
    ];
    demo.put("payable.dividend_taxes", taxes)
}

/// The dividends of a later year of a volume database: half of the retained earnings on the day of
/// the decision (the credit balance of 44 «Нерозподілені прибутки (непокриті збитки)»), rounded
/// down to tens of thousands and at most the story's 600 000.00. Nothing when the company has no
/// retained profit, because dividends are paid out of the net profit.
fn yearly_dividends(demo: &Demo<'_, '_>, on: chrono::NaiveDate) -> Result<Amount> {
    let net = demo.ctx.read().account_net(
        &demo.org,
        &AccountQuery::new(engine::acc::RETAINED_EARNINGS.code()),
        MomentBound::start_of_day(on),
    )?;
    // In thousandths of a kopeck: the share of the retained earnings down to whole steps.
    let share = (-net).to_scaled() * PAYOUT_PER_MILLE;
    let step = Amount::from_int(DIVIDEND_STEP).to_scaled();
    let rounded = Amount::from_scaled(share.div_euclid(step * 1000) * step);
    Ok(rounded.min_of(Amount::from_int(STORY_DIVIDENDS)))
}
