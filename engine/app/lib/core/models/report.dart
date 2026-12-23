import 'dart:convert';

import '../json.dart';
import 'meta.dart';
import 'server_enums.g.dart';
import 'server_notice.dart';

// The column measure and the cell style are generated from the server enums.
export 'server_enums.g.dart' show ReportCellStyle, ReportColumnMeasure;

/// Navigation target of a drill-down or diagnostic link.
sealed class DrillTarget {
  const DrillTarget();

  /// Returns `null` for unknown kinds so that newer servers degrade to
  /// non-clickable cells instead of failing the whole report.
  static DrillTarget? fromJson(Object? value) {
    if (value is! Map) return null;
    final json = asJsonMap(value, 'drill');
    final r = JsonReader(json);
    switch (DiagnosticLinkKind.parse(r.optString('kind'))) {
      case DiagnosticLinkKind.report:
        final code = r.optString('code');
        if (code == null) return null;
        return ReportDrill(code: code, params: deepCopyMap(r.mapOr('params')));
      case DiagnosticLinkKind.document:
        final id = r.optString('id');
        if (id == null) return null;
        return DocumentDrill(id: id);
      case DiagnosticLinkKind.catalog:
        final type = r.optString('type');
        final id = r.optString('id');
        if (type == null || id == null) return null;
        return CatalogDrill(type: type, id: id);
      case DiagnosticLinkKind.policy:
        final option = r.optString('option');
        if (option == null) return null;
        return PolicyDrill(option: option);
      case null:
        return null;
    }
  }

  JsonMap toJson();
}

class ReportDrill extends DrillTarget {
  const ReportDrill({required this.code, this.params = const {}});

  final String code;
  final JsonMap params;

  @override
  JsonMap toJson() => {
    'kind': DiagnosticLinkKind.report.wire,
    'code': code,
    'params': params,
  };
}

class DocumentDrill extends DrillTarget {
  const DocumentDrill({required this.id});

  final String id;

  @override
  JsonMap toJson() => {'kind': DiagnosticLinkKind.document.wire, 'id': id};
}

class CatalogDrill extends DrillTarget {
  const CatalogDrill({required this.type, required this.id});

  final String type;
  final String id;

  @override
  JsonMap toJson() => {
    'kind': DiagnosticLinkKind.catalog.wire,
    'type': type,
    'id': id,
  };
}

/// An option of the accounting policy (`{kind: POLICY, option}`): a step of
/// the closing that needs a method chosen points at it.
class PolicyDrill extends DrillTarget {
  const PolicyDrill({required this.option});

  /// The path of the option the server names it by
  /// (`closing.doubtfulDebts.method`; `PolicyOptionMeta.key`).
  final String option;

  @override
  JsonMap toJson() => {
    'kind': DiagnosticLinkKind.policy.wire,
    'option': option,
  };
}

class ReportColumn {
  const ReportColumn({
    required this.key,
    required this.label,
    this.type = FieldKind.string,
    this.group,
    this.hint,
    this.measure = ReportColumnMeasure.flow,
    this.currencyOf,
  });

  factory ReportColumn.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final key = r.requireString('key');
    return ReportColumn(
      key: key,
      label: r.stringOr('label', key),
      // The column type is the code of a field kind; the server keeps it
      // lower case (`amount`) here, so it is read in either case.
      type: fieldKindOf(r.optString('type')?.toUpperCase()),
      group: _nonEmpty(r.optString('group')),
      hint: _nonEmpty(r.optString('hint')),
      measure: reportColumnMeasureOf(r.optString('measure')),
      currencyOf: _nonEmpty(r.optString('currencyOf')),
    );
  }

  final String key;
  final String label;
  final FieldKind type;

  /// Group header drawn above adjacent columns with the same group («З кредиту
  /// рахунку 30 в дебет рахунків»); `null` if there is no group.
  final String? group;

  /// The full column description (e.g. the name of the corresponding account),
  /// shown as a tooltip on the label; `null` if there is none.
  final String? hint;

  /// A flow (turnovers) or a state (a balance, a remainder). The server fills a
  /// state in every row that has it, writing zero as `0.00`.
  final ReportColumnMeasure measure;

  /// For an amount in a currency: the key of the column with its currency code.
  /// The server already places the amount after that column and leaves it blank
  /// in hryvnia rows.
  final String? currencyOf;

  static String? _nonEmpty(String? s) => s == null || s.isEmpty ? null : s;
}

/// [ReportColumnMeasure.parse] (`ReportColumn.measure`) with the
/// fallback of the client: an unknown measure is [ReportColumnMeasure.flow].
ReportColumnMeasure reportColumnMeasureOf(String? wire) =>
    ReportColumnMeasure.parse(wire) ?? ReportColumnMeasure.flow;

/// Conditional formatting of a row or a cell (`ReportRow.format`,
/// `cellFormats`). The client picks the colours for the theme; print and XLSX
/// use their own table.
extension ReportCellStyleLabel on ReportCellStyle {
  /// Ukrainian name in the format editor.
  String get label => switch (this) {
    ReportCellStyle.negative => 'Від\'ємне (червоний текст)',
    ReportCellStyle.bold => 'Жирний',
    ReportCellStyle.highlight => 'Виділення (тло)',
    ReportCellStyle.muted => 'Приглушений',
    ReportCellStyle.good => 'Добре (зелений)',
    ReportCellStyle.warning => 'Увага (помаранчевий)',
  };

  /// The style's position in the list of the format editor (the client's order,
  /// not the server's: «Від'ємне» first).
  int get editorRank => switch (this) {
    ReportCellStyle.negative => 0,
    ReportCellStyle.bold => 1,
    ReportCellStyle.highlight => 2,
    ReportCellStyle.muted => 3,
    ReportCellStyle.good => 4,
    ReportCellStyle.warning => 5,
  };
}

class ReportRow {
  const ReportRow({
    this.level = 0,
    this.cells = const {},
    this.style = ReportRowStyle.normal,
    this.drill = const {},
    this.drillUnmarked = const {},
    this.children = const [],
    this.format,
    this.cellFormats = const {},
  });

  factory ReportRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final drill = <String, DrillTarget>{};
    for (final e in r.mapOr('drill').entries) {
      final t = DrillTarget.fromJson(e.value);
      // A report cell leads to a report, a document or a catalog item; an
      // option of the policy is a link of a diagnostic only.
      if (t != null && t is! PolicyDrill) drill[e.key] = t;
    }
    final cellFormats = <String, ReportCellStyle>{};
    for (final e in r.mapOr('cellFormats').entries) {
      final s = ReportCellStyle.parse(e.value);
      if (s != null) cellFormats[e.key] = s;
    }
    return ReportRow(
      format: ReportCellStyle.parse(json['format']),
      cellFormats: cellFormats,
      level: r.intOr('level', 0),
      cells: r.mapOr('cells'),
      style:
          ReportRowStyle.parse(r.optString('style')) ?? ReportRowStyle.normal,
      drill: drill,
      drillUnmarked: _unmarked(
        r.list('drillUnmarked'),
        drill,
        r.mapOr('cells'),
      ),
      children: [for (final c in r.mapList('children')) ReportRow.fromJson(c)],
    );
  }

  /// The keys of [listed] that have a drill and whose row still shows a link to
  /// the same target: an underlined cell with a value that leads where they
  /// lead. Without one (the main cell is blank, or the server is older or
  /// newer), the cells are drawn as links again, so a row is never clickable
  /// with nothing underlined.
  static Set<String> _unmarked(
    List<Object?> listed,
    Map<String, DrillTarget> drill,
    JsonMap cells,
  ) {
    final keys = {
      for (final k in listed)
        if (k is String && drill.containsKey(k)) k,
    };
    if (keys.isEmpty) return const {};
    String place(DrillTarget t) => jsonEncode(t.toJson());
    final shown = {
      for (final e in drill.entries)
        if (!keys.contains(e.key) && cells[e.key] != null && cells[e.key] != '')
          place(e.value),
    };
    return {
      for (final k in keys)
        if (shown.contains(place(drill[k]!))) k,
    };
  }

  final int level;
  final JsonMap cells;
  final ReportRowStyle style;
  final Map<String, DrillTarget> drill;

  /// Cells of [drill] that click through like the main cell of the row (its
  /// document, its number) but are not drawn as links, so a row reads as one
  /// link, not as a row of underlined numbers.
  final Set<String> drillUnmarked;
  final List<ReportRow> children;

  /// Whether the cell [key] drills down and is drawn as a link (underlined, in
  /// the primary colour): every drill cell except the [drillUnmarked] ones.
  bool marksDrill(String key) =>
      drill.containsKey(key) && !drillUnmarked.contains(key);

  /// The formatting of the whole row; `null` if there is none.
  final ReportCellStyle? format;

  /// Formatting of single cells by column key (it wins over [format]).
  final Map<String, ReportCellStyle> cellFormats;

  /// The style of the cell [key]: its own or the row's.
  ReportCellStyle? styleOf(String key) => cellFormats[key] ?? format;

  bool get hasChildren => children.isNotEmpty;
}

class ReportResult {
  const ReportResult({
    required this.title,
    this.subtitle = '',
    this.columns = const [],
    this.rows = const [],
    this.totals = const {},
    this.notices = const [],
  });

  factory ReportResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ReportResult(
      title: r.stringOr('title', ''),
      subtitle: r.stringOr('subtitle', ''),
      columns: [for (final c in r.mapList('columns')) ReportColumn.fromJson(c)],
      rows: [for (final c in r.mapList('rows')) ReportRow.fromJson(c)],
      totals: r.mapOr('totals'),
      // Notices of a catalogue (`{field, message, code, cause, fix}`).
      notices: r.notices('notices'),
    );
  }

  final String title;
  final String subtitle;
  final List<ReportColumn> columns;
  final List<ReportRow> rows;
  final JsonMap totals;

  /// Notices over the table (`ServerNotices`): rows cut off, a preview,
  /// off-balance accounts left out of the totals.
  final List<ServerNotice> notices;

  /// Whether the totals row («Разом») has something to show: a total for at
  /// least one column. Totals under other keys are summary values for the API
  /// (the receivables and payables of «Стан розрахунків», shown for both
  /// sides), and a row with only those would be an empty «Разом».
  bool get hasColumnTotals => columns.any((c) => totals[c.key] != null);
}
