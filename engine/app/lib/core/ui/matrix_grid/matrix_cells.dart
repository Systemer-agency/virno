import '../../format/decimal.dart';
import '../../format/formatters.dart';
import '../../format/keyboard_layout.dart';
import '../../format/period.dart';
import '../../format/search_text.dart';
import '../../json.dart';
import '../../models/document.dart' show DocRow;
import '../../models/meta.dart';
import '../../models/server_enums.g.dart' show ValueTone;
import '../data_display.dart';

/// Short weekday names, Monday first: the second line of a date column.
const matrixWeekdays = ['пн', 'вт', 'ср', 'чт', 'пт', 'сб', 'нд'];

/// One value of a dimension of a matrix (a row or a column of the grid) as
/// the grid shows it: the wire [value] (an id, an ISO date) and its text.
class MatrixKey {
  const MatrixKey(
    this.value, {
    required this.label,
    this.caption,
    this.tooltip,
    this.muted = false,
  });

  /// The value of the field `rowsBy` / `colsBy` the rows hold.
  final String value;

  /// What the header shows: a name, a day of the month.
  final String label;

  /// The second line of a column header (the weekday of a date).
  final String? caption;

  /// Hover text of the header.
  final String? tooltip;

  /// A shaded column or row (a day off of the calendar).
  final bool muted;

  @override
  bool operator ==(Object other) =>
      other is MatrixKey &&
      other.value == value &&
      other.label == label &&
      other.caption == caption &&
      other.tooltip == tooltip &&
      other.muted == muted;

  @override
  int get hashCode => Object.hash(value, label, caption, tooltip, muted);
}

/// A table part read as a matrix (`TableMeta.shape` of kind `MATRIX`): which
/// rows of the table form each cell `rowsBy` × `colsBy`. Pure: the grid builds
/// it from the rows on every change.
class MatrixCells {
  MatrixCells(this.table, this.rows, {this.info, this.codes = const []})
    : shape = table.shape.matrix ?? (throw ArgumentError('not a matrix')) {
    for (var i = 0; i < rows.length; i++) {
      final r = rows[i][shape.rowsBy]?.toString();
      final c = rows[i][shape.colsBy]?.toString();
      if (r == null || r.isEmpty || c == null || c.isEmpty) continue;
      _byCell.putIfAbsent((r, c), () => []).add(i);
      _placeOf[i] = (r, c);
    }
  }

  final TableMeta table;
  final MatrixShape shape;
  final List<DocRow> rows;

  /// The server's figures for the matrix (`matrixInfo.<table>`): the rows with
  /// their columns and totals, and the attributes of the columns; `null` if
  /// there are none yet (a new document before its first answer).
  final MatrixInfo? info;

  /// The codes of the catalog behind a value that stores the code of an item
  /// (`codeOf`: the letter codes of the timesheet), loaded by the grid; empty
  /// if there are none yet or the value is not such a code.
  final List<EnumValue> codes;

  /// Whether the value is one of a closed set: a value of its list or the
  /// code of an item of its catalog.
  bool get closed =>
      valueField.kind == FieldKind.enum_ || valueField.codeOf != null;

  /// The values the value may take: of its list, or the codes of its
  /// catalog ([codes]).
  List<EnumValue> get valueChoices =>
      valueField.kind == FieldKind.enum_ ? valueField.enumValues : codes;
  late final Map<String, JsonMap> _rowInfo = {
    for (final r in info?.rowInfo ?? const <JsonMap>[])
      if (r[shape.rowsBy]?.toString() case final v? when v.isNotEmpty) v: r,
  };
  late final Map<String, JsonMap> _colInfo = {
    for (final c in info?.colInfo ?? const <JsonMap>[])
      if (c[shape.colsBy]?.toString() case final v? when v.isNotEmpty) v: c,
  };
  final _byCell = <(String, String), List<int>>{};
  final _placeOf = <int, (String, String)>{};

  FieldMeta get valueField => _field(shape.value);
  FieldMeta get rowField => _field(shape.rowsBy);
  FieldMeta get colField => _field(shape.colsBy);

  /// The fields of a cell: the value, then the details.
  List<FieldMeta> get cellFields => [
    valueField,
    for (final d in shape.details) ?table.field(d),
  ];

  /// Fields of a cell typed into the line above the grid: the value and the
  /// details the user fills (not read-only, not computed).
  List<FieldMeta> get typedFields => [
    for (final f in cellFields)
      if (f.name == shape.value || (!f.readOnly && !f.computed)) f,
  ];

  /// Whether the value is a number: right-aligned, copied as a number.
  bool get numeric => valueField.kind.isNumeric;

  FieldMeta _field(String name) =>
      table.field(name) ??
      FieldMeta(name: name, label: name, kind: FieldKind.string);

  /// Indexes in [rows] of the cell [row] × [col], in the order of the table.
  List<int> indexesOf(String row, String col) =>
      _byCell[(row, col)] ?? const [];

  /// The cell (`rowsBy`, `colsBy`) the row [index] of [rows] falls in;
  /// `null` for a row without either value or past the rows.
  (String, String)? placeOf(int index) => _placeOf[index];

  /// The rows of the cell [row] × [col].
  List<DocRow> cellOf(String row, String col) => [
    for (final i in indexesOf(row, col)) rows[i],
  ];

  /// The rows of the matrix: first those of the server's figures, in their
  /// order ([MatrixInfo.rowInfo], including a row with no values in its cells),
  /// then the values of `rowsBy` from the rows of the table in order of first
  /// appearance. They are named by their representation (`employee$`).
  List<MatrixKey> rowKeys() {
    final fromCells = <String, MatrixKey>{};
    for (final r in rows) {
      if (r[shape.rowsBy]?.toString() case final v?
          when v.isNotEmpty && !fromCells.containsKey(v)) {
        fromCells[v] = MatrixKey(v, label: displayFieldValue(rowField, r));
      }
    }
    return [
      for (final e in _rowInfo.entries)
        MatrixKey(
          e.key,
          label: switch (e.value[rowField.reprKey]) {
            final String name when name.isNotEmpty => name,
            _ => fromCells[e.key]?.label ?? e.key,
          },
        ),
      for (final e in fromCells.entries)
        if (!_rowInfo.containsKey(e.key)) e.value,
    ];
  }

  /// The text of figure [f] of row [row] (a column or a total of the row,
  /// [MatrixShape.rowColumns], [MatrixShape.rowTotals]); `''` if there is none.
  String rowFigure(String row, FieldMeta f) {
    final values = _rowInfo[row];
    return values == null ? '' : shortText(f, values);
  }

  /// The value of the figure [f] of the row [row] as the server gave it.
  Object? rowValue(String row, FieldMeta f) => _rowInfo[row]?[f.name];

  /// The text of attribute [f] of column [col] ([MatrixShape.colAttributes]);
  /// `''` if there is none.
  String colFigure(String col, FieldMeta f) {
    final values = _colInfo[col];
    return values == null ? '' : shortText(f, values);
  }

  /// [key] with the attributes of its column: shaded if not a working one
  /// ([MatrixShape.workingAttribute] is not `true`, since the server omits a
  /// `false`), with a tooltip naming them («Норма годин 8», «Святковий день»).
  MatrixKey withAttributes(MatrixKey key) {
    final values = _colInfo[key.value];
    if (values == null) return key;
    final said = [
      for (final f in shape.colAttributes)
        if (f.kind == FieldKind.bool_)
          if (values[f.name] == true && f.name != MatrixShape.workingAttribute)
            f.label
          else
            ''
        else if (shortText(f, values) case final t when t.isNotEmpty)
          '${f.label} $t',
    ].where((t) => t.isNotEmpty);
    return MatrixKey(
      key.value,
      label: key.label,
      caption: key.caption,
      tooltip: [key.tooltip ?? key.label, ...said].join('; '),
      // The server sends a boolean only when it is true (`working` is absent
      // for a day off), so a declared attribute without it is not a working
      // day.
      muted:
          shape.colAttributes.any(
            (f) => f.name == MatrixShape.workingAttribute,
          ) &&
          values[MatrixShape.workingAttribute] != true,
    );
  }

  /// The columns of the matrix as the model gives them: with `colsFrom` (a
  /// month of the header, [values]) and a date column, every day of that month;
  /// otherwise the values present in the rows, sorted.
  List<MatrixKey> colKeys(JsonMap values) {
    final from = shape.colsFrom;
    final month = from == null ? null : Period.tryParse('${values[from]}');
    if (month != null && colField.kind == FieldKind.date) {
      return [
        for (var d = 1; d <= month.lastDay.day; d++)
          withAttributes(dayKey(DateTime(month.year, month.month, d))),
      ];
    }
    final seen = <String>{
      for (final r in rows)
        if (r[shape.colsBy]?.toString() case final v? when v.isNotEmpty) v,
    };
    final sorted = seen.toList()..sort();
    return [
      for (final v in sorted)
        withAttributes(
          colField.kind == FieldKind.date && DateTime.tryParse(v) != null
              ? dayKey(DateTime.parse(v))
              : MatrixKey(
                  v,
                  label: displayFieldValue(colField, {colField.name: v}),
                ),
        ),
    ];
  }

  /// A date column: the day of the month over its weekday.
  static MatrixKey dayKey(DateTime d) => MatrixKey(
    Fmt.iso(d),
    label: '${d.day}',
    caption: matrixWeekdays[d.weekday - 1],
    tooltip: '${Fmt.date(Fmt.iso(d))}, ${matrixWeekdays[d.weekday - 1]}',
  );

  /// What a cell shows: each row of the cell as its value and the typed
  /// details, the rows apart by « / » («Р 8 / РН 2», «8 08:00»).
  String textOf(String row, String col) =>
      [for (final r in cellOf(row, col)) entryText(r)].join(' / ');

  /// One row of a cell as text: the value, then the non-empty details the
  /// user types.
  String entryText(JsonMap row) => [
    for (final f in typedFields)
      if (shortText(f, row) case final t when t.isNotEmpty) t,
  ].join(' ');

  /// Every field of the cell with its label: the line above the grid.
  String describe(String row, String col) => [
    for (final r in cellOf(row, col))
      [
        for (final f in cellFields)
          if (shortText(f, r) case final t when t.isNotEmpty) '${f.label} $t',
      ].join(', '),
  ].join('; ');

  /// A value as the narrow cell shows it: numbers without trailing zeros
  /// and grouping («8», «7,5»).
  static String shortText(FieldMeta f, JsonMap row) {
    final v = row[f.name];
    if (v == null) return '';
    if (f.kind.isNumeric) {
      final d = Decimal.tryParse(v.toString());
      if (d != null) return d.normalize().format(groupSeparator: '');
    }
    return displayFieldValue(f, row);
  }

  /// Parses what was typed into a cell: rows separated by `/` or `;`, and
  /// within a row the value and then the typed details separated by spaces («8
  /// 08:00», «Р 8 / РН 2»). Empty input clears the cell. Throws
  /// [FormatException] with a message for the user.
  List<JsonMap> parse(String text) {
    final parts = text
        .split(RegExp(r'[/;]'))
        .map((p) => p.trim())
        .where((p) => p.isNotEmpty)
        .toList();
    if (parts.length > 1 && !shape.multiple) {
      throw FormatException(
        'У клітинці лише одне значення «${valueField.label}»',
      );
    }
    final fields = typedFields;
    // A part holds the rows of one cell: «Р 8», «8», «Р8 РН2», where a second
    // value starts the next row of the cell.
    List<JsonMap> entries(String part) {
      final words = [
        for (final w in part.split(RegExp(r'\s+')))
          // «Р8»: a code and its hours without a space
          ...w.split(_lettersThenDigits),
      ];
      final out = <JsonMap>[];
      var entry = <String, Object?>{};
      var at = 0;
      for (final word in words) {
        final number = _isNumber(word);
        if (shape.multiple &&
            at > 0 &&
            closed &&
            !number &&
            entry.containsKey(shape.value)) {
          out.add(entry);
          entry = {};
          at = 0;
        }
        // Where the value is from a closed set, a number goes to the first
        // numeric field of the cell after it («8» is the hours; the server
        // decides what the value is on recalculation).
        if (at < fields.length &&
            fields[at].name == shape.value &&
            closed &&
            number &&
            _choiceOf(word) == null) {
          final hours = fields.indexWhere((f) => f.kind.isNumeric, at + 1);
          if (hours > at) at = hours;
        }
        if (at >= fields.length) {
          throw FormatException('Зайве значення «$word»');
        }
        entry[fields[at].name] = fields[at].name == shape.value
            ? _readValue(word)
            : readTyped(fields[at], word);
        at++;
      }
      if (entry.isNotEmpty) out.add(entry);
      if (out.length > 1 && !shape.multiple) {
        throw FormatException(
          'У клітинці лише одне значення «${valueField.label}»',
        );
      }
      return out;
    }

    return [for (final p in parts) ...entries(p)];
  }

  /// The value typed as [text]: a value of the closed set (its value or label,
  /// either layout), otherwise the text as typed, which the server checks.
  Object? _readValue(String text) {
    if (valueField.codeOf == null) return readTyped(valueField, text);
    return _choiceOf(text)?.value ?? text;
  }

  /// The single value of [valueChoices] typed as [text]: an exact match (any
  /// case), otherwise the only one that starts with it, in either layout.
  /// `null` if there is none or more than one.
  EnumValue? _choiceOf(String text) {
    final choices = valueChoices;
    EnumValue? find(String typed) {
      final low = searchFold(typed);
      final exact = choices.where((e) => searchFold(e.value) == low);
      if (exact.isNotEmpty) return exact.first;
      final starts = [
        for (final e in choices)
          if (searchFold(e.value).startsWith(low)) e,
      ];
      return starts.length == 1 ? starts.single : null;
    }

    final latin = fromLatinLayout(text);
    return find(text) ?? (latin == null ? null : find(latin));
  }

  static final _lettersThenDigits = RegExp(r'(?<=\p{L})(?=\d)', unicode: true);

  static bool _isNumber(String word) =>
      RegExp(r'^\d+([.,]\d+)?$').hasMatch(word);

  /// The closed-set values ([valueChoices]) whose code starts with the last
  /// word of [text] (in either layout), for the hint beside the editor while a
  /// code is typed. Empty if the value is not a closed set or the word has no
  /// letters.
  List<EnumValue> matching(String text) {
    if (!closed) return const [];
    final words = text.split(RegExp(r'[\s/;]+')).where((w) => w.isNotEmpty);
    if (words.isEmpty) return const [];
    final letters = words.last.replaceAll(RegExp(r'[\d.,+]'), '');
    if (letters.isEmpty) return const [];
    final word = searchFold(fromLatinLayout(letters) ?? letters);
    return [
      for (final e in valueChoices)
        if (searchFold(e.value).startsWith(word)) e,
    ];
  }

  /// Whether the cell [row] × [col] shows its value in bold: a row of the
  /// cell has `true` in the field [MatrixShape.emphasis].
  bool emphasized(String row, String col) {
    final field = shape.emphasis;
    if (field == null) return false;
    return cellOf(row, col).any((r) => r[field] == true);
  }

  /// The tone of cell [row] × [col]: that of the first value of the cell that
  /// has one ([MatrixShape.valueTones]); `null` if none does.
  ValueTone? toneOf(String row, String col) {
    for (final r in cellOf(row, col)) {
      if (shape.valueTones[r[shape.value]?.toString()] case final tone?) {
        return tone;
      }
    }
    return null;
  }

  /// [text] as the wire value of [f]: a number, a value of an enumeration
  /// (by its value or the start of its label), else the text.
  static Object? readTyped(FieldMeta f, String text) {
    if (f.kind.isNumeric) {
      try {
        return Fmt.normalizeNumberInput(text, f.kind);
      } on FormatException {
        throw FormatException('«${f.label}»: потрібне число, а не «$text»');
      }
    }
    if (f.kind == FieldKind.enum_) {
      Object? find(String typed) {
        final low = searchFold(typed);
        final exact = f.enumValues.where(
          (e) => searchFold(e.value) == low || searchFold(e.label) == low,
        );
        if (exact.isNotEmpty) return exact.first.value;
        final starts = [
          for (final e in f.enumValues)
            if (searchFold(e.label).startsWith(low)) e,
        ];
        return starts.length == 1 ? starts.single.value : null;
      }

      // A code typed in the Latin layout («ny» for «ТН»).
      final latin = fromLatinLayout(text);
      if (find(text) ?? (latin == null ? null : find(latin)) case final v?) {
        return v;
      }
      final low = searchFold(text);
      final starts = [
        for (final e in f.enumValues)
          if (searchFold(e.label).startsWith(low)) e,
      ];
      throw FormatException(
        starts.isEmpty
            ? '«${f.label}»: немає значення «$text»'
            : '«${f.label}»: уточніть — ${starts.map((e) => e.label).join(', ')}',
      );
    }
    return text;
  }

  /// The rows of the table without those of the matrix rows [keys] (values of
  /// `rowsBy`), so every cell of those rows is removed.
  List<DocRow> withoutRows(Set<String> keys) => [
    for (final r in rows)
      if (!keys.contains(r[shape.rowsBy]?.toString())) r,
  ];

  /// The rows of the table with cell [row] × [col] holding [entries] (the value
  /// and details of each row of the cell). The rows of the cell keep their
  /// place and their other fields (each entry overwrites the row of the cell it
  /// replaces), new ones go to the end, and empty [entries] clears the cell.
  List<DocRow> withCell(MatrixKey row, String col, List<JsonMap> entries) {
    final old = indexesOf(row.value, col);
    final typed = {for (final f in typedFields) f.name};
    DocRow rowOf(int i) => {
      if (i < old.length)
        for (final e in rows[old[i]].entries)
          if (!typed.contains(e.key)) e.key: e.value,
      shape.rowsBy: row.value,
      rowField.reprKey: row.label,
      shape.colsBy: col,
      ...entries[i],
    };
    final out = <DocRow>[];
    for (var i = 0; i < rows.length; i++) {
      final at = old.indexOf(i);
      if (at < 0) {
        out.add(rows[i]);
      } else if (at < entries.length) {
        out.add(rowOf(at));
      }
    }
    for (var i = old.length; i < entries.length; i++) {
      out.add(rowOf(i));
    }
    return out;
  }
}
