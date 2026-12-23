import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';

/// Reporting framework of the statements (НП(С)БО 25 додатки 1, 2; НП(С)БО 1).
String frameworkLabel(StatementsFramework? framework) => switch (framework) {
  StatementsFramework.micro =>
    'мікропідприємство: ф. № 1-мс, 2-мс (НП(С)БО 25, додаток 2)',
  StatementsFramework.small =>
    'мале підприємство: ф. № 1-м, 2-м (НП(С)БО 25, додаток 1)',
  StatementsFramework.full => 'повний склад: ф. № 1–5 (НП(С)БО 1)',
  null => '—',
};

/// Category of an enterprise (Закон № 996-XIV, ст. 2 ч. 2).
extension StatementsCategoryLabel on StatementsCategory {
  String get label => switch (this) {
    StatementsCategory.micro => 'Мікропідприємство',
    StatementsCategory.small => 'Мале підприємство',
    StatementsCategory.medium => 'Середнє підприємство',
    StatementsCategory.large => 'Велике підприємство',
  };
}

String categoryLabel(StatementsCategory? category) => category?.label ?? '—';

/// The reporting period ends of [year]: interim statements for the quarters are
/// cumulative from the beginning of the year, and the annual ones are made on
/// 31 December (Закон № 996-XIV, ст. 13).
List<({String to, String label})> statementPeriodEnds(int year) => [
  (to: '$year-03-31', label: 'I квартал $year'),
  (to: '$year-06-30', label: 'Півріччя $year'),
  (to: '$year-09-30', label: '9 місяців $year'),
  (to: '$year-12-31', label: '$year рік'),
];

/// The reporting period the screen opens on for the working month: the last
/// quarter end not later than the end of the month; in January and February,
/// the previous year (the annual statements are made then).
String defaultStatementsEnd(Period working) {
  final q = working.month ~/ 3;
  if (q == 0) return '${working.year - 1}-12-31';
  return statementPeriodEnds(working.year)[q - 1].to;
}

/// Label of the period ending [to] (`2026-09-30` → «9 місяців 2026»).
String statementPeriodLabel(String to) {
  final year = int.tryParse(to.length >= 4 ? to.substring(0, 4) : '');
  if (year == null) return to;
  return statementPeriodEnds(year)
          .where((p) => p.to == to)
          .firstOrNull
          ?.label ??
      to;
}

/// A column of a form (`begin` / `end` of the balance sheet, `current` /
/// `previous` of the income statement).
class StatementColumn {
  const StatementColumn({required this.key, required this.label, this.source});

  factory StatementColumn.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return StatementColumn(
      key: r.requireString('key'),
      label: r.stringOr('label', r.requireString('key')),
      source: r.optString('source'),
    );
  }

  final String key;
  final String label;

  /// Where the values come from (`ledger`, `comparatives`, …).
  final String? source;
}

/// A line of a form: its exact values (грн) and the presented ones (in the
/// unit of the form) by column.
class StatementLine {
  const StatementLine({
    required this.code,
    required this.label,
    this.level = 0,
    this.bracket = false,
    this.exact,
    this.presented = const {},
  });

  factory StatementLine.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final exact = r.optMap('exact');
    return StatementLine(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', ''),
      level: r.intOr('level', 0),
      bracket: r.boolOr('bracket', false),
      exact: exact == null
          ? null
          : {for (final e in exact.entries) e.key: '${e.value ?? ''}'},
      presented: {
        for (final e in r.mapOr('presented').entries) e.key: '${e.value ?? ''}',
      },
    );
  }

  final String code;
  final String label;
  final int level;

  /// The value is shown in brackets (a deduction or a loss).
  final bool bracket;

  /// `null` for headings and lines without a value.
  final Map<String, String>? exact;
  final Map<String, String> presented;

  bool get hasValue => exact != null && code.isNotEmpty;
}

/// One form of the package (`statements.package.get` → `forms[]`).
class StatementForm {
  const StatementForm({
    required this.form,
    required this.edition,
    required this.title,
    this.kind,
    this.unit = '',
    this.columns = const [],
    this.lines = const [],
    this.diagnostics = const [],
  });

  factory StatementForm.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return StatementForm(
      form: r.requireString('form'),
      edition: r.stringOr('edition', ''),
      title: r.stringOr('title', r.requireString('form')),
      kind: StatementsFormKind.parse(r.optString('kind')),
      unit: r.stringOr('unit', ''),
      columns: [
        for (final c in r.mapList('columns')) StatementColumn.fromJson(c),
      ],
      lines: [for (final l in r.mapList('lines')) StatementLine.fromJson(l)],
      diagnostics: [
        for (final d in r.mapList('diagnostics')) Diagnostic.fromJson(d),
      ],
    );
  }

  /// Code of the form: `1-м`, `2-м`, `1`…`5`.
  final String form;
  final String edition;
  final String title;

  /// `null` for a kind this client does not know.
  final StatementsFormKind? kind;
  final String unit;
  final List<StatementColumn> columns;
  final List<StatementLine> lines;
  final List<Diagnostic> diagnostics;

  bool get isBalance => kind == StatementsFormKind.balance;

  /// Comparatives are entered for the balance sheet, the income statement
  /// and the cash flow statement (lines by columns).
  bool get acceptsComparatives => switch (kind) {
    StatementsFormKind.balance ||
    StatementsFormKind.income ||
    StatementsFormKind.cashFlow ||
    StatementsFormKind.cashFlowIndirect => true,
    StatementsFormKind.equity || StatementsFormKind.notes || null => false,
  };

  /// The comparative column: «на початок звітного року» of the balance
  /// sheet, «за аналогічний період попереднього року» of the other forms
  /// (НП(С)БО 1 розд. II; Закон № 996-XIV ст. 13).
  String get comparativeColumn => isBalance ? 'begin' : 'previous';

  /// Column with the values of the reporting period.
  String get currentColumn => isBalance ? 'end' : 'current';

  List<StatementLine> get valueLines => [
    for (final l in lines)
      if (l.hasValue) l,
  ];

  String get display => 'Форма № $form «$title»';
}

/// A control relation between the forms.
class CrossControl {
  const CrossControl({
    required this.id,
    required this.label,
    required this.ok,
    this.severity = StatementsControlSeverity.error,
    this.message = '',
  });

  factory CrossControl.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CrossControl(
      id: r.stringOr('id', ''),
      label: r.stringOr('label', ''),
      ok: r.boolOr('ok', false),
      severity:
          StatementsControlSeverity.parse(r.optString('severity')) ??
          StatementsControlSeverity.error,
      message: r.stringOr('message', ''),
    );
  }

  final String id;
  final String label;
  final bool ok;
  final StatementsControlSeverity severity;
  final String message;
}

/// The snapshot of the period, if approved (`statements.package.get` →
/// `snapshot`).
class StatementSnapshot {
  const StatementSnapshot({
    required this.id,
    required this.status,
    this.createdAt,
    this.reason = '',
  });

  factory StatementSnapshot.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return StatementSnapshot(
      id: r.requireString('id'),
      status:
          StatementsRunState.parse(r.optString('status')) ??
          StatementsRunState.approved,
      createdAt: r.optString('createdAt'),
      reason: r.stringOr('reason', ''),
    );
  }

  final String id;
  final StatementsRunState status;
  final String? createdAt;
  final String reason;
}

/// `statements.package.get {org, to}`.
class StatementsPackage {
  const StatementsPackage({
    required this.to,
    this.from,
    this.framework,
    this.forms = const [],
    this.controls = const [],
    this.diagnostics = const [],
    this.approvable = false,
    this.blocking = const [],
    this.snapshot,
  });

  factory StatementsPackage.fromJson(JsonMap json, {required String to}) {
    final r = JsonReader(json);
    final period = r.mapOr('period');
    final snapshot = r.optMap('snapshot');
    return StatementsPackage(
      to: period['to']?.toString() ?? to,
      from: period['from']?.toString(),
      framework: StatementsFramework.parse(r.optString('framework')),
      forms: [for (final f in r.mapList('forms')) StatementForm.fromJson(f)],
      controls: [
        for (final c in r.mapList('controls')) CrossControl.fromJson(c),
      ],
      diagnostics: [
        for (final d in r.mapList('diagnostics')) Diagnostic.fromJson(d),
      ],
      approvable: r.boolOr('approvable', false),
      blocking: [for (final b in r.list('blocking')) '$b'],
      snapshot: snapshot == null ? null : StatementSnapshot.fromJson(snapshot),
    );
  }

  final String to;
  final String? from;
  final StatementsFramework? framework;
  final List<StatementForm> forms;
  final List<CrossControl> controls;
  final List<Diagnostic> diagnostics;
  final bool approvable;
  final List<String> blocking;
  final StatementSnapshot? snapshot;

  int get year => int.parse(to.substring(0, 4));

  /// Month of the end of the period (3, 6, 9, 12).
  int get month => int.parse(to.substring(5, 7));

  StatementForm? form(String code) =>
      forms.where((f) => f.form == code).firstOrNull;

  /// Diagnostics of the rounding: residuals algorithm R could not apportion
  /// (`statements.rounding_residual`) and the manual corrections
  /// (`statements.rounding_adjusted`).
  List<({StatementForm form, Diagnostic diagnostic})> get roundingNotes => [
    for (final f in forms)
      for (final d in f.diagnostics)
        if (d.code == 'statements.rounding_residual' ||
            d.code == 'statements.rounding_adjusted')
          (form: f, diagnostic: d),
  ];
}

/// An approved set of statements (`statements.approval.list`).
class StatementRun {
  const StatementRun({
    required this.id,
    required this.periodMonth,
    required this.periodYear,
    this.framework,
    this.status = StatementsRunState.approved,
    this.createdAt,
    this.reason = '',
    this.forms = const [],
  });

  factory StatementRun.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return StatementRun(
      id: r.requireString('id'),
      periodMonth: r.intOr('periodMonth', 12),
      periodYear: r.intOr('periodYear', 0),
      framework: StatementsFramework.parse(r.optString('framework')),
      status:
          StatementsRunState.parse(r.optString('status')) ??
          StatementsRunState.approved,
      createdAt: r.optString('createdAt'),
      reason: r.stringOr('reason', ''),
      forms: [for (final f in r.list('forms')) '$f'],
    );
  }

  final String id;
  final int periodMonth;
  final int periodYear;
  final StatementsFramework? framework;
  final StatementsRunState status;
  final String? createdAt;
  final String reason;
  final List<String> forms;

  String get periodLabel {
    final to = statementPeriodEnds(periodYear)
        .where((p) => int.parse(p.to.substring(5, 7)) == periodMonth)
        .firstOrNull;
    return to?.label ?? '$periodMonth/$periodYear';
  }

  /// Whether it can be marked as filed: it is the latest approval and its data
  /// has not changed.
  bool get canFile => status == StatementsRunState.approved;

  bool get canUnfile => status == StatementsRunState.filed;
}

/// A comparative figure entered by hand or imported
/// (`statements.comparatives.get`).
class Comparative {
  const Comparative({
    required this.form,
    required this.column,
    required this.line,
    this.month = 0,
    this.exact,
    this.presented,
    this.source = StatementsComparativeSource.manual,
    this.comment = '',
  });

  factory Comparative.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return Comparative(
      form: r.stringOr('form', ''),
      column: r.stringOr('column', ''),
      line: r.stringOr('line', ''),
      month: r.intOr('month', 0),
      exact: r.optDecimal('exact'),
      presented: r.optDecimal('presented'),
      source:
          StatementsComparativeSource.parse(r['source']) ??
          StatementsComparativeSource.manual,
      comment: r.stringOr('comment', ''),
    );
  }

  final String form;
  final String column;
  final String line;

  /// End month of the period (3, 6, 9, 12); 0 for the balance on 1 January.
  final int month;
  final String? exact;
  final String? presented;

  /// `manual` or `import`.
  final StatementsComparativeSource source;
  final String comment;
}

/// The comparatives of [form] for the period ending in [month], by line.
Map<String, Comparative> comparativesOf(
  List<Comparative> all,
  StatementForm form,
  int month,
) => {
  for (final c in all)
    if (c.form == form.form &&
        c.column == form.comparativeColumn &&
        (form.isBalance ? c.month == 0 : c.month == month))
      c.line: c,
};

/// Builds the `statements.comparatives.set` lines from the values typed per
/// line (грн with kopecks; spaces and a decimal comma are allowed). Empty
/// values are left out; a value that is not a number is reported by line.
({List<JsonMap> lines, List<String> errors}) comparativeLines(
  StatementForm form,
  Map<String, String> typed,
) {
  final lines = <JsonMap>[];
  final errors = <String>[];
  for (final l in form.valueLines) {
    final raw = (typed[l.code] ?? '').replaceAll(RegExp(r'[\s  ]'), '');
    if (raw.isEmpty) continue;
    final v = raw.replaceAll(',', '.');
    if (!RegExp(r'^-?\d+(\.\d{1,2})?$').hasMatch(v)) {
      errors.add('Рядок ${l.code}: введіть суму в гривнях, наприклад 1250,50');
      continue;
    }
    final parts = v.split('.');
    final kop = parts.length > 1 ? parts[1].padRight(2, '0') : '00';
    lines.add({'line': l.code, 'exact': '${parts[0]}.$kop'});
  }
  return (lines: lines, errors: errors);
}

/// Source of an indicator of the category (`statements.category.get`).
String indicatorSourceLabel(StatementsIndicatorSource? source) =>
    switch (source) {
      StatementsIndicatorSource.ledger => 'за даними обліку',
      StatementsIndicatorSource.comparatives => 'з порівняльних показників',
      StatementsIndicatorSource.payroll => 'з модуля «Зарплата»',
      StatementsIndicatorSource.organization => 'з картки організації',
      StatementsIndicatorSource.entered => 'введено',
      StatementsIndicatorSource.missing => 'немає даних',
      null => '—',
    };
