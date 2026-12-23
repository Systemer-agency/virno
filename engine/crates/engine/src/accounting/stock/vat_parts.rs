//! The parts of an item's stock by the input VAT of its purchase under the weighted average cost:
//! which units an untaxed use under п. 198.5 ПКУ takes when the same item was bought with the tax
//! credit, without VAT and for an untaxed use, and what those units cost to buy.
//!
//! **Basis.** Under the weighted average cost (НП(С)БО 9 п. 18, 19) batches lose their
//! individuality: «у бухгалтерському обліку вже не існує "першої" чи "останньої" ковдри, купленої з
//! ПДВ чи без ПДВ. Є єдиний однорідний запас із середньою оцінкою». The units used in an exempt
//! supply are therefore taken in proportion: «частка куплених з ПДВ серед списаних — така сама, як
//! у залишку на день списання». Goods bought for an untaxed use, whose liabilities were charged at
//! the purchase (абз. 8 п. 198.5 ПКУ), are the first to be used in it, so the tax credit is
//! compensated once. The base of the liabilities for those units is their purchase price (п. 189.1
//! ПКУ: «за товарами/послугами - виходячи з вартості їх придбання»), not the average cost written
//! off (20 units bought at 300,00 in a stock averaged at 240,00 give a base of 6 000,00, not
//! 4 800,00). Under FIFO the units are those of the layers the books write off, which is not
//! handled here (`engine::vat::compensated`).
//!
//! **The parts** ([`VatCreditPart`]): bought with the tax credit ([`VatCreditPart::Credited`],
//! which also covers a receipt that is not a purchase, such as an opening balance, a surplus or
//! production, where the rate of the card decides), bought without VAT ([`VatCreditPart::NoVat`])
//! and bought for an untaxed use ([`VatCreditPart::Untaxed`]). Within the credited part, the goods
//! whose liabilities do not immediately follow the use are kept apart: a purchase whose tax credit
//! may still be pending at the time of a use ([`Pool::Pending`]) and a purchase with the use of
//! ст. 199 ПКУ ([`Pool::Mixed`]). That way an untaxed use takes them in the same proportion, and
//! their own rules apply to what it took.
//!
//! **Rules** ([`StockParts`]): every pool keeps the quantity and the purchase price of its goods
//! (the amount of the receipt at cost). A receipt adds to its pool, first covering a shortage.
//! Every issue, a taxed one too («кожне вибуття, і оподатковуване теж, зменшує перші дві
//! пропорційно»), reduces the pools that are not [`VatCreditPart::Untaxed`] in proportion to their
//! quantities, and takes from every pool the same share of its price. An untaxed use takes the
//! untaxed pool first and the rest in proportion. A return to the supplier takes the pool of its
//! purchase first ([`IssueKind::Of`]). What the pools do not cover is a shortage (negative stock),
//! returned as [`Taken::short`] without a price and covered by the next receipt. Rounding: a
//! proportional take is split to a thousandth of a unit by the largest remainder (the parts always
//! add up to the quantity issued), and its price is taken to the kopeck from the price of the pool,
//! all of which goes with the last unit.
//!
//! **Invariant.** Σ pools − shortage = the quantity of the item in stock (across the organization:
//! internal transfers do not change it and are not events here).

use kernel::{Amount, Id, Qty, VatCreditCoef};

/// A part of an item's stock, by the input VAT on its purchase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatCreditPart {
    /// Bought with VAT included in the tax credit (or a receipt that is no purchase): an untaxed
    /// use charges the liabilities of п. 198.5 ПКУ on it.
    Credited,
    /// Bought without VAT (from a seller that is not a VAT payer, as an exempt or zero-rate supply,
    /// or before the registration as a VAT payer): there is no credit and nothing to compensate.
    NoVat,
    /// Bought for an untaxed use (a tax invoice marked «Лише у звільнених…» / «Лише в операціях,
    /// що не є об'єктом…»): its liabilities were charged at the purchase (абз. 8 п. 198.5 ПКУ).
    Untaxed,
}

/// A pool of an item's stock: a [`VatCreditPart`], with the credited part split by what decides its
/// liabilities at a use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pool {
    /// [`VatCreditPart::Credited`] whose credit is already in place for any later use.
    Credited,
    /// [`VatCreditPart::NoVat`].
    NoVat,
    /// [`VatCreditPart::Untaxed`].
    Untaxed,
    /// [`VatCreditPart::Credited`] for the goods of one purchase whose tax credit may still be
    /// pending at a use: no tax invoice is registered yet, or one was registered later than the
    /// period of a use. [`StockParts::settle`] moves it into [`Pool::Credited`] once the credit is
    /// there.
    Pending(Id),
    /// [`VatCreditPart::Credited`]: the goods of one incoming tax invoice with the use of ст. 199
    /// ПКУ and its share of the taxable supplies.
    Mixed(Id, VatCreditCoef),
}

impl Pool {
    /// The part the pool belongs to.
    pub const fn part(self) -> VatCreditPart {
        match self {
            Pool::Credited | Pool::Pending(_) | Pool::Mixed(..) => VatCreditPart::Credited,
            Pool::NoVat => VatCreditPart::NoVat,
            Pool::Untaxed => VatCreditPart::Untaxed,
        }
    }
}

/// The kind of an issue, which decides the parts it takes ([`StockParts::issue`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    /// A taxed issue (a sale with VAT, an internal consumption, a write-off): in proportion over
    /// the pools that are not untaxed; the untaxed pool only when the others are exhausted.
    Taxed,
    /// An untaxed use of п. 198.5 ПКУ (пп. «а», «б»): the untaxed pool first, the rest in
    /// proportion over the others.
    Untaxed,
    /// Takes the goods of one pool first and the rest as [`IssueKind::Taxed`]: a return of a
    /// purchase to the supplier (its goods leave; the adjustment of its tax credit belongs to the
    /// purchase itself).
    Of(Pool),
}

/// The goods of a pool: their quantity and their purchase price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolGoods {
    pub pool: Pool,
    pub qty: Qty,
    /// The purchase price of the goods (the amount at cost of their receipt).
    pub cost: Amount,
}

/// What an issue took: per pool, and the shortage (units beyond the stock, without a price).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Taken {
    pub pools: Vec<PoolGoods>,
    pub short: Qty,
}

impl Taken {
    /// The quantity taken of `part` (all its pools).
    pub fn of_part(&self, part: VatCreditPart) -> Qty {
        self.pools
            .iter()
            .filter(|g| g.pool.part() == part)
            .fold(Qty::ZERO, |acc, g| acc + g.qty)
    }

    /// The quantity taken of `pool`.
    pub fn of(&self, pool: Pool) -> Qty {
        self.pools
            .iter()
            .filter(|g| g.pool == pool)
            .fold(Qty::ZERO, |acc, g| acc + g.qty)
    }

    /// The purchase price of what was taken of `pool`.
    pub fn cost_of(&self, pool: Pool) -> Amount {
        self.pools
            .iter()
            .filter(|g| g.pool == pool)
            .fold(Amount::ZERO, |acc, g| acc + g.cost)
    }

    /// The whole quantity taken (the pools and the shortage).
    pub fn qty(&self) -> Qty {
        self.pools.iter().fold(self.short, |acc, g| acc + g.qty)
    }

    /// The `qty` part of what was taken: the pools in the same proportion, each with the same share
    /// of its price (for [`StockParts::give_back`], when a customer returns part of a sale). If
    /// `qty` is not below the quantity taken, the result is all of it.
    pub fn scaled(&self, qty: Qty) -> Taken {
        let total = self.qty();
        if !qty.is_positive() || !total.is_positive() {
            return Taken::default();
        }
        if qty >= total {
            return self.clone();
        }
        let weights: Vec<i64> = self
            .pools
            .iter()
            .map(|g| g.qty.to_scaled())
            .chain([self.short.to_scaled()])
            .collect();
        let shares = split(qty.to_scaled(), &weights);
        let mut out = Taken::default();
        // The weights end with the shortage: its share is the last one.
        if let Some((short, pools)) = shares.split_last() {
            for (g, share) in self.pools.iter().zip(pools) {
                let q = Qty::from_scaled(*share);
                add(&mut out.pools, g.pool, q, q.share_of(g.qty, g.cost));
            }
            out.short = Qty::from_scaled(*short);
        }
        out
    }
}

/// The parts of one item's stock in an organization (see the module docs).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StockParts {
    /// Pools with a positive quantity, in the order they were first received.
    pools: Vec<PoolGoods>,
    /// Units issued beyond the stock (≥ 0): the next receipt covers them first.
    short: Qty,
}

impl StockParts {
    /// The quantity in stock: the pools less the shortage (the invariant of the module docs).
    pub fn qty(&self) -> Qty {
        self.pools.iter().fold(Qty::ZERO, |acc, g| acc + g.qty) - self.short
    }

    /// The quantity of `pool` in stock.
    pub fn of(&self, pool: Pool) -> Qty {
        self.pools
            .iter()
            .filter(|g| g.pool == pool)
            .fold(Qty::ZERO, |acc, g| acc + g.qty)
    }

    /// The purchase price of the goods of `pool` in stock.
    pub fn cost_of(&self, pool: Pool) -> Amount {
        self.pools
            .iter()
            .filter(|g| g.pool == pool)
            .fold(Amount::ZERO, |acc, g| acc + g.cost)
    }

    /// The quantity of `part` in stock (all its pools).
    pub fn of_part(&self, part: VatCreditPart) -> Qty {
        self.pools
            .iter()
            .filter(|g| g.pool.part() == part)
            .fold(Qty::ZERO, |acc, g| acc + g.qty)
    }

    /// The pools with a positive quantity.
    pub fn pools(&self) -> &[PoolGoods] {
        &self.pools
    }

    /// The units issued beyond the stock, not yet covered.
    pub fn short(&self) -> Qty {
        self.short
    }

    /// Receives `qty` into `pool` for `cost`. The receipt first covers the shortage (those units
    /// have already left, with their share of the cost), and the rest joins the pool. A quantity
    /// not above zero changes nothing.
    pub fn receive(&mut self, pool: Pool, qty: Qty, cost: Amount) {
        if !qty.is_positive() {
            return;
        }
        let cover = qty.min_of(self.short);
        self.short -= cover;
        let rest = qty - cover;
        add(&mut self.pools, pool, rest, rest.share_of(qty, cost));
    }

    /// Takes back goods that their recipient returns (a customer's return of a sale). The pools of
    /// `taken` ([`Taken::scaled`]) come back with their price, and the shortage of `taken` comes
    /// back into [`Pool::Credited`] without a price (none was known at the issue).
    pub fn give_back(&mut self, taken: &Taken) {
        for g in &taken.pools {
            self.receive(g.pool, g.qty, g.cost);
        }
        self.receive(Pool::Credited, taken.short, Amount::ZERO);
    }

    /// Issues `qty` ([`IssueKind`]) and returns what was taken. A quantity not above zero takes
    /// nothing.
    pub fn issue(&mut self, kind: IssueKind, qty: Qty) -> Taken {
        let mut out = Taken::default();
        if !qty.is_positive() {
            return out;
        }
        let mut left = qty;
        match kind {
            IssueKind::Untaxed => left = self.take_of(Pool::Untaxed, left, &mut out),
            IssueKind::Of(pool) => left = self.take_of(pool, left, &mut out),
            IssueKind::Taxed => {}
        }
        left = self.take_in_proportion(left, &mut out);
        // The untaxed pool is left to the untaxed uses while the others last.
        left = self.take_of(Pool::Untaxed, left, &mut out);
        if left.is_positive() {
            self.short += left;
            out.short = left;
        }
        out
    }

    /// Adds `cost` (signed) to the purchase price of the `pool` goods in stock, for a purchase cost
    /// entered later (a delivery with the tax credit, a price change). The price does not go below
    /// zero. With no `pool` goods in stock, nothing happens.
    pub fn add_cost(&mut self, pool: Pool, cost: Amount) {
        if let Some(g) = self.pools.iter_mut().find(|g| g.pool == pool) {
            g.cost = (g.cost + cost).max_of(Amount::ZERO);
        }
    }

    /// Moves the goods of `from` with their price into `to` (a pending credit that arose:
    /// [`Pool::Pending`] → [`Pool::Credited`]).
    pub fn settle(&mut self, from: Pool, to: Pool) {
        if from == to {
            return;
        }
        let (qty, cost) = (self.of(from), self.cost_of(from));
        self.pools.retain(|g| g.pool != from);
        add(&mut self.pools, to, qty, cost);
    }

    /// Takes up to `qty` of `pool`; returns what is left to take.
    fn take_of(&mut self, pool: Pool, qty: Qty, out: &mut Taken) -> Qty {
        if !qty.is_positive() {
            return qty;
        }
        let Some(g) = self.pools.iter_mut().find(|g| g.pool == pool) else {
            return qty;
        };
        let take = qty.min_of(g.qty);
        let cost = take.share_of(g.qty, g.cost);
        g.qty -= take;
        g.cost -= cost;
        self.pools.retain(|g| g.qty.is_positive());
        add(&mut out.pools, pool, take, cost);
        qty - take
    }

    /// Takes up to `qty` from the pools that are not untaxed, in proportion to their quantities (by
    /// the largest remainder, to a thousandth of a unit), each with the same share of its price;
    /// returns what is left to take.
    fn take_in_proportion(&mut self, qty: Qty, out: &mut Taken) -> Qty {
        let idx: Vec<usize> = (0..self.pools.len())
            .filter(|i| self.pools[*i].pool != Pool::Untaxed)
            .collect();
        let total = idx
            .iter()
            .fold(Qty::ZERO, |acc, i| acc + self.pools[*i].qty);
        if !qty.is_positive() || !total.is_positive() {
            return qty;
        }
        let take = qty.min_of(total);
        let weights: Vec<i64> = idx.iter().map(|i| self.pools[*i].qty.to_scaled()).collect();
        let shares = split(take.to_scaled(), &weights);
        for (i, share) in idx.iter().zip(shares) {
            let g = &mut self.pools[*i];
            let q = Qty::from_scaled(share);
            let cost = q.share_of(g.qty, g.cost);
            g.qty -= q;
            g.cost -= cost;
            let pool = g.pool;
            add(&mut out.pools, pool, q, cost);
        }
        self.pools.retain(|g| g.qty.is_positive());
        qty - take
    }
}

/// Adds `qty > 0` for `cost` to `pool` of `pools` (a new pool at the end).
fn add(pools: &mut Vec<PoolGoods>, pool: Pool, qty: Qty, cost: Amount) {
    if !qty.is_positive() {
        return;
    }
    match pools.iter_mut().find(|g| g.pool == pool) {
        Some(g) => {
            g.qty += qty;
            g.cost += cost;
        }
        None => pools.push(PoolGoods { pool, qty, cost }),
    }
}

/// Splits `total` in proportion to `weights` (all ≥ 0, `total ≤ Σ weights`), with no share above
/// its weight: each share is rounded down, then the remainder is handed out one unit at a time by
/// the largest fractional remainder (the first wins a tie). Σ shares = `total`.
fn split(total: i64, weights: &[i64]) -> Vec<i64> {
    let sum: i128 = weights.iter().map(|w| i128::from(*w)).sum();
    if sum <= 0 || total <= 0 {
        return vec![0; weights.len()];
    }
    let total128 = i128::from(total).min(sum);
    let mut shares: Vec<i128> = Vec::with_capacity(weights.len());
    let mut rems: Vec<(i128, usize)> = Vec::with_capacity(weights.len());
    for (i, w) in weights.iter().enumerate() {
        let num = total128 * i128::from(*w);
        shares.push(num / sum);
        rems.push((num % sum, i));
    }
    let mut rest = total128 - shares.iter().sum::<i128>();
    // Sorts by the largest remainder first; on a tie, the earlier pool goes first.
    rems.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, i) in rems {
        if rest <= 0 {
            break;
        }
        if shares[i] < i128::from(weights[i]) {
            shares[i] += 1;
            rest -= 1;
        }
    }
    shares
        .into_iter()
        // saturate: each share is at most its weight, an i64, so the conversion never fails
        .map(|s| i64::try_from(s).unwrap_or(i64::MAX))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn q(n: i64) -> Qty {
        Qty::from_int(n)
    }

    fn a(n: i64) -> Amount {
        Amount::from_int(n)
    }

    #[test]
    fn an_untaxed_use_takes_the_credited_goods_in_proportion() {
        // 60 without VAT and 40 with the credit; of 50 used untaxed, 20 come with the credit.
        let mut s = StockParts::default();
        s.receive(Pool::NoVat, q(60), a(18_000));
        s.receive(Pool::Credited, q(40), a(12_000));
        let t = s.issue(IssueKind::Untaxed, q(50));
        assert_eq!(t.of(Pool::Credited), q(20));
        assert_eq!(t.of(Pool::NoVat), q(30));
        assert_eq!(
            (s.of(Pool::Credited), s.of(Pool::NoVat), s.qty()),
            (q(20), q(30), q(50))
        );
    }

    #[test]
    fn the_credited_goods_keep_their_purchase_price() {
        // 60 × 200,00 without VAT and 40 × 300,00 with the credit (an average of 240,00). Of 50
        // used untaxed, 20 come with the credit for 6 000,00, not 20 × 240,00 = 4 800,00. Then a
        // sale with VAT of 30 of the 50 left takes 12 of the 20 credited for 3 600,00, and 8 stay
        // for 2 400,00.
        let mut s = StockParts::default();
        s.receive(Pool::NoVat, q(60), a(12_000));
        s.receive(Pool::Credited, q(40), a(12_000));
        let t = s.issue(IssueKind::Untaxed, q(50));
        assert_eq!(
            (t.of(Pool::Credited), t.cost_of(Pool::Credited)),
            (q(20), a(6_000))
        );
        let sale = s.issue(IssueKind::Taxed, q(30));
        assert_eq!(
            (sale.of(Pool::Credited), sale.cost_of(Pool::Credited)),
            (q(12), a(3_600))
        );
        assert_eq!(
            (s.of(Pool::Credited), s.cost_of(Pool::Credited)),
            (q(8), a(2_400))
        );
    }

    #[test]
    fn the_goods_bought_for_an_untaxed_use_go_first_and_a_taxed_sale_leaves_them() {
        // 30 for an untaxed use and 70 with the credit: 50 sold with VAT take 50 of the credited;
        // 30 used untaxed take the 30 bought for that use; 20 more take the credited ones.
        let mut s = StockParts::default();
        s.receive(Pool::Untaxed, q(30), a(9_000));
        s.receive(Pool::Credited, q(70), a(21_000));
        let sale = s.issue(IssueKind::Taxed, q(50));
        assert_eq!(
            (sale.of(Pool::Credited), sale.of(Pool::Untaxed)),
            (q(50), q(0))
        );
        let first = s.issue(IssueKind::Untaxed, q(30));
        assert_eq!(first.of_part(VatCreditPart::Untaxed), q(30));
        let second = s.issue(IssueKind::Untaxed, q(20));
        assert_eq!(second.of(Pool::Credited), q(20));
        assert_eq!(s.qty(), q(0));
        assert_eq!(s.cost_of(Pool::Credited), a(0));
    }

    #[test]
    fn flagged_first_then_the_rest_in_proportion() {
        // 30 flagged, 60 without VAT, 40 credited; 50 untaxed: 30 flagged, 20 × 60/100 = 12
        // without VAT, 20 × 40/100 = 8 credited
        let mut s = StockParts::default();
        s.receive(Pool::Untaxed, q(30), a(9_000));
        s.receive(Pool::NoVat, q(60), a(18_000));
        s.receive(Pool::Credited, q(40), a(12_000));
        let t = s.issue(IssueKind::Untaxed, q(50));
        assert_eq!(
            (t.of(Pool::Untaxed), t.of(Pool::NoVat), t.of(Pool::Credited)),
            (q(30), q(12), q(8))
        );
        assert_eq!(t.cost_of(Pool::Credited), a(2_400));
    }

    #[test]
    fn a_shortage_is_covered_by_the_next_receipt() {
        let mut s = StockParts::default();
        s.receive(Pool::NoVat, q(10), a(1_000));
        let t = s.issue(IssueKind::Taxed, q(15));
        assert_eq!((t.of(Pool::NoVat), t.short), (q(10), q(5)));
        assert_eq!(s.qty(), q(-5));
        // 8 for 800,00: 5 cover the shortage, 3 for 300,00 join the pool
        s.receive(Pool::Credited, q(8), a(800));
        assert_eq!(
            (s.of(Pool::Credited), s.cost_of(Pool::Credited), s.short()),
            (q(3), a(300), q(0))
        );
    }

    #[test]
    fn a_return_to_the_supplier_takes_its_pool_first() {
        let p = Id::new();
        let mut s = StockParts::default();
        s.receive(Pool::NoVat, q(50), a(5_000));
        s.receive(Pool::Pending(p), q(50), a(6_000));
        let t = s.issue(IssueKind::Of(Pool::Pending(p)), q(20));
        assert_eq!(
            (t.of(Pool::Pending(p)), t.cost_of(Pool::Pending(p))),
            (q(20), a(2_400))
        );
        s.settle(Pool::Pending(p), Pool::Credited);
        assert_eq!(
            (
                s.of(Pool::Pending(p)),
                s.of(Pool::Credited),
                s.cost_of(Pool::Credited)
            ),
            (q(0), q(30), a(3_600))
        );
    }

    #[test]
    fn a_customer_return_brings_back_the_parts_of_the_sale() {
        let mut s = StockParts::default();
        s.receive(Pool::NoVat, q(60), a(12_000));
        s.receive(Pool::Credited, q(40), a(12_000));
        let sale = s.issue(IssueKind::Taxed, q(50));
        s.give_back(&sale.scaled(q(10)));
        assert_eq!(
            (
                s.of(Pool::NoVat),
                s.of(Pool::Credited),
                s.cost_of(Pool::Credited)
            ),
            (q(36), q(24), a(7_200))
        );
    }

    #[test]
    fn the_largest_remainder_keeps_the_sum() {
        // 1 of 3 equal pools of 3: 0.334 + 0.333 + 0.333
        assert_eq!(split(1000, &[3000, 3000, 3000]), vec![334, 333, 333]);
        // never above a weight
        assert_eq!(split(1000, &[1, 1, 1]), vec![1, 1, 1]);
        assert_eq!(split(7, &[0, 5, 5]), vec![0, 4, 3]);
        assert_eq!(split(5, &[0, 0]), vec![0, 0]);
    }

    #[derive(Debug, Clone)]
    enum Op {
        Receive(u8, i64, i64),
        Issue(u8, i64),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (0u8..4, 1i64..100_000, 0i64..10_000_000).prop_map(|(p, n, c)| Op::Receive(p, n, c)),
            (0u8..3, 1i64..100_000).prop_map(|(k, n)| Op::Issue(k, n)),
        ]
    }

    /// The purchase price of `pools`.
    fn price(pools: &[PoolGoods]) -> Amount {
        pools.iter().fold(Amount::ZERO, |acc, g| acc + g.cost)
    }

    proptest! {
        /// Σ pools − shortage = received − issued; every issue takes exactly its quantity and the
        /// price it takes is what the pools lose; the price of the pools never goes below zero.
        #[test]
        fn the_parts_sum_up_to_the_stock(ops in proptest::collection::vec(op(), 1..40)) {
            let pending = Id::new();
            let mut s = StockParts::default();
            let mut stock: i64 = 0;
            for o in ops {
                match o {
                    Op::Receive(p, n, c) => {
                        let pool = match p {
                            0 => Pool::Credited,
                            1 => Pool::NoVat,
                            2 => Pool::Untaxed,
                            _ => Pool::Pending(pending),
                        };
                        s.receive(pool, Qty::from_scaled(n), Amount::from_scaled(c));
                        stock += n;
                    }
                    Op::Issue(k, n) => {
                        let kind = match k {
                            0 => IssueKind::Taxed,
                            1 => IssueKind::Untaxed,
                            _ => IssueKind::Of(Pool::NoVat),
                        };
                        let before = price(s.pools());
                        let t = s.issue(kind, Qty::from_scaled(n));
                        prop_assert_eq!(t.qty(), Qty::from_scaled(n));
                        // The price moves with the goods: taken + left = what the pools held.
                        prop_assert_eq!(price(&t.pools) + price(s.pools()), before);
                        stock -= n;
                    }
                }
                prop_assert_eq!(s.qty(), Qty::from_scaled(stock));
                prop_assert!(s.pools().iter().all(|g| g.qty.is_positive() && !g.cost.is_negative()));
            }
        }
    }
}
