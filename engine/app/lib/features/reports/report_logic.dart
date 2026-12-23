import '../../core/format/decimal.dart';
import '../../core/format/period.dart';
import '../../core/format/file_format.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/ui/dense_table/dense_table.dart' show layoutColumns;
import '../../core/ui/grid_sort.dart';
import '../../core/ui/table_selection/table_selection.dart'
    show CopyKind, copyCellText;
import '../../core/format/formatters.dart' show Fmt;

/// The «Звіти» group that lists the reports of [module]: the `reportGroup` the
/// module declares in `system.info.get` ([ModuleInfo.reportGroup]; the closing
/// and the financial statements share «Закриття і фінзвітність», and the report
/// builder lists its reports with the core ones). A module the server does not
/// list goes under «Інші», so a code is never shown.
String reportGroupOf(String module, List<ModuleInfo> modules) =>
    modules.where((m) => m.code == module).firstOrNull?.reportGroup ?? 'Інші';

/// Reports kept for a calendar year: «Головна книга» is opened for the
/// year of the working period (наказ Мінфіну № 356, п. 12),
/// not for its month.
const yearlyReports = {'general_ledger'};

/// Default parameter values: organization and dates come from the session
/// (working period; the whole year for [yearlyReports]), the rest from
/// `FieldMeta.default`.
JsonMap defaultReportParams(
  ReportMeta meta, {
  String? org,
  String? orgName,
  required Period period,
}) {
  final yearly = yearlyReports.contains(meta.code);
  final params = <String, Object?>{};
  for (final p in meta.params) {
    // Session values go only into parameters that can hold them: a module
    // may name a choice «period» (quarter, half-year…).
    bool holds(FieldKind kind) => p.kind == kind || p.kind == FieldKind.string;
    final ref = holds(FieldKind.ref);
    final date = holds(FieldKind.date);
    final month = holds(FieldKind.period);
    final number = holds(FieldKind.int_);
    // A switch over the name of the parameter.
    final value = switch (p.name) {
      'org' when ref => org,
      'from' when date => yearly ? '${period.year}-01-01' : period.fromIso,
      'to' when date && yearly => '${period.year}-12-31',
      'to' || 'date' when date => period.toIso,
      'period' when month => period.toString(),
      'year' when number => period.year,
      _ => p.defaultValue,
    };
    if (value != null) params[p.name] = value;
    // Representation for the organization reference (shown in the form).
    if (p.name == 'org' && value != null && orgName != null) {
      params[p.reprKey] = orgName;
    }
  }
  // Every report is made for the session's organization; a module report whose
  // metadata does not declare `org` still receives it (the parameter is not
  // shown in its form).
  if (org != null && !meta.params.any((p) => p.name == 'org')) {
    params['org'] = org;
  }
  return params;
}

/// Converts a query-string value to the wire type of [meta].
Object? coerceParam(FieldMeta? meta, String raw) {
  switch (meta?.kind) {
    case FieldKind.int_:
      return int.tryParse(raw) ?? raw;
    case FieldKind.bool_:
      return raw == 'true' || raw == '1';
    case null ||
        FieldKind.string ||
        FieldKind.text ||
        FieldKind.decimal ||
        FieldKind.amount ||
        FieldKind.qty ||
        FieldKind.price ||
        FieldKind.rate ||
        FieldKind.date ||
        FieldKind.period ||
        FieldKind.enum_ ||
        FieldKind.ref ||
        FieldKind.account ||
        FieldKind.composite ||
        FieldKind.analytics ||
        FieldKind.costAddress ||
        FieldKind.analyticsSplit:
      return raw;
  }
}

/// Builds the initial parameters of a report opened by URL.
JsonMap initialReportParams(
  ReportMeta meta, {
  String? org,
  String? orgName,
  required Period period,
  Map<String, String> query = const {},
}) {
  final params = defaultReportParams(
    meta,
    org: org,
    orgName: orgName,
    period: period,
  );
  final byName = {for (final p in meta.params) p.name: p};
  for (final e in query.entries) {
    if (e.key == 'run') continue;
    params[e.key] = coerceParam(byName[e.key], e.value);
  }
  return params;
}

/// Parameters for a drill-down into another report: the base parameters of
/// the current report (organization, dates) overridden by the drill's own.
JsonMap drillParams(JsonMap current, ReportDrill drill) {
  const inherited = {'org', 'from', 'to', 'date', 'period', 'year'};
  final out = <String, Object?>{
    for (final e in current.entries)
      if (inherited.contains(e.key)) e.key: e.value,
  };
  // An inherited reference carries its name along (so the organization is not
  // shown as its id), unless the drill-down replaces the value itself.
  for (final k in inherited) {
    final repr = current['$k\$'];
    if (repr == null || !current.containsKey(k)) continue;
    final next = drill.params[k];
    if (next == null || next.toString() == current[k].toString()) {
      out['$k\$'] = repr;
    }
  }
  return {...out, ...drill.params};
}

/// Flat list entry of the visible hierarchical rows.
class VisibleRow {
  const VisibleRow(this.row, this.path, this.depth);

  final ReportRow row;

  /// Index path from the root, e.g. `0/2/1`; identifies a row for the expand
  /// state.
  final String path;
  final int depth;
}

/// Flattens [rows], skipping the children of collapsed paths. With [sort], the
/// rows of each level are ordered by [sortRowIndexes] (by each sort key whose
/// column the report has, in turn). Paths remain index paths in the server's
/// tree, so expand state and cell keys do not depend on the order.
List<VisibleRow> visibleRows(
  List<ReportRow> rows,
  Set<String> collapsed, {
  GridSort? sort,
  List<ReportColumn> columns = const [],
}) {
  final keys = [
    if (sort != null)
      for (final k in sort.keys)
        if (columns.where((c) => c.key == k.key).firstOrNull case final c?)
          (c, k.ascending),
  ];
  final out = <VisibleRow>[];
  void walk(List<ReportRow> list, String prefix, int depth) {
    final order = keys.isEmpty
        ? [for (var i = 0; i < list.length; i++) i]
        : sortRowIndexesBy(list, keys);
    for (final i in order) {
      final path = prefix.isEmpty ? '$i' : '$prefix/$i';
      final row = list[i];
      out.add(VisibleRow(row, path, depth));
      if (row.hasChildren && !collapsed.contains(path)) {
        walk(row.children, path, depth + 1);
      }
    }
  }

  walk(rows, '', 0);
  return out;
}

/// The index paths of all rows of [result] (collapsed or not) in on-screen
/// order, sorted by [sort]. `print.reportXlsx` follows it (`rowOrder`), so the
/// workbook has the same order as the CSV and the print. `null` if the screen
/// keeps the server's order (no key of [sort] is a column of the report).
List<String>? screenRowOrder(ReportResult result, GridSort? sort) {
  final columns = result.columns;
  final sorts =
      sort != null && sort.keys.any((k) => columns.any((c) => c.key == k.key));
  if (!sorts) return null;
  return [
    for (final v in visibleRows(
      result.rows,
      const {},
      sort: sort,
      columns: columns,
    ))
      v.path,
  ];
}

/// Order of the rows of one level sorted by [column] ([sortRowIndexesBy]
/// with one key).
List<int> sortRowIndexes(
  List<ReportRow> rows,
  ReportColumn column, {
  bool ascending = true,
}) => sortRowIndexesBy(rows, [(column, ascending)]);

/// Order of the rows of one level sorted by [keys] in turn: rows equal by
/// the first column are ordered by the second, and so on. Rows styled
/// [ReportRowStyle.total] («Разом», «Сальдо на початок / кінець») are anchors:
/// they keep their positions, only the rows between two anchors are
/// reordered. The sort is stable; empty values go last in both
/// directions.
List<int> sortRowIndexesBy(
  List<ReportRow> rows,
  List<(ReportColumn column, bool ascending)> keys,
) {
  final out = <int>[];
  var segment = <int>[];
  void flush() {
    final seg = segment;
    final order = sortedOrderBy(seg.length, [
      for (final (column, ascending) in keys)
        ((k) => sortValueOf(column, rows[seg[k]].cells[column.key]), ascending),
    ]);
    out.addAll([for (final k in order) seg[k]]);
    segment = [];
  }

  for (var i = 0; i < rows.length; i++) {
    if (rows[i].style == ReportRowStyle.total) {
      flush();
      out.add(i);
    } else {
      segment.add(i);
    }
  }
  flush();
  return out;
}

/// Whether a formed report has a hierarchy (a row with nested rows), so that
/// «Розгорнути все / Згорнути все» have something to act on; the buttons are
/// shown only then.
bool hasExpandableRows(List<ReportRow> rows) => rows.any((r) => r.hasChildren);

/// Sort key of a report cell for [sortedOrder]: a [Decimal] for numbers
/// (amounts arrive as strings `"20000.00"`), otherwise the text (dates are ISO
/// strings and sort as text; text compares in Ukrainian alphabetical order,
/// [compareUk]); `null` for an empty cell.
Object? sortValueOf(ReportColumn column, Object? value) {
  if (value == null) return null;
  final text = value.toString().trim();
  if (text.isEmpty) return null;
  if (column.type.isNumeric || value is num) {
    final d = Decimal.tryParse(text);
    if (d != null) return d;
  }
  return text;
}

/// Paths of all rows that have children (for "collapse all").
Set<String> expandablePaths(List<ReportRow> rows) {
  final out = <String>{};
  void walk(List<ReportRow> list, String prefix) {
    for (var i = 0; i < list.length; i++) {
      final path = prefix.isEmpty ? '$i' : '$prefix/$i';
      if (list[i].hasChildren) {
        out.add(path);
        walk(list[i].children, path);
      }
    }
  }

  walk(rows, '');
  return out;
}

/// Display depth: the server's `level` wins, nesting depth is the fallback.
int rowLevel(VisibleRow v) => v.row.level > v.depth ? v.row.level : v.depth;

String _csvField(String value) {
  if (value.contains(';') ||
      value.contains('"') ||
      value.contains('\n') ||
      value.contains('\r')) {
    return '"${value.replaceAll('"', '""')}"';
  }
  return value;
}

/// A report cell's number or date for a spreadsheet: plain digits with a
/// decimal comma, «дд.мм.рррр», which spreadsheets in uk_UA parse as numbers
/// and dates ([copyCellText], the client's single rule). `null` for any other
/// kind of value.
String? _spreadsheetValue(ReportColumn col, Object? value) {
  if (value == null) return '';
  if (col.type.isNumeric) {
    return copyCellText(value.toString(), kind: CopyKind.number);
  }
  if (col.type == FieldKind.date) {
    return copyCellText(value.toString(), kind: CopyKind.date);
  }
  return null;
}

String _csvValue(ReportColumn col, Object? value) =>
    _spreadsheetValue(col, value) ?? csvText(value.toString());

/// [text] made safe from being read as a formula by a spreadsheet: a leading
/// `=`, `+`, `-`, `@`, tab or CR gets `'` before it (a counterparty named
/// `=HYPERLINK(…)` stays a name). A report's numbers and dates do not pass
/// through here: «-1500,00» stays a number.
String csvText(String text) =>
    text.startsWith(RegExp('[=+\\-@\t\r]')) ? "'$text" : text;

/// The text copied from a report cell (Ctrl+C): numbers and dates as the CSV
/// writes them, other values as the table shows them (an account, a reference
/// by its name).
String reportCellCopy(ReportColumn col, Object? value) =>
    _spreadsheetValue(col, value) ?? Fmt.byKind(col.type, value!);

/// Header text of [column] in a one-line export: «група / мітка» for a
/// column under a group header.
String flatColumnLabel(ReportColumn column) =>
    column.group == null ? column.label : '${column.group} / ${column.label}';

/// CSV export (semicolon separated, CRLF): title lines, header (grouped
/// columns as «група / мітка»), every row (collapsed or not; the first
/// column indented by level; in the on-screen [sort] order) and totals.
String reportToCsv(ReportResult result, {GridSort? sort}) {
  final lines = <String>[];
  if (result.title.isNotEmpty) lines.add(_csvField(csvText(result.title)));
  if (result.subtitle.isNotEmpty) {
    lines.add(_csvField(csvText(result.subtitle)));
  }
  final cols = result.columns;
  lines.add(cols.map((c) => _csvField(csvText(flatColumnLabel(c)))).join(';'));
  for (final v in visibleRows(
    result.rows,
    const {},
    sort: sort,
    columns: cols,
  )) {
    final cells = <String>[];
    for (var i = 0; i < cols.length; i++) {
      var text = _csvValue(cols[i], v.row.cells[cols[i].key]);
      if (i == 0) text = '${'  ' * rowLevel(v)}$text';
      cells.add(_csvField(text));
    }
    lines.add(cells.join(';'));
  }
  if (result.hasColumnTotals) {
    final cells = <String>[];
    for (var i = 0; i < cols.length; i++) {
      final v = result.totals[cols[i].key];
      cells.add(
        _csvField(v == null ? (i == 0 ? 'Разом' : '') : _csvValue(cols[i], v)),
      );
    }
    lines.add(cells.join(';'));
  }
  return '${lines.join('\r\n')}\r\n';
}

/// File name for an export: `trial_balance_2026-03-31.csv`.
String csvFileName(String code, JsonMap params) {
  final suffix = params['to'] ?? params['date'] ?? params['period'] ?? '';
  final safe = '$code${suffix.toString().isEmpty ? '' : '_$suffix'}'.replaceAll(
    RegExp(r'[^\w\-.]'),
    '_',
  );
  return FileFormat.csv.fileName(safe);
}

/// Run of adjacent columns under one group header:
/// columns `[start, start + count)`; [group] is `null` for a column
/// without a group (its label spans both header tiers).
class ColumnSpan {
  const ColumnSpan(this.start, this.count, this.group);

  final int start;
  final int count;
  final String? group;

  @override
  bool operator ==(Object other) =>
      other is ColumnSpan &&
      other.start == start &&
      other.count == count &&
      other.group == group;

  @override
  int get hashCode => Object.hash(start, count, group);

  @override
  String toString() => 'ColumnSpan($start, $count, $group)';
}

/// Header spans of [columns]: adjacent columns with the same non-null `group`
/// are merged; each column without a group gets a separate span. Empty when no
/// column has a group (one-tier header).
List<ColumnSpan> columnSpans(List<ReportColumn> columns) {
  if (!columns.any((c) => c.group != null)) return const [];
  final out = <ColumnSpan>[];
  var i = 0;
  while (i < columns.length) {
    final g = columns[i].group;
    var j = i + 1;
    if (g != null) {
      while (j < columns.length && columns[j].group == g) {
        j++;
      }
    }
    out.add(ColumnSpan(i, j - i, g));
    i = j;
  }
  return out;
}

/// Report column widths, by the rule shared by all grids ([layoutColumns]):
/// fixed columns keep their width, flexible ones share the remainder by `flex`,
/// and a flexible column whose share is below its `minWidth` gets that minimum
/// while the rest is shared again.
List<double> layoutReportColumns(
  List<({double? width, int flex, double minWidth})> cols,
  double available,
) => layoutColumns(cols, available);

/// Adjusts the [widths] of a report wider than its [place], whose first column
/// is frozen and whose last [key] columns stay at the right edge
/// (`keyColumnsOf`), so that only whole columns fit between them. Otherwise the
/// key columns would cover part of the column next to them, showing «Відкла…»
/// for «Відкладено» with its numbers hidden («Залишки відпусток» at 1300 px).
/// The leftover room goes to the columns that stretch ([cols] without a width)
/// among the shown ones (the first one too unless [firstKeeps], on a phone), or
/// to all the shown ones if none stretches. The columns that do not fit are
/// reached by scrolling, also whole.
List<double> snapToKeyColumns(
  List<({double? width, int flex, double minWidth})> cols,
  List<double> widths, {
  required int key,
  required double place,
  bool firstKeeps = false,
}) {
  if (key <= 0 || widths.length <= key + 1) return widths;
  final last = widths.length - key;
  final keyWidth = widths.skip(last).fold<double>(0, (a, b) => a + b);
  var spare = place - widths.first - keyWidth;
  var shown = 1;
  while (shown < last && widths[shown] <= spare) {
    spare -= widths[shown];
    shown++;
  }
  // Everything fits, or not one column of the middle does.
  if (shown == last || shown == 1 || spare <= 0) return widths;
  var takers = [
    for (var i = firstKeeps ? 1 : 0; i < shown; i++)
      if (cols[i].width == null) i,
  ];
  if (takers.isEmpty) takers = [for (var i = 1; i < shown; i++) i];
  return [
    for (var i = 0; i < widths.length; i++)
      takers.contains(i) ? widths[i] + spare / takers.length : widths[i],
  ];
}
