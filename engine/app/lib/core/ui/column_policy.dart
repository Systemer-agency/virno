/// How every table in the client presents amounts in a currency («Таблиці»,
/// «Суми у валюті»). The columns run «Валюта → Сума у валюті → Сума, грн»: the
/// amount in a currency is the primary value and the hryvnia amount is its
/// translation at the rate (П(С)БО 21 п. 5–6). In hryvnia rows the amount in a
/// currency is blank, because it would only repeat the hryvnia.
///
/// The order comes from the model, not from the order in which a register or
/// document declares its fields: an amount declares `currencyOf`, either the
/// column that holds its currency code (`cash.currency`) or the object that has
/// a currency (`settlements.contract`; the server sends that currency's code in
/// the row as `<object>$currency`). The server applies the same rule to reports
/// (`ReportResult::arrange`), so screen, print and XLSX agree.
library;

import '../format/currency.dart' as currency;

/// A column as the policy sees it.
class PolicyColumn {
  const PolicyColumn(
    this.key, {
    this.currencyOf,
    this.isAmount = false,
    this.holdsCurrencyCode = false,
  });

  final String key;

  /// For an amount in a currency, the key of the column (or object column) that
  /// gives its currency; `null` if this is not such an amount.
  final String? currencyOf;

  /// An amount column (in hryvnias unless [currencyOf] is set).
  final bool isAmount;

  /// The column holds a currency code (`USD`), so an amount in that currency
  /// follows it directly.
  final bool holdsCurrencyCode;
}

abstract final class ColumnPolicy {
  /// The national currency according to the server (`meta.model`
  /// `nationalCurrency`): its rows leave the amount in a currency blank.
  static String get nationalCurrency => currency.nationalCurrency;

  /// The key of the derived «Валюта» column of the object column [object]
  /// (`contract$currency`), also the key of its value in a row.
  static String currencyKeyOf(String object) => '$object\$currency';

  /// Whether [code] is the national currency or no currency at all.
  static bool isNational(Object? code) => currency.isNationalCurrency(code);

  /// The display order of [columns], as keys. An amount in a currency comes
  /// right after its currency column (after any amounts of that currency
  /// already placed there). If its currency comes from an object, a derived
  /// column [currencyKeyOf] and the amount go right before the first amount in
  /// hryvnias. Every other column keeps its place.
  static List<String> order(List<PolicyColumn> columns) {
    final byKey = {for (final c in columns) c.key: c};
    final out = [
      for (final c in columns)
        if (c.currencyOf == null) c.key,
    ];
    for (final c in columns) {
      final cur = c.currencyOf;
      if (cur == null) continue;
      final codeColumn = byKey[cur];
      if (codeColumn != null && codeColumn.holdsCurrencyCode) {
        var at = out.indexOf(cur) + 1;
        while (at < out.length && byKey[out[at]]?.currencyOf == cur) {
          at++;
        }
        out.insert(at, c.key);
        continue;
      }
      final derived = currencyKeyOf(cur);
      var at = out.indexOf(derived);
      if (at >= 0) {
        at++;
        while (at < out.length && byKey[out[at]]?.currencyOf == cur) {
          at++;
        }
        out.insert(at, c.key);
        continue;
      }
      at = out.indexWhere(
        (k) => byKey[k]?.isAmount == true && byKey[k]?.currencyOf == null,
      );
      if (at < 0) at = out.length;
      out.insertAll(at, [derived, c.key]);
    }
    return out;
  }

  /// The currency code of [row] for an amount whose currency is given by
  /// [currencyOf]: the value of that column when it holds the code, else the
  /// code the server put in the row for the object ([currencyKeyOf]).
  static String? currencyIn(
    Map<String, Object?> row,
    String currencyOf, {
    required bool holdsCurrencyCode,
  }) {
    final v = holdsCurrencyCode
        ? row[currencyOf]
        : row[currencyKeyOf(currencyOf)];
    final s = v?.toString().trim() ?? '';
    return s.isEmpty ? null : s;
  }

  /// Whether the amount in a currency of a row in [currency] is shown.
  static bool showsCurrencyAmount(String? currency) => !isNational(currency);
}
