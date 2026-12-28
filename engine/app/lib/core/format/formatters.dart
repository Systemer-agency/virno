import 'package:intl/intl.dart';

import '../models/meta.dart';
import 'currency.dart';
import 'decimal.dart';
import 'decimal_arithmetic.dart';
import 'period.dart';

/// Display and input conversions for the uk_UA locale.
///
/// Wire values (decimal strings, ISO dates) are never converted to `double`.
abstract final class Fmt {
  static final DateFormat _displayDate = DateFormat('dd.MM.yyyy');
  static final DateFormat _isoDate = DateFormat('yyyy-MM-dd');
  static final DateFormat _displayDateTime = DateFormat('dd.MM.yyyy HH:mm');

  /// `"1234.5"` → `"1 234,50"` (no-break space as group separator).
  static String amount(Object? value) => _decimal(value, 2);

  /// [amount] followed by the code of a foreign [currency] (`30 000,00 USD`);
  /// hryvnias (`null`, empty, `UAH`) show the number alone, as everywhere.
  static String amountIn(Object? value, String? currency) {
    final text = amount(value);
    if (currency == null || isNationalCurrency(currency)) return text;
    return text.isEmpty ? text : '$text $currency';
  }

  /// [amount] with its currency, hryvnias too (`30 000,00 грн`): for an amount
  /// that stands alone, with no heading of a column to name the currency.
  static String money(Object? value, [String? currency]) {
    final text = amountIn(value, currency);
    final hryvnias = currency == null || isNationalCurrency(currency);
    return hryvnias && text.isNotEmpty ? '$text\u00a0грн' : text;
  }

  static String qty(Object? value) => _decimal(value, 3);

  /// A quantity as it is read, without the zeros after the comma that say
  /// nothing: `1600.000` → `1 600`, `2.500` → `2,5`.
  static String qtyRead(Object? value) {
    if (value == null) return '';
    final text = value.toString();
    return Decimal.tryParse(text)?.normalize().format() ?? text;
  }

  static String price(Object? value) => _decimal(value, 4);

  /// At least 4 digits and all the significant ones: `41,2500`, `0,0017576`.
  static String rate(Object? value) {
    if (value == null) return '';
    final text = value.toString();
    if (text.trim().isEmpty) return '';
    final d = Decimal.tryParse(text);
    if (d == null) return text;
    final (scale, minShown) = (FieldKind.rate.scale!, FieldKind.rate.minShown!);
    return d.rescale(scale).trimToMinScale(minShown).format();
  }

  /// Writes a fraction from the server as a percent: `0.03` → `3 %`, `0.185` →
  /// `18,5 %`; with [scale] the number of digits after the comma is fixed
  /// (`0.955` with `0` → `96 %`, half away from zero). Empty if the value is
  /// absent or malformed. Only formats the server's number: the share itself
  /// comes from the server.
  static String percent(Object? fraction, {int? scale}) {
    final p = percentOf(fraction);
    if (p == null) return '';
    return '${(scale == null ? p.normalize() : p.rescale(scale)).format()} %';
  }

  /// The whole percent of a fraction from the server (`0.955` → `96`), used as
  /// the width of a bar; `0` if the value is absent or malformed.
  static int wholePercent(Object? fraction) =>
      percentOf(fraction)?.rescale(0).units.toInt() ?? 0;

  /// The filled share of a bar (0…1) for a percent from the server (`62.5` →
  /// `0.625`, to hundredths of a percent; above 100 gives `1`). Only the bar
  /// width is a `double`; the numbers shown are the server's. `0` if the value
  /// is absent or malformed.
  static double barOfPercent(Object? percent) {
    final p = Decimal.tryParse(percent?.toString() ?? '');
    if (p == null) return 0;
    return (p.rescale(2).units.toInt() / 10000).clamp(0, 1).toDouble();
  }

  /// A fraction from the server as a number of percent (`0.185` → `18.5`), for
  /// code that writes a share with its own digits (the card of an explanation);
  /// `null` if the value is absent or malformed.
  static Decimal? percentOf(Object? fraction) {
    final d = switch (fraction) {
      null => null,
      final Decimal d => d,
      _ => Decimal.tryParse(fraction.toString()),
    };
    return d == null ? null : d * Decimal.fromInt(100);
  }

  /// The sign of a wire decimal: `1`, `-1` or `0` (also for an empty or
  /// malformed value). It decides the tone or side in which a server amount is
  /// shown.
  static int signOf(Object? value) =>
      value == null ? 0 : (Decimal.tryParse(value.toString())?.sign ?? 0);

  /// A wire decimal without its sign: `"-120.50"` → `"120.50"` (the side is
  /// given in words, «Дт» / «Кт»).
  static String unsigned(Object? value) {
    final text = value?.toString().trim() ?? '';
    return text.startsWith('-') || text.startsWith('+')
        ? text.substring(1)
        : text;
  }

  /// Whether [value] is a wire decimal (`"12.5"`, `"-3"`).
  static bool isDecimal(Object? value) =>
      value != null && Decimal.tryParse(value.toString()) != null;

  /// Litres as a waybill prints them: two decimals, three when the third is
  /// significant («4,55», «14,364»).
  static String litres(Object? value) {
    if (value == null) return '';
    final d = Decimal.tryParse(value.toString());
    if (d == null) return value.toString();
    final n = d.normalize();
    return n.scale <= 2 ? amount(n.toString()) : qty(n.toString());
  }

  /// Formats without changing scale: `"12.5"` → `"12,5"`.
  static String decimal(Object? value) => _decimal(value, null);

  static String _decimal(Object? value, int? scale) {
    if (value == null) return '';
    final text = value.toString();
    if (text.trim().isEmpty) return '';
    final d = Decimal.tryParse(text);
    if (d == null) return text;
    return d.format(fractionDigits: scale);
  }

  /// Formats a wire value according to a field/column kind. A [plain]
  /// number (a year, a numeric code) is shown without thousands separators.
  static String byKind(FieldKind kind, Object? value, {bool plain = false}) {
    if (value == null) return '';
    if (plain && kind.isNumeric) return numberForEditing(value);
    return switch (kind) {
      FieldKind.amount => amount(value),
      FieldKind.qty => qty(value),
      FieldKind.price => price(value),
      FieldKind.rate => rate(value),
      FieldKind.decimal => decimal(value),
      FieldKind.int_ => decimal(value),
      FieldKind.date => date(value.toString()),
      FieldKind.period => period(value.toString()),
      FieldKind.bool_ => boolLabel(value),
      FieldKind.string ||
      FieldKind.text ||
      FieldKind.enum_ ||
      FieldKind.ref ||
      FieldKind.account ||
      FieldKind.composite => value.toString(),
      // An analytics block shows the names of its values (`<field>$`), and the
      // parts of a split row show «розподілено: 3 частини» (`split$`).
      FieldKind.analytics ||
      FieldKind.costAddress ||
      FieldKind.analyticsSplit => value is Map ? '' : value.toString(),
    };
  }

  static String boolLabel(Object? value) =>
      (value == true || value == 'true' || value == 1) ? 'Так' : 'Ні';

  /// `"2026-03"` → `"03.2026"`; unparsable input is returned as is.
  static String period(String? wire) {
    if (wire == null || wire.isEmpty) return '';
    final p = Period.tryParse(wire);
    if (p == null) return wire;
    return '${p.month.toString().padLeft(2, '0')}.${p.year}';
  }

  /// Parses a month typed by the user: `03.2026`, `3.2026`, `3/2026`,
  /// `2026-03`, `03.26`, digits only as a date is typed without dots (`032026`,
  /// `0326`), a bare month number (`3`, in the year of [reference]), or the
  /// first day of the month as a whole date (`01.03.2026`). Returns `YYYY-MM`
  /// or `null`.
  static String? parsePeriodInput(String input, {DateTime? reference}) {
    final s = input.trim();
    if (s.isEmpty) return null;
    if (_wholeDate.hasMatch(s)) {
      final day = parseDateInput(s.replaceAll(' ', '.'), reference: reference);
      return day != null && day.endsWith('-01') ? day.substring(0, 7) : null;
    }
    final iso = Period.tryParse(s);
    if (iso != null) return iso.toString();
    final m =
        RegExp(r'^(\d{1,2})(?:[./\- ](\d{2}|\d{4}))?$').firstMatch(s) ??
        _monthDigits.firstMatch(s);
    if (m == null) return null;
    final month = int.parse(m.group(1)!);
    if (month < 1 || month > 12) return null;
    final yearText = m.group(2);
    final int year;
    if (yearText == null) {
      year = (reference ?? DateTime.now()).year;
    } else if (yearText.length == 2) {
      year = expandTwoDigitYear(
        int.parse(yearText),
        (reference ?? DateTime.now()).year,
      );
    } else {
      year = int.parse(yearText);
    }
    return Period(year, month).toString();
  }

  /// A whole date: `01.03.2026`, `1/3/26`, `2026-03-01`, `01032026`.
  static final _wholeDate = RegExp(
    r'^(?:\d{1,2}[./\- ]\d{1,2}[./\- ](?:\d{2}|\d{4})|\d{4}-\d{1,2}-\d{1,2}|\d{8})$',
  );

  /// The start of a whole date that is the first day of a month (`01.03.`,
  /// `0103202`, `2026-03-0`).
  static final _firstDayPrefix = RegExp(
    r'^(?:0?1[./\- ](?:0?[1-9]|1[0-2])[./\- ]\d{0,4}|01(?:0[1-9]|1[0-2])\d{3,4}|\d{4}-(?:0[1-9]|1[0-2])-0?1?)$',
  );

  /// What to say of a whole date typed as a month when it is not the first day
  /// (`15.12.2026` → «Потрібен місяць, а не день: 12.2026»); `null` for any
  /// other text.
  static String? periodInputIsDay(String input, {DateTime? reference}) {
    final s = input.trim();
    if (!_wholeDate.hasMatch(s)) return null;
    final day = parseDateInput(s.replaceAll(' ', '.'), reference: reference);
    if (day == null || day.endsWith('-01')) return null;
    return 'Потрібен місяць, а не день: ${period(day.substring(0, 7))}';
  }

  /// Whether [input] is a complete month that further typing cannot turn into
  /// another one: a four-digit year after the month (`12.2025`, `3 2026`) or
  /// ISO `2025-12`.
  ///
  /// Every shorter form [parsePeriodInput] accepts is also a prefix of a longer
  /// month: `12.20` of 12.2025, a bare `1` of `12`. While the user is typing,
  /// such text is not yet a month; it becomes one when the field is committed
  /// (no typed digit is lost).
  static bool isCompletePeriodInput(String input) {
    final s = input.trim();
    return RegExp(r'^\d{1,2}[./\- ]\d{4}$').hasMatch(s) ||
        RegExp(r'^\d{6}$').hasMatch(s) ||
        (RegExp(r'\d{4}$|^\d{4}-').hasMatch(s) &&
            _wholeDate.hasMatch(s) &&
            parsePeriodInput(s) != null) ||
        Period.tryParse(s) != null;
  }

  /// A month typed as digits only: two digits of the month and the year of
  /// two or four digits (`0326`, `032026`).
  static final _monthDigits = RegExp(r'^(\d{2})(\d{2}|\d{4})$');

  /// `"2026-03-15"` → `"15.03.2026"`; unparsable input is returned as is.
  static String date(String? iso) {
    if (iso == null || iso.isEmpty) return '';
    final d = parseIso(iso);
    return d == null ? iso : _displayDate.format(d);
  }

  /// `"2026-03-15T10:20:00Z"` → `"15.03.2026 10:20"` in local time.
  static String dateTime(String? iso) {
    if (iso == null || iso.isEmpty) return '';
    final d = DateTime.tryParse(iso);
    return d == null ? iso : _displayDateTime.format(d.toLocal());
  }

  static DateTime? parseIso(String? iso) {
    if (iso == null) return null;
    final m = RegExp(r'^(\d{4})-(\d{2})-(\d{2})').firstMatch(iso);
    if (m == null) return null;
    return _validDate(
      int.parse(m.group(1)!),
      int.parse(m.group(2)!),
      int.parse(m.group(3)!),
    );
  }

  static String iso(DateTime d) => _isoDate.format(d);

  static DateTime? _validDate(int y, int m, int d) {
    if (m < 1 || m > 12 || d < 1 || d > 31) return null;
    final dt = DateTime(y, m, d);
    if (dt.year != y || dt.month != m || dt.day != d) return null;
    return dt;
  }

  /// The full year of a two-digit [yy] typed in [referenceYear]: the year
  /// ending in [yy] within the 100 years from 79 years back to 20 years
  /// ahead. In 2026 `00`–`46` are 2000–2046 (contracts and leases ahead),
  /// `47`–`99` are 1947–1999 (dates of birth, hiring).
  static int expandTwoDigitYear(int yy, int referenceYear) {
    final year = referenceYear - referenceYear % 100 + yy;
    if (year > referenceYear + 20) return year - 100;
    if (year <= referenceYear - 80) return year + 100;
    return year;
  }

  /// Parses user date input to ISO `YYYY-MM-DD`.
  ///
  /// Accepts `15.03.2026`, `15.03.26`, `15/03/2026`, `15032026`, `150326`,
  /// ISO, and a bare day or `day.month` (completed from [reference]).
  static String? parseDateInput(String input, {DateTime? reference}) {
    final s = input.trim();
    if (s.isEmpty) return null;
    final ref = reference ?? DateTime.now();
    final isoMatch = RegExp(r'^(\d{4})-(\d{1,2})-(\d{1,2})$').firstMatch(s);
    if (isoMatch != null) {
      final d = _validDate(
        int.parse(isoMatch.group(1)!),
        int.parse(isoMatch.group(2)!),
        int.parse(isoMatch.group(3)!),
      );
      return d == null ? null : iso(d);
    }
    int year(String y) => y.length == 2
        ? expandTwoDigitYear(int.parse(y), ref.year)
        : int.parse(y);
    final sep = RegExp(r'^(\d{1,2})[./-](\d{1,2})(?:[./-](\d{2}|\d{4}))?$')
        .firstMatch(s);
    if (sep != null) {
      final y = sep.group(3) == null ? ref.year : year(sep.group(3)!);
      final d = _validDate(
        y,
        int.parse(sep.group(2)!),
        int.parse(sep.group(1)!),
      );
      return d == null ? null : iso(d);
    }
    final digits = RegExp(r'^\d+$').hasMatch(s) ? s : null;
    if (digits != null) {
      DateTime? d;
      switch (digits.length) {
        case 1:
        case 2:
          d = _validDate(ref.year, ref.month, int.parse(digits));
        case 4:
          d = _validDate(
            ref.year,
            int.parse(digits.substring(2)),
            int.parse(digits.substring(0, 2)),
          );
        case 6:
          d = _validDate(
            year(digits.substring(4)),
            int.parse(digits.substring(2, 4)),
            int.parse(digits.substring(0, 2)),
          );
        case 8:
          d = _validDate(
            int.parse(digits.substring(4)),
            int.parse(digits.substring(2, 4)),
            int.parse(digits.substring(0, 2)),
          );
      }
      return d == null ? null : iso(d);
    }
    return null;
  }

  /// Returns «У листопаді 2026 немає 31-го числа» if [input] is a day (`31`), a
  /// day and month (`3102`, `31.02`) or a full date (`31112026`) whose day is
  /// past the end of its month: the reason the date is rejected, shown instead
  /// of «Формат дати». `null` for any other text.
  static String? dateInputNoSuchDay(String input, {DateTime? reference}) {
    final s = input.trim();
    final ref = reference ?? DateTime.now();
    int? year, month, day;
    final sep = RegExp(r'^(\d{1,2})[./-](\d{1,2})(?:[./-](\d{2}|\d{4}))?$')
        .firstMatch(s);
    if (sep != null) {
      day = int.parse(sep.group(1)!);
      month = int.parse(sep.group(2)!);
      final y = sep.group(3);
      year = y == null
          ? ref.year
          : (y.length == 2
                ? expandTwoDigitYear(int.parse(y), ref.year)
                : int.parse(y));
    } else if (RegExp(r'^\d+$').hasMatch(s)) {
      switch (s.length) {
        case 1 || 2:
          (year, month, day) = (ref.year, ref.month, int.parse(s));
        case 4:
          (year, month, day) = (
            ref.year,
            int.parse(s.substring(2)),
            int.parse(s.substring(0, 2)),
          );
        case 6:
          (year, month, day) = (
            expandTwoDigitYear(int.parse(s.substring(4)), ref.year),
            int.parse(s.substring(2, 4)),
            int.parse(s.substring(0, 2)),
          );
        case 8:
          (year, month, day) = (
            int.parse(s.substring(4)),
            int.parse(s.substring(2, 4)),
            int.parse(s.substring(0, 2)),
          );
      }
    }
    if (year == null || month == null || day == null) return null;
    if (month < 1 || month > 12 || day < 29 || day > 31) return null;
    final last = DateTime(year, month + 1, 0).day;
    if (day <= last) return null;
    return 'У ${_monthsLocative[month - 1]} $year немає $day-го числа';
  }

  static const _monthsLocative = [
    'січні',
    'лютому',
    'березні',
    'квітні',
    'травні',
    'червні',
    'липні',
    'серпні',
    'вересні',
    'жовтні',
    'листопаді',
    'грудні',
  ];

  /// Handles the keys that change a date field instead of being typed: `+` for
  /// the next day, `-` for the previous one, `т` / `t` for [today] (the
  /// business date of the server). Returns the new text of the field, or `null`
  /// if [char] is typed as usual.
  ///
  /// `-` is also a separator (`31-12-2025`, ISO `2025-12-31`), so it moves the
  /// date only when [text] is already a complete date ([isCompleteDateInput]);
  /// this keeps `31-12` intact while the year is still being typed. `+` on an
  /// empty field enters [today]; on text that is not a date it does nothing.
  static String? dateKeyInput(
    String text,
    String char, {
    required DateTime today,
  }) {
    final day = DateTime(today.year, today.month, today.day);
    switch (char) {
      case 'т' || 'Т' || 't' || 'T':
        return date(iso(day));
      case '+' || '-':
        final s = text.trim();
        if (char == '-' && !isCompleteDateInput(s)) return null;
        if (s.isEmpty) return date(iso(day));
        final base = parseIso(parseDateInput(s, reference: today));
        if (base == null) return char == '+' ? text : null;
        final step = char == '+' ? 1 : -1;
        return date(iso(DateTime(base.year, base.month, base.day + step)));
    }
    return null;
  }

  /// Whether [input] is a complete date that further typing cannot turn into
  /// another one: a four-digit year after the day and month (`22.12.2025`,
  /// `5.3.2026`), eight digits (`22122025`) or ISO with a two-digit day.
  ///
  /// Every shorter form [parseDateInput] accepts is also a prefix of a longer
  /// date: `22.12.20` and `221220` of 22.12.2025, `22.1` of 22.12, `2212` of
  /// 221225. While the user is typing, such text is not yet a date; it becomes
  /// one when the field is committed (no typed digit is lost).
  static bool isCompleteDateInput(String input) {
    final s = input.trim();
    return RegExp(r'^\d{1,2}[./-]\d{1,2}[./-]\d{4}$').hasMatch(s) ||
        RegExp(r'^\d{8}$').hasMatch(s) ||
        RegExp(r'^\d{4}-\d{1,2}-\d{2}$').hasMatch(s);
  }

  /// Whether further typing can still turn [input] into a date [parseDateInput]
  /// accepts; a date it already accepts counts too.
  ///
  /// A date field reports a format error only for text that no further typing
  /// can complete (`32`, `15.13`, `31.04.`); a prefix such as `15112` on the
  /// way to `151125` is not an error yet. 29 February is allowed until a
  /// four-digit year rules it out. ISO input is recognized for years 1900–2199,
  /// so `2025` on the way to `2025-12-22` is not an error, while `3201` (32
  /// January) is.
  static bool isDateInputPrefix(String input) {
    final s = input.trim();
    if (s.isEmpty) return true;
    final sep = RegExp(r'^(\d{1,2})[./-](\d{0,2})(?:([./-])(\d{0,4}))?$')
        .firstMatch(s);
    if (sep != null &&
        _dayMonthYearPrefix(
          sep.group(1)!,
          sep.group(2)!,
          sep.group(4),
          dayClosed: true,
          monthClosed: sep.group(3) != null,
          digitsOnly: false,
        )) {
      return true;
    }
    final digits = RegExp(r'^(\d{1,2})(\d{0,2})(\d{0,4})$').firstMatch(s);
    if (digits != null &&
        _dayMonthYearPrefix(
          digits.group(1)!,
          digits.group(2)!,
          digits.group(3)!.isEmpty ? null : digits.group(3),
          dayClosed: digits.group(2)!.isNotEmpty,
          monthClosed: digits.group(3)!.isNotEmpty,
          digitsOnly: true,
        )) {
      return true;
    }
    final isoYear = RegExp(r'^(?:[12]|(?:19|20|21)\d{0,2})$');
    if (isoYear.hasMatch(s)) return true;
    final iso = RegExp(r'^((?:19|20|21)\d{2})-(\d{0,2})(?:(-)(\d{0,2}))?$')
        .firstMatch(s);
    if (iso == null) return false;
    final month = iso.group(2)!;
    final monthClosed = iso.group(3) != null;
    if (!_partPrefix(month, 12, closed: monthClosed, twoDigits: false)) {
      return false;
    }
    final day = iso.group(4) ?? '';
    if (!_partPrefix(day, 31, closed: false, twoDigits: false)) return false;
    if (day.length == 2 && monthClosed) {
      return _validDate(
            int.parse(iso.group(1)!),
            int.parse(month),
            int.parse(day),
          ) !=
          null;
    }
    return true;
  }

  /// Whether further typing can still turn [input] into a month
  /// [parsePeriodInput] accepts; see [isDateInputPrefix].
  static bool isPeriodInputPrefix(String input) {
    final s = input.trim();
    if (s.isEmpty || _firstDayPrefix.hasMatch(s)) return true;
    final sep = RegExp(r'^(\d{1,2})[./\- ](\d{0,4})$').firstMatch(s);
    if (sep != null) {
      return _partPrefix(sep.group(1)!, 12, closed: true, twoDigits: false);
    }
    if (RegExp(r'^\d{1,2}$').hasMatch(s) &&
        _partPrefix(s, 12, closed: false, twoDigits: false)) {
      return true;
    }
    if (RegExp(r'^(?:[12]|(?:19|20|21)\d{0,2})$').hasMatch(s)) return true;
    // Digits only on the way to `ММРРРР` (`1020` of `102026`).
    final digits = RegExp(r'^(\d{2})\d{1,4}$').firstMatch(s);
    if (digits != null &&
        _partPrefix(digits.group(1)!, 12, closed: true, twoDigits: true)) {
      return true;
    }
    final iso = RegExp(r'^(?:19|20|21)\d{2}-(\d{0,2})$').firstMatch(s);
    return iso != null &&
        _partPrefix(iso.group(1)!, 12, closed: false, twoDigits: true);
  }

  /// Whether the day or month part being typed, [text] of up to two digits, can
  /// still become 1..[max]. [closed] means a separator (or the next part)
  /// follows, so the part is complete; [twoDigits] means the form needs two
  /// digits (`ДДММ`, ISO month), so a first digit above 1 (or 3 for a day) can
  /// no longer fit.
  static bool _partPrefix(
    String text,
    int max, {
    required bool closed,
    required bool twoDigits,
  }) {
    if (text.isEmpty) return !closed;
    final v = int.parse(text);
    if (text.length == 2 || closed) return v >= 1 && v <= max;
    return !twoDigits || v <= max ~/ 10;
  }

  static bool _dayMonthYearPrefix(
    String day,
    String month,
    String? year, {
    required bool dayClosed,
    required bool monthClosed,
    required bool digitsOnly,
  }) {
    if (!_partPrefix(day, 31, closed: dayClosed, twoDigits: false)) {
      return false;
    }
    if (!_partPrefix(
      month,
      12,
      closed: monthClosed,
      twoDigits: digitsOnly && month.isNotEmpty,
    )) {
      return false;
    }
    if (month.length == 2 || (monthClosed && month.isNotEmpty)) {
      // The longest month it can be: 29 February until the year is known.
      final m = int.parse(month);
      final d = int.parse(day);
      final maxDay = m == 2 ? 29 : DateTime(2001, m + 1, 0).day;
      if (d > maxDay) return false;
      if (year != null && year.length == 4) {
        return _validDate(int.parse(year), m, d) != null;
      }
    }
    return true;
  }

  /// Normalises numeric input to the wire form of [kind].
  ///
  /// Returns `null` for empty input. Throws [FormatException] with a
  /// Ukrainian message when the input is not a number.
  static String? normalizeNumberInput(String input, FieldKind kind) {
    final s = input.trim();
    if (s.isEmpty) return null;
    final fraction = s.contains('/');
    final d = fraction ? _fraction(s) : Decimal.tryParse(s);
    if (d == null) throw const FormatException('Введіть число');
    if (kind == FieldKind.int_) {
      if (d.rescale(0) != d) throw const FormatException('Введіть ціле число');
      return d.rescale(0).toString();
    }
    final scale = kind.scale;
    if (scale == null) return d.normalize().toString();
    // A fraction is either taken exactly or explained: «1/8» in a field with
    // two decimals is not silently rounded to 0,13.
    if (fraction && d.rescale(scale) != d) {
      final exact = d.normalize().toString().replaceFirst('.', ',');
      throw FormatException(
        '«$s» = $exact: у полі після коми лише $scale '
        '${scale < 5 ? 'знаки' : 'знаків'} — введіть округлене число',
      );
    }
    return d.rescale(scale).trimToMinScale(kind.minShown!).toString();
  }

  /// A common fraction typed into a number field, «1/4» → 0,25 (the share of a
  /// writ is written this way, and no typed character may be lost silently). A
  /// fraction with a finite decimal is taken exactly; one without («1/3») is
  /// not silently rounded: the field says why and keeps the text. `null` if the
  /// text is not a fraction at all.
  static Decimal? _fraction(String s) {
    final m = RegExp(r'^([+-]?[\d\s  ]*[.,]?\d*)\s*/\s*([\d\s  ]*[.,]?\d*)$')
        .firstMatch(s);
    if (m == null) return null;
    final a = Decimal.tryParse(m[1]!);
    final b = Decimal.tryParse(m[2]!);
    if (a == null || b == null) return null;
    if (b.isZero) throw const FormatException('Знаменник дробу не може бути 0');
    // A / b = (ua · 10^sb) / (ub · 10^sa).
    var p = a.units * BigInt.from(10).pow(b.scale);
    var q = b.units * BigInt.from(10).pow(a.scale);
    if (q.isNegative) {
      p = -p;
      q = -q;
    }
    final g = p.gcd(q);
    if (g != BigInt.zero) {
      p = p ~/ g;
      q = q ~/ g;
    }
    // Finite in decimals only when the denominator has no prime but 2 and 5.
    var rest = q;
    var twos = 0;
    var fives = 0;
    while (rest % BigInt.two == BigInt.zero) {
      rest = rest ~/ BigInt.two;
      twos++;
    }
    while (rest % BigInt.from(5) == BigInt.zero) {
      rest = rest ~/ BigInt.from(5);
      fives++;
    }
    if (rest != BigInt.one) {
      throw FormatException(
        '«$s» не має точного десяткового запису — введіть десяткове число '
        '(наприклад, 0,3333) або дріб на 2, 4, 5, 8, 10…',
      );
    }
    final digits = twos > fives ? twos : fives;
    final units = p * (BigInt.from(10).pow(digits) ~/ q);
    return DecimalUnits.fromMinorUnits(units, digits);
  }

  /// Wire value to text shown in an input box: no grouping, decimal comma.
  static String numberForEditing(Object? value) {
    if (value == null) return '';
    final d = Decimal.tryParse(value.toString());
    if (d == null) return value.toString();
    return d.format(groupSeparator: '');
  }
}
