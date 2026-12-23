//! ISO 4217 «Codes for the representation of currencies», List One «Current currency & funds code
//! list», as published by its maintenance agency SIX on 17.09.2026:
//! <https://www.six-group.com/dam/download/financial-information/data-center/iso-currrency/lists/list-one.xml>.
//! It holds one row per letter code (`Ccy`) with its numeric code (`CcyNbr`), sorted by letter
//! code; the countries and names from the list are not kept. Ukraine applies ISO 4217 through
//! «Класифікатор іноземних валют та банківських металів» (постанова Правління НБУ від 04.02.1998
//! № 34, нова редакція — постанова від 19.04.2016 № 269) (unverified): its letter and numeric codes
//! are those of the standard.
//!
//! [`WITHDRAWN`] holds the withdrawn currencies (List Three «Historic denominations», published
//! 01.01.2026:
//! <https://www.six-group.com/dam/download/financial-information/data-center/iso-currrency/lists/list-three.xml>,
//! downloaded): the letter codes withdrawn since 2000 that are not in List One, each with the month
//! of its (last) withdrawal, the date the code stops being a currency (the kuna HRK in 2023-01, the
//! lev BGN in 2026-01). An old database keeps its documents in them up to that month.
//!
//! For a new edition of a list, replace its rows, [`PUBLISHED`] / [`LIST_THREE_PUBLISHED`] and the
//! counts in the test.

/// The date the list was published.
pub const PUBLISHED: &str = "2026-09-17";

/// The numeric code of a currency (`CcyNbr`): three digits, written with leading zeros (`008` of
/// ALL). It is a number, not a string, so that a three-digit string is not taken for a chart
/// account (`vat-accounts`: here 643 is a currency code).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct IsoNumeric(u16);

impl IsoNumeric {
    /// The code as it is written: three digits (`"008"`, `"840"`); anything else is no code.
    pub fn parse(text: &str) -> Option<IsoNumeric> {
        let [a, b, c] = text.as_bytes() else {
            return None;
        };
        let digits = [*a, *b, *c];
        digits.iter().all(u8::is_ascii_digit).then(|| {
            let [a, b, c] = digits.map(|d| u16::from(d - b'0'));
            IsoNumeric(a * 100 + b * 10 + c)
        })
    }
}

impl std::fmt::Display for IsoNumeric {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:03}", self.0)
    }
}

/// `(letter code, numeric code)`, sorted by the letter code.
pub const LIST_ONE: &[(&str, IsoNumeric)] = &[
    ("AED", IsoNumeric(784)),
    ("AFN", IsoNumeric(971)),
    ("ALL", IsoNumeric(8)),
    ("AMD", IsoNumeric(51)),
    ("AOA", IsoNumeric(973)),
    ("ARS", IsoNumeric(32)),
    ("AUD", IsoNumeric(36)),
    ("AWG", IsoNumeric(533)),
    ("AZN", IsoNumeric(944)),
    ("BAM", IsoNumeric(977)),
    ("BBD", IsoNumeric(52)),
    ("BDT", IsoNumeric(50)),
    ("BHD", IsoNumeric(48)),
    ("BIF", IsoNumeric(108)),
    ("BMD", IsoNumeric(60)),
    ("BND", IsoNumeric(96)),
    ("BOB", IsoNumeric(68)),
    ("BOV", IsoNumeric(984)),
    ("BRL", IsoNumeric(986)),
    ("BSD", IsoNumeric(44)),
    ("BTN", IsoNumeric(64)),
    ("BWP", IsoNumeric(72)),
    ("BYN", IsoNumeric(933)),
    ("BZD", IsoNumeric(84)),
    ("CAD", IsoNumeric(124)),
    ("CDF", IsoNumeric(976)),
    ("CHE", IsoNumeric(947)),
    ("CHF", IsoNumeric(756)),
    ("CHW", IsoNumeric(948)),
    ("CLF", IsoNumeric(990)),
    ("CLP", IsoNumeric(152)),
    ("CNY", IsoNumeric(156)),
    ("COP", IsoNumeric(170)),
    ("COU", IsoNumeric(970)),
    ("CRC", IsoNumeric(188)),
    ("CUP", IsoNumeric(192)),
    ("CVE", IsoNumeric(132)),
    ("CZK", IsoNumeric(203)),
    ("DJF", IsoNumeric(262)),
    ("DKK", IsoNumeric(208)),
    ("DOP", IsoNumeric(214)),
    ("DZD", IsoNumeric(12)),
    ("EGP", IsoNumeric(818)),
    ("ERN", IsoNumeric(232)),
    ("ETB", IsoNumeric(230)),
    ("EUR", IsoNumeric(978)),
    ("FJD", IsoNumeric(242)),
    ("FKP", IsoNumeric(238)),
    ("GBP", IsoNumeric(826)),
    ("GEL", IsoNumeric(981)),
    ("GHS", IsoNumeric(936)),
    ("GIP", IsoNumeric(292)),
    ("GMD", IsoNumeric(270)),
    ("GNF", IsoNumeric(324)),
    ("GTQ", IsoNumeric(320)),
    ("GYD", IsoNumeric(328)),
    ("HKD", IsoNumeric(344)),
    ("HNL", IsoNumeric(340)),
    ("HTG", IsoNumeric(332)),
    ("HUF", IsoNumeric(348)),
    ("IDR", IsoNumeric(360)),
    ("ILS", IsoNumeric(376)),
    ("INR", IsoNumeric(356)),
    ("IQD", IsoNumeric(368)),
    ("IRR", IsoNumeric(364)),
    ("ISK", IsoNumeric(352)),
    ("JMD", IsoNumeric(388)),
    ("JOD", IsoNumeric(400)),
    ("JPY", IsoNumeric(392)),
    ("KES", IsoNumeric(404)),
    ("KGS", IsoNumeric(417)),
    ("KHR", IsoNumeric(116)),
    ("KMF", IsoNumeric(174)),
    ("KPW", IsoNumeric(408)),
    ("KRW", IsoNumeric(410)),
    ("KWD", IsoNumeric(414)),
    ("KYD", IsoNumeric(136)),
    ("KZT", IsoNumeric(398)),
    ("LAK", IsoNumeric(418)),
    ("LBP", IsoNumeric(422)),
    ("LKR", IsoNumeric(144)),
    ("LRD", IsoNumeric(430)),
    ("LSL", IsoNumeric(426)),
    ("LYD", IsoNumeric(434)),
    ("MAD", IsoNumeric(504)),
    ("MDL", IsoNumeric(498)),
    ("MGA", IsoNumeric(969)),
    ("MKD", IsoNumeric(807)),
    ("MMK", IsoNumeric(104)),
    ("MNT", IsoNumeric(496)),
    ("MOP", IsoNumeric(446)),
    ("MRU", IsoNumeric(929)),
    ("MUR", IsoNumeric(480)),
    ("MVR", IsoNumeric(462)),
    ("MWK", IsoNumeric(454)),
    ("MXN", IsoNumeric(484)),
    ("MXV", IsoNumeric(979)),
    ("MYR", IsoNumeric(458)),
    ("MZN", IsoNumeric(943)),
    ("NAD", IsoNumeric(516)),
    ("NGN", IsoNumeric(566)),
    ("NIO", IsoNumeric(558)),
    ("NOK", IsoNumeric(578)),
    ("NPR", IsoNumeric(524)),
    ("NZD", IsoNumeric(554)),
    ("OMR", IsoNumeric(512)),
    ("PAB", IsoNumeric(590)),
    ("PEN", IsoNumeric(604)),
    ("PGK", IsoNumeric(598)),
    ("PHP", IsoNumeric(608)),
    ("PKR", IsoNumeric(586)),
    ("PLN", IsoNumeric(985)),
    ("PYG", IsoNumeric(600)),
    ("QAR", IsoNumeric(634)),
    ("RON", IsoNumeric(946)),
    ("RSD", IsoNumeric(941)),
    ("RUB", IsoNumeric(643)),
    ("RWF", IsoNumeric(646)),
    ("SAR", IsoNumeric(682)),
    ("SBD", IsoNumeric(90)),
    ("SCR", IsoNumeric(690)),
    ("SDG", IsoNumeric(938)),
    ("SEK", IsoNumeric(752)),
    ("SGD", IsoNumeric(702)),
    ("SHP", IsoNumeric(654)),
    ("SLE", IsoNumeric(925)),
    ("SOS", IsoNumeric(706)),
    ("SRD", IsoNumeric(968)),
    ("SSP", IsoNumeric(728)),
    ("STN", IsoNumeric(930)),
    ("SVC", IsoNumeric(222)),
    ("SYP", IsoNumeric(760)),
    ("SZL", IsoNumeric(748)),
    ("THB", IsoNumeric(764)),
    ("TJS", IsoNumeric(972)),
    ("TMT", IsoNumeric(934)),
    ("TND", IsoNumeric(788)),
    ("TOP", IsoNumeric(776)),
    ("TRY", IsoNumeric(949)),
    ("TTD", IsoNumeric(780)),
    ("TWD", IsoNumeric(901)),
    ("TZS", IsoNumeric(834)),
    ("UAH", IsoNumeric(980)),
    ("UGX", IsoNumeric(800)),
    ("USD", IsoNumeric(840)),
    ("USN", IsoNumeric(997)),
    ("UYI", IsoNumeric(940)),
    ("UYU", IsoNumeric(858)),
    ("UYW", IsoNumeric(927)),
    ("UZS", IsoNumeric(860)),
    ("VED", IsoNumeric(926)),
    ("VES", IsoNumeric(928)),
    ("VND", IsoNumeric(704)),
    ("VUV", IsoNumeric(548)),
    ("WST", IsoNumeric(882)),
    ("XAD", IsoNumeric(396)),
    ("XAF", IsoNumeric(950)),
    ("XAG", IsoNumeric(961)),
    ("XAU", IsoNumeric(959)),
    ("XBA", IsoNumeric(955)),
    ("XBB", IsoNumeric(956)),
    ("XBC", IsoNumeric(957)),
    ("XBD", IsoNumeric(958)),
    ("XCD", IsoNumeric(951)),
    ("XCG", IsoNumeric(532)),
    ("XDR", IsoNumeric(960)),
    ("XOF", IsoNumeric(952)),
    ("XPD", IsoNumeric(964)),
    ("XPF", IsoNumeric(953)),
    ("XPT", IsoNumeric(962)),
    ("XSU", IsoNumeric(994)),
    ("XTS", IsoNumeric(963)),
    ("XUA", IsoNumeric(965)),
    ("XXX", IsoNumeric(999)),
    ("YER", IsoNumeric(886)),
    ("ZAR", IsoNumeric(710)),
    ("ZMW", IsoNumeric(967)),
    ("ZWG", IsoNumeric(924)),
];

/// The date List Three [`WITHDRAWN`] is taken from was published.
pub const LIST_THREE_PUBLISHED: &str = "2026-01-01";

/// The month a currency was withdrawn (`WthdrwlDt` of List Three, `2023-01`): the currency is
/// one up to the end of that month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Withdrawn {
    pub year: i32,
    pub month: u32,
}

impl Withdrawn {
    /// The month `year`-`month`.
    pub const fn month(year: i32, month: u32) -> Withdrawn {
        Withdrawn { year, month }
    }
}

impl std::fmt::Display for Withdrawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}.{}", self.month, self.year)
    }
}

/// `(letter code, numeric code, the month of the withdrawal)` for the List Three codes withdrawn
/// since 2000 that are not in [`LIST_ONE`], sorted by letter code; a code withdrawn more than once
/// keeps its last month. The units without a numeric code (`XFO` gold franc 2006-10, `XFU` UIC
/// franc 2013-11) are not currencies of amounts and are not kept (all 60 rows checked code by code
/// against the list of 01.01.2026).
pub const WITHDRAWN: &[(&str, IsoNumeric, Withdrawn)] = &[
    ("ADP", IsoNumeric(20), Withdrawn::month(2003, 7)),
    ("AFA", IsoNumeric(4), Withdrawn::month(2003, 1)),
    ("ANG", IsoNumeric(532), Withdrawn::month(2025, 3)),
    ("AON", IsoNumeric(24), Withdrawn::month(2000, 2)),
    ("AOR", IsoNumeric(982), Withdrawn::month(2000, 2)),
    ("ATS", IsoNumeric(40), Withdrawn::month(2002, 3)),
    ("AYM", IsoNumeric(945), Withdrawn::month(2005, 10)),
    ("AZM", IsoNumeric(31), Withdrawn::month(2005, 12)),
    ("BEF", IsoNumeric(56), Withdrawn::month(2002, 3)),
    ("BGL", IsoNumeric(100), Withdrawn::month(2003, 11)),
    ("BGN", IsoNumeric(975), Withdrawn::month(2026, 1)),
    ("BYB", IsoNumeric(112), Withdrawn::month(2001, 1)),
    ("BYR", IsoNumeric(974), Withdrawn::month(2017, 1)),
    ("CHC", IsoNumeric(948), Withdrawn::month(2004, 11)),
    ("CSD", IsoNumeric(891), Withdrawn::month(2006, 10)),
    ("CUC", IsoNumeric(931), Withdrawn::month(2021, 6)),
    ("CYP", IsoNumeric(196), Withdrawn::month(2008, 1)),
    ("DEM", IsoNumeric(276), Withdrawn::month(2002, 3)),
    ("ECS", IsoNumeric(218), Withdrawn::month(2000, 9)),
    ("ECV", IsoNumeric(983), Withdrawn::month(2000, 9)),
    ("EEK", IsoNumeric(233), Withdrawn::month(2011, 1)),
    ("ESP", IsoNumeric(724), Withdrawn::month(2002, 3)),
    ("FIM", IsoNumeric(246), Withdrawn::month(2002, 3)),
    ("FRF", IsoNumeric(250), Withdrawn::month(2002, 3)),
    ("GHC", IsoNumeric(288), Withdrawn::month(2008, 1)),
    ("GHP", IsoNumeric(939), Withdrawn::month(2007, 6)),
    ("GRD", IsoNumeric(300), Withdrawn::month(2002, 3)),
    ("HRK", IsoNumeric(191), Withdrawn::month(2023, 1)),
    ("IEP", IsoNumeric(372), Withdrawn::month(2002, 3)),
    ("ITL", IsoNumeric(380), Withdrawn::month(2002, 3)),
    ("LTL", IsoNumeric(440), Withdrawn::month(2014, 12)),
    ("LUF", IsoNumeric(442), Withdrawn::month(2002, 3)),
    ("LVL", IsoNumeric(428), Withdrawn::month(2014, 1)),
    ("MGF", IsoNumeric(450), Withdrawn::month(2004, 12)),
    ("MRO", IsoNumeric(478), Withdrawn::month(2017, 12)),
    ("MTL", IsoNumeric(470), Withdrawn::month(2008, 1)),
    ("MZM", IsoNumeric(508), Withdrawn::month(2006, 6)),
    ("NLG", IsoNumeric(528), Withdrawn::month(2002, 3)),
    ("PTE", IsoNumeric(620), Withdrawn::month(2002, 3)),
    ("ROL", IsoNumeric(642), Withdrawn::month(2005, 6)),
    ("RUR", IsoNumeric(810), Withdrawn::month(2004, 1)),
    ("SDD", IsoNumeric(736), Withdrawn::month(2007, 7)),
    ("SIT", IsoNumeric(705), Withdrawn::month(2007, 1)),
    ("SKK", IsoNumeric(703), Withdrawn::month(2009, 1)),
    ("SLL", IsoNumeric(694), Withdrawn::month(2023, 12)),
    ("SRG", IsoNumeric(740), Withdrawn::month(2003, 12)),
    ("STD", IsoNumeric(678), Withdrawn::month(2017, 12)),
    ("TJR", IsoNumeric(762), Withdrawn::month(2001, 4)),
    ("TMM", IsoNumeric(795), Withdrawn::month(2009, 1)),
    ("TPE", IsoNumeric(626), Withdrawn::month(2002, 11)),
    ("TRL", IsoNumeric(792), Withdrawn::month(2005, 12)),
    ("USS", IsoNumeric(998), Withdrawn::month(2014, 3)),
    ("VEB", IsoNumeric(862), Withdrawn::month(2008, 1)),
    ("VEF", IsoNumeric(937), Withdrawn::month(2018, 8)),
    ("YUM", IsoNumeric(891), Withdrawn::month(2003, 7)),
    ("ZMK", IsoNumeric(894), Withdrawn::month(2012, 12)),
    ("ZWD", IsoNumeric(716), Withdrawn::month(2008, 8)),
    ("ZWL", IsoNumeric(932), Withdrawn::month(2024, 9)),
    ("ZWN", IsoNumeric(942), Withdrawn::month(2006, 9)),
    ("ZWR", IsoNumeric(935), Withdrawn::month(2009, 6)),
];
