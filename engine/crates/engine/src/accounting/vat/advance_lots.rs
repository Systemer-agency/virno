//! A contract's advance by rate: which advances, at which rates, a supply offsets. One rule serves
//! both the VAT entries of the supply (`liability::AdvanceVat`: the VAT of an advance at another
//! rate moves to «Зменшення, що чекає реєстрації РК») and the generator of `mod-vat`, which draws
//! up the calculation of adjustment with the reason code 104 to the tax invoice of that advance, so
//! the entry and the adjustment agree to the kopeck.
//!
//! The cover's advance ([`super::cover::Cover::advance`]) is kept as **lots**: a rise of the
//! advance by an event of `vat_events` is a lot of its document at the rate of the event; a fall
//! takes first from the lots of the event's rate, then from the others, the oldest first (a netting
//! has no rate and takes the oldest). A supply at a rate other than that of the lots it takes
//! changes the nomenclature of the advance (ПКУ п. 192.1; Порядок № 1307 п. 21, 23; ЗІР 101.15
//! № 38041, № 41052, № 37884 — позиція ДПС, допоміжне джерело): аванс 6 000,00 за 20 % (ПДВ
//! 1 000,00), відвантажено ліки на 6 000,00 за 7 % (ПДВ 392,52) — 607,48 ПДВ авансу чекають РК.

use kernel::{Amount, GrossAmount, Id, Moment, MomentBound};

use super::cover::{self, Moved};
use super::{VatRate, VatRateKind, VatRates};
use crate::PostingReads;
use crate::error::{Error, Result};

/// The VAT inside the amount with VAT `gross` at `rate` ([`VatRates::in_gross`]): zero for a rate
/// without VAT (a zero rate or an exemption, ст. 195, 197 ПКУ); an error for a taxed rate that is
/// not in force.
pub fn vat_in_gross(rates: &VatRates, gross: Amount, rate: VatRate) -> Result<Amount> {
    if !rate.is_taxed() {
        return Ok(Amount::ZERO);
    }
    if rates.percent(rate).is_none() {
        return Err(Error::internal(format!(
            "ставки ПДВ {} немає серед чинних ставок",
            rate.code()
        )));
    }
    Ok(rates.in_gross(rate, GrossAmount::from_amount(gross)).vat())
}

/// The rate of a lot of the advance: the rate code of its payment (a taxed rate, a zero rate or an
/// exemption, where the tax invoice on the advance is «Без ПДВ»), or unknown for an advance from
/// the opening balances whose rate the accountant did not give (its tax invoice was drawn up in the
/// previous program, `opening_balance::opening_vat_event`). An unknown rate is not a zero rate:
/// what the shipment takes of it changes no nomenclature here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvanceRate {
    Of(VatRate),
    Unknown,
}

impl AdvanceRate {
    /// The rate of an event of `vat_events`: its code in the attributes (`attrs.vatRate`, written
    /// for every rate without VAT and by the opening balances), else the taxed rate of its basis
    /// points; with no code and no basis points, it is unknown.
    pub fn of_event(rates: &VatRates, code: Option<VatRate>, bp: i64) -> Result<AdvanceRate> {
        if let Some(rate) = code {
            return Ok(AdvanceRate::Of(rate));
        }
        if bp == 0 {
            return Ok(AdvanceRate::Unknown);
        }
        rates.taxed_of_bp(bp).map(AdvanceRate::Of).ok_or_else(|| {
            Error::internal(format!(
                "ставки ПДВ {bp} б. п. немає серед чинних оподатковуваних ставок"
            ))
        })
    }

    /// The rate, when known.
    pub fn known(self) -> Option<VatRate> {
        match self {
            AdvanceRate::Of(r) => Some(r),
            AdvanceRate::Unknown => None,
        }
    }
}

/// The regime of a supply as its tax invoice states it (Порядок № 1307 п. 16 пп. 10, п. 17;
/// ст. 193–197 ПКУ): a tax invoice holds the rows of one regime only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Regime {
    /// A rate of a tax invoice with VAT: 20, 14, 7 %, a zero rate (коди 901, 902).
    Rated,
    /// «Без ПДВ» — exempt (код 903, ст. 197 ПКУ).
    Exempt,
    /// Not an object of VAT (ст. 196 ПКУ): no tax invoice at all.
    NotObject,
}

/// The regime of a rate; `None` for a seller who is not a payer (no tax invoice, ст. 180 ПКУ).
fn regime(rate: VatRate) -> Option<Regime> {
    match rate.kind() {
        VatRateKind::Taxed | VatRateKind::Zero => Some(Regime::Rated),
        VatRateKind::Exempt => Some(Regime::Exempt),
        VatRateKind::NotObject => Some(Regime::NotObject),
        VatRateKind::NonPayer => None,
    }
}

/// What the goods shipped against an advance at another rate change in the tax invoice on the
/// advance (a provisional decision).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Another rate of the same regime (20 % paid, 7 % shipped): the calculation of adjustment with
    /// the code 104, that is, the row of the invoice with «−» and the new rows (Порядок № 1307
    /// п. 21, 23; ЗІР 101.15 № 38041).
    Rate,
    /// Another regime: «Без ПДВ» against a rate with VAT, or a supply that is not an object. One
    /// tax invoice cannot hold rows of both (п. 201.5 ПКУ, п. 17 Порядку № 1307), so the advance
    /// taken leaves its tax invoice by the adjustment with the code 103, and the supply gets a tax
    /// invoice for its regime (none for a supply that is not an object), both dated with the
    /// shipment (ЗІР 101.15 № 41052, 101.12 № 42773).
    Regime,
}

/// A part of a contract's advance at one rate, received by one document (a payment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lot {
    pub recorder: Id,
    pub rate: AdvanceRate,
    /// The amount with VAT and its VAT still open.
    pub gross: Amount,
    pub vat: Amount,
}

/// What a supply at the rate `to` took of a lot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// The document of the lot (the payment the tax invoice on the advance was drawn up on).
    pub recorder: Id,
    pub from: AdvanceRate,
    pub to: VatRate,
    /// The amount with VAT that was taken, and the lot's VAT in it.
    pub gross: Amount,
    pub vat: Amount,
}

impl Taken {
    /// What the supply changes in the tax invoice on the advance it takes ([`Change`]): `None`
    /// for the same rate, for an advance of the opening balances without a rate, for an advance
    /// without a tax invoice (not an object, a seller who is not a payer) and for a seller who is
    /// not a payer.
    pub fn change(&self) -> Option<Change> {
        let AdvanceRate::Of(from) = self.from else {
            return None;
        };
        if from == self.to {
            return None;
        }
        match (regime(from)?, regime(self.to)?) {
            (Regime::NotObject, _) => None,
            (Regime::Rated, Regime::Rated) => Some(Change::Rate),
            (Regime::Exempt, Regime::Exempt) => None,
            _ => Some(Change::Regime),
        }
    }

    /// Whether the supply changes the tax invoice on the advance it takes at all
    /// ([`Taken::change`]); the supply moves the VAT of such parts ([`rate_change_vat`]).
    pub fn changes_rate(&self) -> bool {
        self.change().is_some()
    }

    /// The part's VAT at the rate of the supply (zero for a rate without VAT).
    pub fn vat_at_supply_rate(&self, rates: &VatRates) -> Result<Amount> {
        vat_in_gross(rates, self.gross, self.to)
    }
}

/// The open advance of a contract as lots, the oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lots(Vec<Lot>);

impl Lots {
    /// The lots, the oldest first.
    pub fn lots(&self) -> &[Lot] {
        &self.0
    }

    /// Adds a rise of the advance by the document `recorder` at a rate.
    pub fn add(&mut self, recorder: Id, rate: AdvanceRate, gross: Amount, vat: Amount) {
        if !gross.is_positive() {
            return;
        }
        match self.0.last_mut() {
            Some(l) if l.recorder == recorder && l.rate == rate => {
                l.gross += gross;
                l.vat += vat;
            }
            _ => self.0.push(Lot {
                recorder,
                rate,
                gross,
                vat,
            }),
        }
    }

    /// Takes `gross` for a supply at `to`: from the lots of the same rate first, then from the lots
    /// of the other rates, the oldest first in both. A part of a lot gets its share of the VAT, and
    /// the last part takes the rest of the lot's VAT.
    pub fn take(&mut self, to: VatRate, gross: Amount) -> Vec<Taken> {
        let same = (0..self.0.len()).filter(|&i| self.0[i].rate == AdvanceRate::Of(to));
        let other = (0..self.0.len()).filter(|&i| self.0[i].rate != AdvanceRate::Of(to));
        let order: Vec<usize> = same.chain(other).collect();
        self.take_in(order, gross)
            .into_iter()
            .map(|lot| Taken {
                recorder: lot.recorder,
                from: lot.rate,
                to,
                gross: lot.gross,
                vat: lot.vat,
            })
            .collect()
    }

    /// A fall of the advance at an unknown rate (a netting, a refund without a rate): the lots of
    /// `rate` first when it is known, then the oldest.
    fn take_back(&mut self, rate: AdvanceRate, gross: Amount) {
        match rate {
            AdvanceRate::Of(r) => {
                self.take(r, gross);
            }
            AdvanceRate::Unknown => {
                let order: Vec<usize> = (0..self.0.len()).collect();
                self.take_in(order, gross);
            }
        }
    }

    /// Takes `gross` from the lots in `order` and returns the parts taken, as lots.
    fn take_in(&mut self, order: Vec<usize>, gross: Amount) -> Vec<Lot> {
        let mut want = gross;
        let mut out = Vec::new();
        for i in order {
            if !want.is_positive() {
                break;
            }
            let lot = &mut self.0[i];
            let part = want.min_of(lot.gross);
            if !part.is_positive() {
                continue;
            }
            let vat = if part == lot.gross {
                lot.vat
            } else {
                super::liability::share(lot.vat, part, lot.gross)
            };
            lot.gross -= part;
            lot.vat -= vat;
            want -= part;
            out.push(Lot {
                recorder: lot.recorder,
                rate: lot.rate,
                gross: part,
                vat,
            });
        }
        self.0.retain(|l| l.gross.is_positive());
        out
    }

    /// What a supply of `lines` (`(rate, amount with VAT)`) that offsets `covered` of the advance
    /// takes: the covered part of every rate, in proportion to the amounts of the rates, taken rate
    /// by rate. The uncovered rest is split the same way as the tax invoice on the rest of the
    /// supply splits it (`liability::covered_by_advance_lines`).
    pub fn take_for_supply(
        &mut self,
        lines: &[(VatRate, Amount)],
        covered: Amount,
    ) -> Result<Vec<Taken>> {
        let mut out = Vec::new();
        for (rate, gross) in covered_by_rate(lines, covered)? {
            out.extend(self.take(rate, gross));
        }
        Ok(out)
    }
}

/// The covered part of a supply by rate: merges `lines` by rate (in the order of their first line)
/// and splits the uncovered rest by the amounts of the rates (the largest remainder,
/// `Amount::allocate`).
pub fn covered_by_rate(
    lines: &[(VatRate, Amount)],
    covered: Amount,
) -> Result<Vec<(VatRate, Amount)>> {
    let mut rates: Vec<(VatRate, Amount)> = Vec::new();
    for (rate, g) in lines {
        match rates.iter_mut().find(|(r, _)| r == rate) {
            Some(r) => r.1 += *g,
            None => rates.push((*rate, *g)),
        }
    }
    rates.retain(|(_, g)| g.is_positive());
    let gross: Amount = rates.iter().map(|(_, g)| *g).sum();
    if !covered.is_positive() || !gross.is_positive() {
        return Ok(Vec::new());
    }
    if covered >= gross {
        return Ok(rates);
    }
    let weights: Vec<_> = rates.iter().map(|(_, g)| g.decimal()).collect();
    let rest =
        Amount::allocate(gross - covered, &weights).map_err(|e| Error::internal(e.to_string()))?;
    Ok(rates
        .into_iter()
        .zip(rest)
        .map(|((rate, g), r)| (rate, g - r))
        .filter(|(_, g)| g.is_positive())
        .collect())
}

/// The advance VAT that a rate change moves: the VAT of the parts of lots taken at other rates less
/// the VAT of the same amounts at the rates of the supply. Positive means the advance bore more VAT
/// than the supply (20 % paid, 7 % shipped: 1 000,00 − 392,52 = 607,48; 20 % paid, exempt goods
/// shipped: 1 000,00), and it waits for the registration of the adjustment. Negative means less (7
/// % paid, 20 % shipped; an exempt advance, goods at 20 %), and the supply books the rest on 641.
pub fn rate_change_vat(rates: &VatRates, taken: &[Taken]) -> Result<Amount> {
    let mut out = Amount::ZERO;
    for t in taken.iter().filter(|t| t.changes_rate()) {
        out += t.vat - t.vat_at_supply_rate(rates)?;
    }
    Ok(out)
}

/// The rates of the lines of a supply from their codes (`(rate code, amount with VAT)`): an error
/// for a code that is not a rate.
pub fn supply_lines<'a>(
    lines: impl IntoIterator<Item = (&'a str, Amount)>,
) -> Result<Vec<(VatRate, Amount)>> {
    lines
        .into_iter()
        .map(|(code, gross)| {
            VatRate::parse(code)
                .map(|r| (r, gross))
                .ok_or_else(|| Error::internal(format!("невідома ставка ПДВ рядка «{code}»")))
        })
        .collect()
}

/// The open advance lots of the contract `counterparty` / `contract` before `before` in
/// `direction`: [`super::OUT`] for advances received (the liabilities of the seller) or
/// [`super::IN`] for advances paid to a supplier (the tax credit of the buyer). The cover is walked
/// event by event ([`cover::walk`]): every rise of its advance is a lot of the event at its rate
/// ([`AdvanceRate::of_event`] with the rates `rates`), and every fall is taken from the lots.
///
/// The lots come from the first-event keys that a supply of the invoice `invoice` takes: the
/// invoice, then the money without an invoice. A supply without an invoice takes every key of the
/// contract ([`cover::KeyedCover`]). Each key is walked separately, and its lots keep their order.
pub fn replay(
    ctx: &dyn PostingReads,
    org: &Id,
    direction: &str,
    (counterparty, contract, invoice): (&Id, &Id, crate::accounting::settlements::DealKey),
    before: MomentBound,
    rates: &VatRates,
) -> Result<Lots> {
    let loaded = cover::Loaded::read(ctx, org, direction, (counterparty, contract), before)?;
    let keys = invoice.reach(true, loaded.keys()?);
    let mut all = Lots::default();
    for key in keys {
        all.0
            .extend(replay_key(ctx, &loaded, key, rates, |_, _| {})?.0);
    }
    Ok(all)
}

/// [`replay`] before each of `points` in one walk of the contract: the `i`-th element of the result
/// holds the lots before the moment `points[i]` (its events not yet taken). It is for a reader that
/// follows the supplies of a contract one after another (the walk of the receipts of line 15, a
/// month's adjustments with the code 104), instead of a walk from the start per supply. The keys of
/// the first event are as in [`replay`]: each key is walked once, and the lots of a point are those
/// of its keys in their order.
pub fn replay_before_each(
    ctx: &dyn PostingReads,
    org: &Id,
    direction: &str,
    (counterparty, contract, invoice): (&Id, &Id, crate::accounting::settlements::DealKey),
    points: &[Moment],
    rates: &VatRates,
) -> Result<Vec<Lots>> {
    let Some(last) = Snapshots::new(points).last() else {
        return Ok(Vec::new());
    };
    let loaded = cover::Loaded::read(
        ctx,
        org,
        direction,
        (counterparty, contract),
        MomentBound::Before(last),
    )?;
    let mut out: Vec<Lots> = vec![Lots::default(); points.len()];
    for key in invoice.reach(true, loaded.keys()?) {
        let mut snapshots = Snapshots::new(points);
        let lots = replay_key(ctx, &loaded, key, rates, |moment, lots| {
            snapshots.before(moment, lots)
        })?;
        for (all, of_key) in out.iter_mut().zip(snapshots.finish(&lots)?) {
            all.0.extend(of_key.0);
        }
    }
    Ok(out)
}

/// The lots before each of `points` (in any order), taken while a walk goes in the order of the
/// moments ([`replay_before_each`]): the lots before the first event at or after a point are the
/// lots of that point, and the points after the last event take the lots at the end of the walk.
struct Snapshots<'p> {
    points: &'p [Moment],
    /// The indexes of `points`, ordered by moment.
    order: Vec<usize>,
    next: usize,
    out: Vec<Option<Lots>>,
}

impl<'p> Snapshots<'p> {
    fn new(points: &'p [Moment]) -> Self {
        let mut order: Vec<usize> = (0..points.len()).collect();
        order.sort_by_key(|&i| points[i]);
        Snapshots {
            points,
            order,
            next: 0,
            out: vec![None; points.len()],
        }
    }

    /// The latest point: the walk goes up to it.
    fn last(&self) -> Option<Moment> {
        self.order.last().map(|&i| self.points[i])
    }

    /// The lots `lots` before an event at `moment`.
    fn before(&mut self, moment: Moment, lots: &Lots) {
        while let Some(&i) = self.order.get(self.next) {
            if self.points[i] > moment {
                break;
            }
            self.out[i] = Some(lots.clone());
            self.next += 1;
        }
    }

    /// The lots of every point; `lots` holds those at the end of the walk.
    fn finish(mut self, lots: &Lots) -> Result<Vec<Lots>> {
        for &i in &self.order[self.next..] {
            self.out[i] = Some(lots.clone());
        }
        self.out
            .into_iter()
            .map(|l| {
                l.ok_or_else(|| {
                    Error::internal("партії авансу: момент без відтворення".to_string())
                })
            })
            .collect()
    }
}

/// The lots of one first-event key ([`replay`]): `before_event` sees the lots before every event
/// and netting, with its moment ([`replay_before_each`]).
fn replay_key(
    ctx: &dyn PostingReads,
    loaded: &cover::Loaded,
    invoice: Option<Id>,
    rates: &VatRates,
    mut before_event: impl FnMut(Moment, &Lots),
) -> Result<Lots> {
    let mut lots = Lots::default();
    let mut failed: Option<Error> = None;
    loaded.walk(ctx, invoice, |moment, was, now, moved: Option<&Moved>| {
        before_event(moment, &lots);
        let rise = now.advance() - was.advance();
        let rate = match moved.map(|m| AdvanceRate::of_event(rates, m.rate, m.rate_bp)) {
            Some(Ok(r)) => r,
            Some(Err(e)) => {
                failed.get_or_insert(e);
                return;
            }
            // A netting has no rate.
            None => AdvanceRate::Unknown,
        };
        match moved {
            Some(m) if rise.is_positive() => {
                let vat = if rise == m.gross.abs() {
                    m.vat.abs()
                } else {
                    super::liability::share(m.vat.abs(), rise, m.gross.abs())
                };
                lots.add(m.recorder, rate, rise, vat);
            }
            // A netting into the advance has no rate, so it makes no lot (its VAT is not a VAT of
            // an advance at a rate). A fall (a refund, or a netting that settles it) takes back the
            // lots of its rate, or the oldest if it has none.
            Some(_) | None if rise.is_negative() => lots.take_back(rate, -rise),
            Some(_) | None => {}
        }
    })?;
    match failed {
        Some(e) => Err(e),
        None => Ok(lots),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn rates() -> VatRates {
        crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    const TWENTY: AdvanceRate = AdvanceRate::Of(VatRate::Twenty);
    const SEVEN: AdvanceRate = AdvanceRate::Of(VatRate::Seven);

    /// The lots before each point of one walk equal the lots that a walk up to that point gives: a
    /// point at the moment of an event does not take it, the points may be in any order, and after
    /// the last event they are the lots at the end.
    #[test]
    fn the_lots_before_each_point_of_one_walk() {
        let (d1, d5, d10, d20) = (
            Moment::start_of(kernel::date!(2026, 1, 1)),
            Moment::start_of(kernel::date!(2026, 1, 5)),
            Moment::start_of(kernel::date!(2026, 1, 10)),
            Moment::start_of(kernel::date!(2026, 1, 20)),
        );
        let (first, second) = (Id::new(), Id::new());
        let points = [d20, d5, d10, d1];
        let mut snapshots = Snapshots::new(&points);
        assert_eq!(snapshots.last(), Some(d20));
        let mut lots = Lots::default();
        // The events of the walk: a payment on the 5th and another on the 10th.
        snapshots.before(d5, &lots);
        lots.add(first, TWENTY, a("1200"), a("200"));
        snapshots.before(d10, &lots);
        lots.add(second, SEVEN, a("1070"), a("70"));
        let out = snapshots.finish(&lots).unwrap();
        assert_eq!(out[3], Lots::default(), "the 1st: nothing paid yet");
        assert_eq!(
            out[1],
            Lots::default(),
            "the 5th: its own payment not yet taken"
        );
        assert_eq!(out[2].lots().len(), 1, "the 10th: the payment of the 5th");
        assert_eq!(out[2].lots()[0].recorder, first);
        assert_eq!(
            out[0], lots,
            "the 20th, after the last event: the end of the walk"
        );
        assert!(Snapshots::new(&[]).last().is_none());
    }

    #[test]
    fn an_advance_at_twenty_percent_taken_by_medicine_at_seven_moves_607_48() {
        let pay = Id::new();
        let mut lots = Lots::default();
        lots.add(pay, TWENTY, a("6000"), a("1000"));
        let taken = lots
            .take_for_supply(&[(VatRate::Seven, a("6000"))], a("6000"))
            .unwrap();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].change(), Some(Change::Rate));
        assert_eq!(taken[0].vat, a("1000"));
        // 6 000 × 7 / 107 = 392,52
        assert_eq!(taken[0].vat_at_supply_rate(&rates()).unwrap(), a("392.52"));
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), a("607.48"));
        assert!(lots.lots().is_empty());
    }

    #[test]
    fn a_part_of_the_advance_moves_its_share() {
        let pay = Id::new();
        let mut lots = Lots::default();
        lots.add(pay, TWENTY, a("6000"), a("1000"));
        let taken = lots
            .take_for_supply(&[(VatRate::Seven, a("3000"))], a("3000"))
            .unwrap();
        // 500,00 − 3 000 × 7 / 107 (196,26) = 303,74
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), a("303.74"));
        assert_eq!(lots.lots()[0].gross, a("3000"));
        assert_eq!(lots.lots()[0].vat, a("500"));
    }

    #[test]
    fn the_same_rate_is_taken_first() {
        let (sugar, medicine) = (Id::new(), Id::new());
        let mut lots = Lots::default();
        lots.add(sugar, TWENTY, a("1200"), a("200"));
        lots.add(medicine, SEVEN, a("1070"), a("70"));
        let taken = lots
            .take_for_supply(&[(VatRate::Seven, a("1070"))], a("1070"))
            .unwrap();
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), Amount::ZERO);
        assert_eq!(taken[0].recorder, medicine);
        assert_eq!(lots.lots().len(), 1);
        assert_eq!(lots.lots()[0].recorder, sugar);
    }

    #[test]
    fn an_advance_at_seven_taken_by_goods_at_twenty_is_negative() {
        let mut lots = Lots::default();
        lots.add(Id::new(), SEVEN, a("6000"), a("392.52"));
        let taken = lots
            .take_for_supply(&[(VatRate::Twenty, a("6000"))], a("6000"))
            .unwrap();
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), a("-607.48"));
    }

    #[test]
    fn an_advance_of_an_unknown_rate_changes_none() {
        // The opening balances without the rate of the advance: its VAT on 643 apart.
        let mut lots = Lots::default();
        lots.add(Id::new(), AdvanceRate::Unknown, a("1200"), Amount::ZERO);
        let taken = lots
            .take_for_supply(&[(VatRate::Twenty, a("1800"))], a("1200"))
            .unwrap();
        assert!(!taken[0].changes_rate());
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), Amount::ZERO);
    }

    #[test]
    fn an_exempt_advance_taken_by_goods_at_twenty_is_the_whole_vat_of_the_goods() {
        // The tax invoice «Без ПДВ» on the advance 6 000,00; goods at 20 %: 6 000 × 20 / 120.
        let mut lots = Lots::default();
        lots.add(
            Id::new(),
            AdvanceRate::Of(VatRate::Exempt),
            a("6000"),
            Amount::ZERO,
        );
        let taken = lots
            .take_for_supply(&[(VatRate::Twenty, a("6000"))], a("6000"))
            .unwrap();
        // «Без ПДВ» → 20 % gets no code 104 but the adjustment 103 and a new tax invoice.
        assert_eq!(taken[0].change(), Some(Change::Regime));
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), a("-1000"));
    }

    #[test]
    fn an_advance_at_twenty_taken_by_exempt_goods_moves_its_whole_vat() {
        let mut lots = Lots::default();
        lots.add(Id::new(), TWENTY, a("6000"), a("1000"));
        let taken = lots
            .take_for_supply(&[(VatRate::Exempt, a("6000"))], a("6000"))
            .unwrap();
        assert_eq!(taken[0].change(), Some(Change::Regime));
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), a("1000"));
    }

    #[test]
    fn a_supply_that_is_not_an_object_leaves_the_invoice_of_the_advance() {
        // The advance leaves its tax invoice (the adjustment 103), and the supply has none.
        let mut lots = Lots::default();
        lots.add(Id::new(), TWENTY, a("6000"), a("1000"));
        let taken = lots
            .take_for_supply(&[(VatRate::NotObject, a("6000"))], a("6000"))
            .unwrap();
        assert_eq!(taken[0].change(), Some(Change::Regime));
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), a("1000"));
    }

    #[test]
    fn a_zero_rate_on_the_customs_territory_is_a_rate_of_the_same_invoice() {
        let mut lots = Lots::default();
        lots.add(Id::new(), TWENTY, a("1200"), a("200"));
        let taken = lots
            .take_for_supply(&[(VatRate::ZeroDomestic, a("1200"))], a("1200"))
            .unwrap();
        assert_eq!(taken[0].change(), Some(Change::Rate));
        assert_eq!(rate_change_vat(&rates(), &taken).unwrap(), a("200"));
    }

    #[test]
    fn the_rate_of_an_event() {
        let r = rates();
        assert_eq!(AdvanceRate::of_event(&r, None, 2000).unwrap(), TWENTY);
        assert_eq!(
            AdvanceRate::of_event(&r, Some(VatRate::Exempt), 0).unwrap(),
            AdvanceRate::Of(VatRate::Exempt)
        );
        assert_eq!(
            AdvanceRate::of_event(&r, None, 0).unwrap(),
            AdvanceRate::Unknown
        );
        assert!(AdvanceRate::of_event(&r, None, 1234).is_err());
    }

    #[test]
    fn the_uncovered_rest_is_split_by_the_rates() {
        // 6 000 + 3 000, 6 000 covered: the rest 3 000 split 2 000 / 1 000
        let parts = covered_by_rate(
            &[(VatRate::Twenty, a("6000")), (VatRate::Seven, a("3000"))],
            a("6000"),
        )
        .unwrap();
        assert_eq!(
            parts,
            vec![(VatRate::Twenty, a("4000")), (VatRate::Seven, a("2000"))]
        );
    }
}
