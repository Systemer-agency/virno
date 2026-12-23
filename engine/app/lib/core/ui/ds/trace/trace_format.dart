/// How the values of a trace and a reference to a norm read in Ukrainian
/// («Пояснення розрахунку»): numbers by their unit, a norm with its edition.
/// Pure functions, shared by the trace table, the options of the accounting
/// policy and their tests.
library;

import '../../../format/decimal.dart';
import '../../../format/formatters.dart';
import '../../../models/trace.dart';

abstract final class TraceFormat {
  /// The no-break space between a number and its unit, as between the
  /// groups of digits.
  static const nbsp = '\u00A0';

  /// Digits after the comma an unrounded amount shows before «…».
  static const exactDigits = 6;

  /// [v] as a user reads it: `4 500,00`, `18 %`, `15 дн.`, `31.03.2026`,
  /// `03.2026`.
  ///
  /// With [unit] `false` it leaves out what a column header or the context
  /// already says: «дн.», «год», «міс.» and the sign of a value in hundredths
  /// ([TraceUnit.percent]); a share ([TraceUnit.rate]) is always shown as a
  /// percentage. [full] shows every digit of an unrounded amount instead of
  /// cutting it at [exactDigits].
  ///
  /// An amount in a foreign currency always shows its code (`100,00 USD`),
  /// regardless of [unit], because it is not in hryvnias like the other
  /// amounts. [uah] marks the amounts in hryvnias with «грн», beside an amount
  /// in a currency. A currency rate is shown as a bare number (`41,25`).
  static String value(
    TraceValue v, {
    bool unit = true,
    bool full = false,
    bool uah = false,
  }) {
    if (v.isEmpty) return '';
    if (v.unit == TraceUnit.date) return Fmt.date(v.value);
    if (v.unit == TraceUnit.period) return Fmt.period(v.value);
    final d = v.decimal;
    if (d == null) return v.value;
    String suffixed(String number, String suffix) =>
        unit ? '$number$nbsp$suffix' : number;
    String n(Decimal x) => _cut(x, full: full);
    String money(String number) => switch (v.currency) {
      final c? => '$number$nbsp$c',
      null when uah =>
        '$number$nbsp'
            'грн',
      null => number,
    };
    return switch (v.unit) {
      TraceUnit.money => money(d.format(fractionDigits: 2)),
      TraceUnit.moneyExact => money(_exact(d, full: full)),
      TraceUnit.fxRate => n(d),
      TraceUnit.rate => '${n(Fmt.percentOf(d)!.normalize())}$nbsp%',
      TraceUnit.percent => suffixed(n(d), '%'),
      TraceUnit.days => suffixed(n(d), 'дн.'),
      TraceUnit.hours => suffixed(n(d), 'год'),
      TraceUnit.months => suffixed(n(d), 'міс.'),
      TraceUnit.qty ||
      TraceUnit.count ||
      TraceUnit.coef ||
      TraceUnit.date ||
      TraceUnit.period ||
      TraceUnit.text ||
      null => n(d),
    };
  }

  /// A number that is not an amount (a share of time, a coefficient), formatted
  /// by the rule of unrounded amounts: every digit up to [exactDigits], the
  /// rest cut and marked «…» (`0,261904…`, not 28 digits). The digits it has
  /// are kept: `101,0`, `1 250,500`.
  static String _cut(Decimal d, {required bool full}) {
    if (full || d.normalize().scale <= exactDigits) return d.format();
    final text = d.normalize().toString();
    final cut = text.indexOf('.') + 1 + exactDigits;
    return '${Decimal.parse(text.substring(0, cut)).normalize().format()}…';
  }

  /// At least two digits after the comma and every significant one up to
  /// [exactDigits]; the rest is cut (not rounded) and marked «…».
  static String _exact(Decimal d, {required bool full}) {
    final n = d.trimToMinScale(2);
    if (full || n.scale <= exactDigits) return n.format();
    final text = n.toString();
    final cut = text.indexOf('.') + 1 + exactDigits;
    return '${Decimal.parse(text.substring(0, cut)).format()}…';
  }

  /// Whether a column of [unit] holds numbers (right aligned, tabular
  /// figures).
  static bool isNumeric(TraceUnit? unit) => switch (unit) {
    TraceUnit.date || TraceUnit.period || TraceUnit.text || null => false,
    TraceUnit.money ||
    TraceUnit.moneyExact ||
    TraceUnit.rate ||
    TraceUnit.percent ||
    TraceUnit.qty ||
    TraceUnit.days ||
    TraceUnit.hours ||
    TraceUnit.months ||
    TraceUnit.count ||
    TraceUnit.coef ||
    TraceUnit.fxRate => true,
  };
}

/// A reference to a norm: «ПКУ п. 167.1, редакція від 01.11.2026».
abstract final class NormFormat {
  /// «ПКУ п. 167.1»; an act without an article is the act alone.
  static String norm(NormRef n) =>
      n.article.isEmpty ? n.act : '${n.act} ${n.article}';

  /// «редакція від 01.11.2026»; empty without a date.
  static String redaction(NormRef n) => switch (n.redaction) {
    final date? when date.isNotEmpty => 'редакція від ${Fmt.date(date)}',
    _ => '',
  };

  /// What «Скопіювати» puts on the clipboard: the norm with its edition.
  static String normToCopy(NormRef n) {
    final edition = redaction(n);
    return edition.isEmpty ? norm(n) : '${norm(n)}, $edition';
  }
}
