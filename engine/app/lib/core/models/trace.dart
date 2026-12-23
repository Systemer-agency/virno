/// The parts of a stored calculation trace that the program shows itself: a
/// value in the server's canonical form, a table the calculation summed (the
/// breakdown of a step of the closing, `core/models/diagnostic.dart`) and a
/// reference to a norm (the options of the accounting policy,
/// `core/models/meta.dart`). The explanation card of another edition reads the
/// same shapes.
library;

import '../format/currency.dart';
import '../format/decimal.dart';
import '../json.dart';
import 'server_enums.g.dart';

// The unit of a value is generated.
export 'server_enums.g.dart' show TraceUnit;

/// A number, a date or a month of a trace in the canonical form of
/// the server (`"1234.50"`, `2026-03-31`, `2026-03`).
class TraceValue {
  const TraceValue({
    required this.unit,
    required this.value,
    this.unitWire = '',
    this.currency,
  });

  /// Reads `{unit, value, currency}`; a bare number or string is a value
  /// without a unit (`data.expected` of the «not reproduced» error).
  factory TraceValue.fromJson(Object? json) {
    if (json is Map) {
      final r = JsonReader(asJsonMap(json, 'value'));
      final wire = r.stringOr('unit', '');
      return TraceValue(
        unit: TraceUnit.parse(wire),
        unitWire: wire,
        value: r.stringOr('value', ''),
        currency: foreignCurrency(r.optString('currency')),
      );
    }
    return TraceValue(unit: null, value: json?.toString() ?? '');
  }

  /// No value: a node of the tree the server sent without one.
  static const empty = TraceValue(unit: null, value: '');

  /// What the value measures (`Value.unit`, the generated `TraceUnit`). `null`
  /// if it has no unit or one from a newer server, which is shown as sent
  /// ([unitWire]).
  final TraceUnit? unit;

  /// The unit as sent (the name of a unit this client does not know).
  final String unitWire;

  /// The value as sent.
  final String value;

  /// The foreign currency of an amount or a rate (`USD`); `null` for an amount
  /// in hryvnias or a value that is not money.
  final String? currency;

  bool get isEmpty => value.isEmpty;

  /// The value as a number; `null` for a date, a month and anything that
  /// is not a number.
  Decimal? get decimal => switch (unit) {
    TraceUnit.date || TraceUnit.period || TraceUnit.text => null,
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
    TraceUnit.fxRate ||
    null => Decimal.tryParse(value),
  };

  /// Whether both are the same number (or the same text when they are not
  /// numbers): `510.4800` equals `510.48`.
  bool sameNumber(TraceValue other) {
    final (a, b) = (decimal, other.decimal);
    return a != null && b != null ? a == b : value == other.value;
  }

  @override
  String toString() => [
    value,
    unitWire.isEmpty ? (unit?.wire ?? '') : unitWire,
    ?currency,
  ].where((s) => s.isNotEmpty).join(' ');
}

/// A column of a [TraceTable].
class TraceColumn {
  const TraceColumn({required this.key, required this.label, this.unit});

  factory TraceColumn.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return TraceColumn(
      key: r.stringOr('key', ''),
      label: r.stringOr('label', ''),
      unit: TraceUnit.parse(json['unit']),
    );
  }

  final String key;
  final String label;

  /// `null` for a column without a unit or with a unit from a newer server.
  final TraceUnit? unit;
}

/// A table the calculation summed: the months of an average, the batches
/// of a write-off.
class TraceTable {
  const TraceTable({
    required this.code,
    required this.label,
    required this.columns,
    required this.rows,
    this.totals = const {},
    this.truncated = false,
    this.rowCount,
  });

  factory TraceTable.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return TraceTable(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', ''),
      columns: [for (final c in r.mapList('columns')) TraceColumn.fromJson(c)],
      rows: [
        for (final row in r.list('rows'))
          [for (final cell in asJsonList(row, 'row')) cell?.toString()],
      ],
      totals: {
        for (final e in r.mapOr('totals').entries)
          if (e.value != null) e.key: e.value.toString(),
      },
      truncated: r.boolOr('truncated', false),
      rowCount: r.optInt('rowCount'),
    );
  }

  final String code;
  final String label;
  final List<TraceColumn> columns;

  /// The cells in [columns] order, in the server's canonical form; `null` is an
  /// empty cell.
  final List<List<String?>> rows;

  /// The totals by column key (only the columns that have one).
  final Map<String, String> totals;

  /// The server cut the table: [rows] are only its beginning.
  final bool truncated;

  /// The full number of rows when the response cut the table to its budget;
  /// `null` if the server does not know it (a trace cut when it was written) or
  /// did not cut the table. [totals] cover all the rows.
  final int? rowCount;

  /// The column with [key], or `null`.
  TraceColumn? column(String key) {
    for (final c in columns) {
      if (c.key == key) return c;
    }
    return null;
  }

  /// The cell at [row] and [column] as a value in the column's unit.
  TraceValue? cell(int row, int column) {
    if (row >= rows.length || column >= rows[row].length) return null;
    final text = rows[row][column];
    if (text == null) return null;
    return TraceValue(unit: columns[column].unit, value: text);
  }

  /// The total of the column [key] as a value in the column's unit.
  TraceValue? total(String key) {
    final text = totals[key];
    final col = column(key);
    if (text == null || col == null) return null;
    return TraceValue(unit: col.unit, value: text);
  }
}

/// A norm in force on a date: of a rule of a calculation, of an option of
/// the accounting policy.
class NormRef {
  const NormRef({
    required this.act,
    this.article = '',
    this.redaction,
    this.verified,
    this.url,
  });

  factory NormRef.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final url = r.optString('url');
    final verified = json['verified'];
    return NormRef(
      act: r.stringOr('act', ''),
      article: r.stringOr('article', ''),
      redaction: r.optString('redaction'),
      verified: verified is bool ? verified : null,
      url: url == null || url.isEmpty ? null : url,
    );
  }

  /// «ПКУ», «Закон № 2464-VI».
  final String act;

  /// «п. 167.1»; empty means the act as a whole.
  final String article;

  /// The date of the act's revision that the norm was checked against,
  /// `YYYY-MM-DD`.
  final String? redaction;

  /// Whether the norm was checked against the primary source. `false`: it is
  /// shown with the mark «не звірено» during closed testing. `null`: the build
  /// does not say (in the open build, whether a norm was checked is part of the
  /// explanations, which it does not have).
  final bool? verified;

  /// A link to the act's text on zakon.rada.gov.ua (without the article anchor:
  /// the card shows the article and the revision beside it); `null` if the act
  /// is not in the server's registry, so there is nothing to open.
  final String? url;

  /// Whether the norm has an address to open.
  bool get opens => url != null;

  /// Whether [other] points to the same place in the same act.
  bool sameAs(NormRef other) => act == other.act && article == other.article;
}
