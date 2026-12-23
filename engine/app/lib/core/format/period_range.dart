import 'formatters.dart';
import 'period.dart';

/// A period of whole days: [from] and [to] inclusive, the pair `from` /
/// `to` the server takes (`PeriodParams` of the reports, `doc.repost`).
class PeriodRange {
  PeriodRange(DateTime from, DateTime to)
    : from = DateTime(from.year, from.month, from.day),
      to = DateTime(to.year, to.month, to.day);

  /// The calendar month [month].
  factory PeriodRange.month(Period month) =>
      PeriodRange(month.firstDay, month.lastDay);

  /// The quarter [quarter] (1–4) of [year].
  factory PeriodRange.quarter(int year, int quarter) => PeriodRange(
    DateTime(year, (quarter - 1) * 3 + 1),
    DateTime(year, quarter * 3 + 1, 0),
  );

  /// The calendar year [year].
  factory PeriodRange.year(int year) =>
      PeriodRange(DateTime(year), DateTime(year, 12, 31));

  final DateTime from;
  final DateTime to;

  /// `YYYY-MM-DD` of [from].
  String get fromIso => Fmt.iso(from);

  /// `YYYY-MM-DD` of [to].
  String get toIso => Fmt.iso(to);

  /// «01.03.2026 — 31.03.2026».
  String get label => '${Fmt.date(fromIso)} — ${Fmt.date(toIso)}';

  @override
  bool operator ==(Object other) =>
      other is PeriodRange && other.from == from && other.to == to;

  @override
  int get hashCode => Object.hash(from, to);

  @override
  String toString() => '$fromIso..$toIso';
}

/// The quarter (1–4) of [date].
int quarterOf(DateTime date) => (date.month - 1) ~/ 3 + 1;

/// The ready periods of a period field: one choice instead of two dates typed.
/// «This» and «last» are counted from [today] — the business date of the server
/// (`system.info.today`), not the clock of the computer; [workingPeriod] is the
/// month of the top bar.
enum PeriodPreset {
  thisMonth('Цей місяць'),
  lastMonth('Минулий місяць'),
  thisQuarter('Цей квартал'),
  lastQuarter('Минулий квартал'),
  yearToDate('З початку року'),
  thisYear('Цей рік'),
  lastYear('Минулий рік'),
  workingPeriod('Робочий період');

  const PeriodPreset(this.label);

  /// The name of the period in the list.
  final String label;

  /// The days of the period on [today], with the working period
  /// [working].
  PeriodRange rangeOn(DateTime today, Period working) {
    final q = quarterOf(today);
    return switch (this) {
      thisMonth => PeriodRange.month(Period.ofDate(today)),
      lastMonth => PeriodRange.month(Period.ofDate(today).previous()),
      thisQuarter => PeriodRange.quarter(today.year, q),
      lastQuarter =>
        q == 1
            ? PeriodRange.quarter(today.year - 1, 4)
            : PeriodRange.quarter(today.year, q - 1),
      yearToDate => PeriodRange(DateTime(today.year), today),
      thisYear => PeriodRange.year(today.year),
      lastYear => PeriodRange.year(today.year - 1),
      workingPeriod => PeriodRange.month(working),
    };
  }

  /// The preset whose days are [range] on [today] (the first one in the order
  /// of the list), `null`: its own period.
  static PeriodPreset? of(PeriodRange range, DateTime today, Period working) {
    for (final p in values) {
      if (p.rangeOn(today, working) == range) return p;
    }
    return null;
  }
}

final _monthShort = RegExp(r'^(\d{1,2})[./ ](\d{4})$');
final _monthDigits = RegExp(r'^(\d{2})(\d{4})$');
final _monthIso = RegExp(r'^(\d{4})-(\d{1,2})$');
final _quarterShort = RegExp(
  r'^([1-4])\s*(?:кв|к|q)\.?\s*(\d{4}|\d{2})$',
  caseSensitive: false,
);
final _yearShort = RegExp(r'^(\d{4})$');

/// A year said as one (`2010р`, `2010 р.`, `р2010`): the way to a year of
/// 1901–1912, 2001–2012 or 2101–2112, whose four digits are a date
/// (`2010` is 20.10).
final _yearMarked = RegExp(
  r'^(?:(\d{4})\s*р\.?|р\.?\s*(\d{4}))$',
  caseSensitive: false,
);

/// The whole period a short text in a period field names:
/// * a month — `03.2026`, `3.2026`, `032026`, `2026-03`;
/// * a quarter — `1кв2026`, `1 кв 2026`, `1к26`, `1q2026`;
/// * a year — `2026`; `2010р` or `р2010` (`2010 р.`) for any year.
///
/// `null` for any other text — a date is typed as in every date field, and a
/// text that is a date (`2012` is 20.12 of the current year,
/// `Fmt.parseDateInput`) stays a date: a period field reads a short form only
/// where no date is meant, so the same keys mean the same date in every date
/// field. A year whose four digits are a date is typed with «р». [reference]
/// completes a two-digit year of a quarter (`Fmt.expandTwoDigitYear`).
PeriodRange? parsePeriodShorthand(String input, {required DateTime reference}) {
  final s = input.trim();
  if (s.isEmpty) return null;
  if (Fmt.parseDateInput(s, reference: reference) != null) return null;
  PeriodRange? month(String m, String y) {
    final n = int.parse(m);
    return n < 1 || n > 12 ? null : PeriodRange.month(Period(int.parse(y), n));
  }

  if (_monthShort.firstMatch(s) case final m?) {
    return month(m.group(1)!, m.group(2)!);
  }
  if (_monthDigits.firstMatch(s) case final m?) {
    return month(m.group(1)!, m.group(2)!);
  }
  if (_monthIso.firstMatch(s) case final m?) {
    return month(m.group(2)!, m.group(1)!);
  }
  if (_quarterShort.firstMatch(s) case final m?) {
    final y = m.group(2)!;
    final year = y.length == 2
        ? Fmt.expandTwoDigitYear(int.parse(y), reference.year)
        : int.parse(y);
    return PeriodRange.quarter(year, int.parse(m.group(1)!));
  }
  final yearMatch = _yearShort.firstMatch(s) ?? _yearMarked.firstMatch(s);
  if (yearMatch case final m?) {
    final year = int.parse(m.group(1) ?? m.group(2)!);
    return year < 1900 || year > 2199 ? null : PeriodRange.year(year);
  }
  return null;
}

final _shorthandPrefix = [
  // A month: `03.2026`, `032026`, `2026-03`.
  RegExp(r'^(?:0?[1-9]|1[0-2])[./ ]\d{0,4}$'),
  RegExp(r'^(?:0[1-9]?|1[0-2]?)\d{0,4}$'),
  RegExp(r'^(?:19|20|21)\d{2}-\d{0,2}$'),
  // a quarter: `1кв2026`
  RegExp(r'^[1-4]\s*(?:(?:к|кв|q)\.?\s*\d{0,4})?$', caseSensitive: false),
  // a year of 1900–2199
  RegExp(r'^(?:1|19\d{0,2}|2|2[01]\d{0,2})$'),
  // A year with «р»: `2010р`, `2010 р.`, `р2010`.
  RegExp(r'^(?:19|20|21)\d{2}\s*(?:р\.?)?$', caseSensitive: false),
  RegExp(r'^р\.?\s*(?:1|19\d{0,2}|2|2[01]\d{0,2})?$', caseSensitive: false),
];

/// Whether further typing can still turn [input] into a short period
/// ([parsePeriodShorthand]): `1кв` on the way to `1кв2026` is no error,
/// as `15112` on the way to a date is none (`Fmt.isDateInputPrefix`).
bool isPeriodShorthandPrefix(String input) {
  final s = input.trim();
  return s.isEmpty || _shorthandPrefix.any((r) => r.hasMatch(s));
}
