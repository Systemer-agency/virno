import '../../core/json.dart';
import '../../core/models/meta.dart';
import '../../core/models/org_profile.dart';
import '../../core/models/report.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/wire_enum.dart';
import 'regforms_filing.dart';

// The reporting period kind is a generated enum.
export '../../core/models/server_enums.g.dart'
    show RegformDocState, RegformFieldTypeKind, RegformPeriodKind;

/// The name of a form's reporting period kind ([RegformPeriodKind],
/// `PERIOD_TYPE` of наказ № 729: 1 = місяць, 2 = квартал, 3 = півріччя, 4 = 9
/// місяців, 5 = рік).
extension RegformPeriodKindLabel on RegformPeriodKind {
  String get label => switch (this) {
    RegformPeriodKind.month => 'місяць',
    RegformPeriodKind.quarter => 'квартал',
    RegformPeriodKind.halfYear => 'півріччя',
    RegformPeriodKind.nineMonths => '9 місяців',
    RegformPeriodKind.year => 'рік',
  };
}

const _monthNames = [
  'січень',
  'лютий',
  'березень',
  'квітень',
  'травень',
  'червень',
  'липень',
  'серпень',
  'вересень',
  'жовтень',
  'листопад',
  'грудень',
];

const _monthShort = [
  'Січ',
  'Лют',
  'Бер',
  'Кві',
  'Тра',
  'Чер',
  'Лип',
  'Сер',
  'Вер',
  'Жов',
  'Лис',
  'Гру',
];

/// A reporting period of a form: its kind, year and last month
/// (`regforms.preview {period}`: `2026-10`, `2026-Q3`, `2026-H1`, `2026-9M`,
/// `2026-Y`).
class RegPeriod implements Comparable<RegPeriod> {
  const RegPeriod(this.kind, this.year, this.month);

  const RegPeriod.month(int year, int month)
    : this(RegformPeriodKind.month, year, month);

  RegPeriod.quarter(int year, int quarter)
    : this(RegformPeriodKind.quarter, year, quarter * 3);

  const RegPeriod.halfYear(int year)
    : this(RegformPeriodKind.halfYear, year, 6);

  const RegPeriod.nineMonths(int year)
    : this(RegformPeriodKind.nineMonths, year, 9);

  const RegPeriod.year(int year) : this(RegformPeriodKind.year, year, 12);

  final RegformPeriodKind kind;
  final int year;

  /// Last month of the period (cumulative periods start in January).
  final int month;

  /// Parses the wire form; `null` when it is not a period.
  static RegPeriod? tryParse(String? s) {
    if (s == null) return null;
    final m = RegExp(r'^(\d{4})(?:-(\w{1,2}))?$').firstMatch(s.trim());
    if (m == null) return null;
    final year = int.parse(m.group(1)!);
    final rest = m.group(2)?.toUpperCase();
    switch (rest) {
      case null || 'Y':
        return RegPeriod.year(year);
      case 'H1':
        return RegPeriod.halfYear(year);
      case '9M':
        return RegPeriod.nineMonths(year);
    }
    if (rest.startsWith('Q') && rest.length == 2) {
      final q = int.tryParse(rest.substring(1));
      return q != null && q >= 1 && q <= 4 ? RegPeriod.quarter(year, q) : null;
    }
    final month = int.tryParse(rest);
    if (rest.length == 2 && month != null && month >= 1 && month <= 12) {
      return RegPeriod.month(year, month);
    }
    return null;
  }

  /// Wire form accepted by `regforms.*`.
  String get wire => switch (kind) {
    RegformPeriodKind.month => '$year-${month.toString().padLeft(2, '0')}',
    RegformPeriodKind.quarter => '$year-Q${month ~/ 3}',
    RegformPeriodKind.halfYear => '$year-H1',
    RegformPeriodKind.nineMonths => '$year-9M',
    RegformPeriodKind.year => '$year-Y',
  };

  /// Labels the period as the server does: «жовтень 2026», «III квартал 2026»,
  /// «півріччя 2026», «2026 рік».
  String get label => switch (kind) {
    RegformPeriodKind.month => '${_monthNames[month - 1]} $year',
    RegformPeriodKind.quarter =>
      '${const ['I', 'II', 'III', 'IV'][month ~/ 3 - 1]} квартал $year',
    RegformPeriodKind.halfYear => 'півріччя $year',
    RegformPeriodKind.nineMonths => '9 місяців $year',
    RegformPeriodKind.year => '$year рік',
  };

  /// Short label of a grid cell: «Жов», «III кв.», «Півр.», «9 міс.», «Рік».
  String get shortLabel => switch (kind) {
    RegformPeriodKind.month => _monthShort[month - 1],
    RegformPeriodKind.quarter =>
      '${const ['I', 'II', 'III', 'IV'][month ~/ 3 - 1]} кв.',
    RegformPeriodKind.halfYear => 'Півр.',
    RegformPeriodKind.nineMonths => '9 міс.',
    RegformPeriodKind.year => 'Рік',
  };

  /// First and last day (`YYYY-MM-DD`).
  String get firstDay {
    final m = kind == RegformPeriodKind.month
        ? month
        : kind == RegformPeriodKind.quarter
        ? month - 2
        : 1;
    return '$year-${m.toString().padLeft(2, '0')}-01';
  }

  String get lastDay {
    final next = DateTime.utc(year, month + 1, 1);
    final last = next.subtract(const Duration(days: 1));
    return '$year-${month.toString().padLeft(2, '0')}-'
        '${last.day.toString().padLeft(2, '0')}';
  }

  /// `year * 12 + month`: periods of different kinds compare by their end.
  int get endIndex => year * 12 + month;

  @override
  int compareTo(RegPeriod other) {
    final c = endIndex.compareTo(other.endIndex);
    return c != 0 ? c : kind.index.compareTo(other.kind.index);
  }

  @override
  bool operator ==(Object other) =>
      other is RegPeriod &&
      other.kind == kind &&
      other.year == year &&
      other.month == month;

  @override
  int get hashCode => Object.hash(kind, year, month);

  @override
  String toString() => wire;
}

/// The periods of the given [kinds] in [year], in calendar order (a monthly
/// form has 12, a quarterly cumulative form has І квартал, півріччя, 9 місяців,
/// рік).
///
/// A form filed for the half-year or nine months is cumulative from the start
/// of the year, so its only quarter is the first one (the server's rule
/// `FormPackage::cumulative`).
List<RegPeriod> periodsOfYear(int year, Iterable<RegformPeriodKind> kinds) {
  final cumulative = kinds.any(
    (k) => k == RegformPeriodKind.halfYear || k == RegformPeriodKind.nineMonths,
  );
  final out = <RegPeriod>{
    for (final k in kinds)
      ...switch (k) {
        RegformPeriodKind.month => [
          for (var m = 1; m <= 12; m++) RegPeriod.month(year, m),
        ],
        RegformPeriodKind.quarter => [
          for (var q = 1; q <= (cumulative ? 1 : 4); q++)
            RegPeriod.quarter(year, q),
        ],
        RegformPeriodKind.halfYear => [RegPeriod.halfYear(year)],
        RegformPeriodKind.nineMonths => [RegPeriod.nineMonths(year)],
        RegformPeriodKind.year => [RegPeriod.year(year)],
      },
  }.toList()..sort();
  return out;
}

/// State of a filed document (наказ № 729; п. 50.1 ПКУ) as the client shows
/// it.
extension RegformDocStateView on RegformDocState {
  String get label => switch (this) {
    RegformDocState.original => 'Звітний',
    RegformDocState.new_ => 'Звітний новий',
    RegformDocState.clarifying => 'Уточнюючий',
  };

  /// The id of its tab (`tab:regforms-state-<id>`), stable for the agents
  /// and the docs.
  String get tabId => switch (this) {
    RegformDocState.original => 'original',
    RegformDocState.new_ => 'newReport',
    RegformDocState.clarifying => 'clarifying',
  };
}

/// A field as its module describes it on the official form: a line ([line],
/// with a [graph] if the line has several) or a column of a described [table]
/// (its [graph]), with its name.
class RegFieldInfo {
  const RegFieldInfo({
    required this.tag,
    this.line,
    this.label,
    this.graph,
    this.table,
    this.required,
  });

  factory RegFieldInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegFieldInfo(
      tag: r.stringOr('tag', ''),
      line: r.optString('line'),
      label: r.optString('label'),
      graph: r.optString('graph'),
      table: r.optString('table'),
      required: JsonReader(r.mapOr('required')).optString('note'),
    );
  }

  final String tag;
  final String? line;
  final String? label;

  /// The graph of the line or of the column («3», «4а»).
  final String? graph;

  /// The table a column belongs to ([RegTableInfo.id]); `null` for a line.
  final String? table;

  /// The note on the official form that makes the field required.
  final String? required;

  /// The position on the official form: «гр. 14» for a column, «1.1» or «1,
  /// гр. 3» for a line.
  String? get place => table != null
      ? (graph == null ? null : 'гр. $graph')
      : [?line, if (graph != null) 'гр. $graph'].join(', ');
}

/// The name of a graph of a form's lines («3» — «1-й місяць кварталу»).
class RegGraphInfo {
  const RegGraphInfo(this.code, this.label);

  factory RegGraphInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegGraphInfo(r.stringOr('code', ''), r.stringOr('label', ''));
  }

  final String code;
  final String label;
}

/// A section of a table on the official form: its rows are those whose column
/// [tag] has one of [values]; without [tag], the rows that no other section
/// takes.
class RegTableSection {
  const RegTableSection(this.title, {this.tag, this.values = const []});

  factory RegTableSection.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final rule = JsonReader(r.mapOr('rule'));
    final valueIn = rule.stringOr('kind', '') == 'VALUE_IN';
    return RegTableSection(
      r.stringOr('title', ''),
      tag: valueIn ? rule.optString('tag') : null,
      values: valueIn ? rule.stringList('values') : const [],
    );
  }

  final String title;
  final String? tag;
  final List<String> values;
}

/// A table of an official form: its number, name, column tags in the order of
/// the form, and sections.
class RegTableInfo {
  const RegTableInfo({
    required this.id,
    required this.title,
    this.columns = const [],
    this.sections = const [],
  });

  factory RegTableInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegTableInfo(
      id: r.stringOr('id', ''),
      title: r.stringOr('title', ''),
      columns: r.stringList('columns'),
      sections: [
        for (final s in r.mapList('sections')) RegTableSection.fromJson(s),
      ],
    );
  }

  final String id;
  final String title;
  final List<String> columns;
  final List<RegTableSection> sections;
}

/// The code and title of an annex or linked form, with the description of the
/// annex's official form (`annexes[].fields`, `tables`, `graphs`): the graphs
/// of the tables of Д1, 4ДФ, Д5.
class RegFormRef {
  const RegFormRef(
    this.code,
    this.title, {
    this.fields = const [],
    this.tables = const [],
    this.graphs = const [],
  });

  final String code;
  final String title;
  final List<RegFieldInfo> fields;
  final List<RegTableInfo> tables;
  final List<RegGraphInfo> graphs;
}

/// The organization's tax status in a reporting period of a form
/// (`regforms.form.list {org, year}` → `taxStatus`): every status in force on
/// some day of the period, so one, or two if it changes within the period.
class RegPeriodStatus {
  const RegPeriodStatus(
    this.period,
    this.statuses, {
    this.beforeStart = false,
    this.filing,
  });

  factory RegPeriodStatus.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegPeriodStatus(
      r.stringOr('period', ''),
      [
        for (final s in r.mapList('statuses'))
          (
            taxSystem:
                OrgTaxSystem.parse(JsonReader(s).optString('taxSystem')) ??
                OrgTaxSystem.general,
            vatPayer: JsonReader(s).boolOr('vatPayer', false),
          ),
      ],
      beforeStart: r.boolOr('beforeStart', false),
      filing: switch (json['filing']) {
        final Map<String, Object?> f => RegFilingState.fromJson(f),
        _ => null,
      },
    );
  }

  /// The period (`2026-12`, `2026-Q4`, `2026-Y`).
  final String period;
  final List<({OrgTaxSystem taxSystem, bool vatPayer})> statuses;

  /// The period ends before the organization's accounting starts, by the same
  /// rule as «До початку обліку» in the closing.
  final bool beforeStart;

  /// The form's filing state for the period, which the server judges from the
  /// journal of submissions.
  final RegFilingState? filing;
}

/// A form registered by a module (`regforms.form.list`).
class RegForm {
  const RegForm({
    required this.code,
    required this.title,
    this.module = '',
    this.moduleLabel = '',
    this.norm = '',
    this.periodKinds = const [],
    this.validFrom,
    this.validTo,
    this.perDocument,
    this.states = const [RegformDocState.original],
    this.annexes = const [],
    this.linked = const [],
    this.fields = const [],
    this.tables = const [],
    this.graphs = const [],
    this.params = const [],
    this.taxStatus = const [],
    this.filedPeriods,
    this.deadlineText,
    this.visible = true,
    this.hiddenReason,
    String? area,
    String? areaLabel,
    this.payerKind,
  }) : area = area ?? module,
       areaLabel = areaLabel ?? (moduleLabel == '' ? module : moduleLabel);

  factory RegForm.fromJson(JsonMap json) {
    final r = JsonReader(json);
    List<RegFormRef> refs(String key) => [
      for (final m in r.mapList(key))
        RegFormRef(
          JsonReader(m).stringOr('code', ''),
          JsonReader(m).stringOr('title', ''),
          fields: [
            for (final f in JsonReader(m).mapList('fields'))
              RegFieldInfo.fromJson(f),
          ],
          tables: [
            for (final t in JsonReader(m).mapList('tables'))
              RegTableInfo.fromJson(t),
          ],
          graphs: [
            for (final g in JsonReader(m).mapList('graphs'))
              RegGraphInfo.fromJson(g),
          ],
        ),
    ];
    final code = r.requireString('code');
    return RegForm(
      code: code,
      title: r.stringOr('title', code),
      module: r.stringOr('module', ''),
      moduleLabel: r.stringOr('moduleLabel', ''),
      visible: r.boolOr('visible', true),
      hiddenReason: r.optString('hiddenReason'),
      area: r.optString('area'),
      areaLabel: r.optString('areaLabel'),
      payerKind: RegformPayerKind.parse(r.optString('payerKind')),
      norm: r.stringOr('norm', ''),
      periodKinds: [
        for (final k in r.stringList('periodKinds'))
          ?RegformPeriodKind.parse(k),
      ],
      validFrom: r.optString('validFrom'),
      validTo: r.optString('validTo'),
      perDocument: r.optString('perDocument'),
      states: [
        for (final s in r.stringList('states')) ?RegformDocState.parse(s),
      ],
      annexes: refs('annexes'),
      linked: refs('linked'),
      fields: [for (final f in r.mapList('fields')) RegFieldInfo.fromJson(f)],
      tables: [for (final t in r.mapList('tables')) RegTableInfo.fromJson(t)],
      graphs: [for (final g in r.mapList('graphs')) RegGraphInfo.fromJson(g)],
      params: [for (final f in r.mapList('params')) FieldMeta.fromJson(f)],
      taxStatus: [
        for (final t in r.mapList('taxStatus')) RegPeriodStatus.fromJson(t),
      ],
      deadlineText: r.optString('deadlineText'),
      filedPeriods: r.has('filedPeriods') ? r.stringList('filedPeriods') : null,
    );
  }

  final String code;
  final String title;

  /// The periods of the year for which the organization files the form, if its
  /// module decides this per organization (the profit tax return by its regime;
  /// the VAT return by the month, or by the quarter for a ФОП, п. 202.3 ПКУ);
  /// `null` means every period of [periodKinds].
  final List<String>? filedPeriods;

  /// The form's deadline rules as text, for when the law sets them by a day of
  /// a month (financial statements filed separately: to the statistics bodies
  /// by the 30th after a quarter, by 28 February).
  final String? deadlineText;

  /// Module that registered the form (`vat`, `payroll`, `closing`, `fop`…).
  final String module;

  /// Name of that module as the server registers it (`Місцеві податки`).
  final String moduleLabel;

  /// Normative act of the form.
  final String norm;
  final List<RegformPeriodKind> periodKinds;

  /// First and last reporting month of the version (`YYYY-MM`).
  final String? validFrom;
  final String? validTo;

  /// Document type the form is made for (one file per document, e.g. a tax
  /// invoice): such forms are built from a chosen document.
  final String? perDocument;
  final List<RegformDocState> states;
  final List<RegFormRef> annexes;
  final List<RegFormRef> linked;

  /// Line codes and labels of the fields, when published.
  final List<RegFieldInfo> fields;

  /// Tables of the main official form.
  final List<RegTableInfo> tables;

  /// Graph names for the main form's lines.
  final List<RegGraphInfo> graphs;

  /// Parameters of the request the module asks for (`params.<name>`): the
  /// territorial community of a local tax declaration, the kind of payment.
  final List<FieldMeta> params;

  /// The organization's tax status in each period of the form in the requested
  /// year. Empty if the list was requested without an organization and a year,
  /// or comes from an older server.
  final List<RegPeriodStatus> taxStatus;

  /// Whether the organization the list was requested for files the form. The
  /// server judges this by the conditions that the form's module declared,
  /// using the tax status in the year's reporting periods ([taxStatus]), so a
  /// ФОП who is not a VAT payer from 1 January still sees the VAT return for
  /// December. Always `true` if the list was requested without an organization.
  final bool visible;

  /// Why the organization does not file the form (when not [visible]): shown
  /// in the mode «Показати всі розділи».
  final String? hiddenReason;

  /// The «Регламентована звітність» tab the form is on, as the server places
  /// it: Держстат forms together (`derzhstat`), financial statements with the
  /// profit tax return (`closing`), the others on their module's tab; the
  /// filter is `/regforms?module=<area>`.
  final String area;

  /// The label of the tab [area] («Держстат», «Зарплата і ЄСВ»).
  final String areaLabel;

  /// Whether the form is for a legal entity or a ФОП, when the DPS has separate
  /// forms for a legal entity (J…) and an individual entrepreneur (F…); `null`
  /// if the form fits both.
  final RegformPayerKind? payerKind;

  /// Whether the form fits the kind of payer of [profile]: the menu «XML для
  /// ДПС» of a document offers J1201016 to a company and F1201016 to a ФОП.
  bool fitsPayerOf(OrgProfile profile) => switch (payerKind) {
    null => true,
    RegformPayerKind.legal => !profile.isFop,
    RegformPayerKind.fop => profile.isFop,
  };

  /// [period] ends before the start of accounting ([RegPeriodStatus.beforeStart]).
  bool beforeStart(RegPeriod period) =>
      taxStatus.any((t) => t.beforeStart && t.period == period.wire);

  /// The server's filing state of the form for [period].
  RegFilingState? filingOf(RegPeriod period) =>
      taxStatus.where((t) => t.period == period.wire).firstOrNull?.filing;

  /// Whether [p] falls within the validity period of this form version.
  bool validFor(RegPeriod p) {
    final ym = '${p.year}-${p.month.toString().padLeft(2, '0')}';
    if (validFrom != null && ym.compareTo(validFrom!) < 0) return false;
    if (validTo != null && ym.compareTo(validTo!) > 0) return false;
    return true;
  }

  /// The periods of [year] the form is filed for.
  List<RegPeriod> periodsOf(int year) => [
    for (final p in periodsOfYear(year, periodKinds))
      if (validFor(p) && (filedPeriods?.contains(p.wire) ?? true)) p,
  ];

  RegFieldInfo? field(String tag) {
    for (final f in fields) {
      if (f.tag == tag) return f;
    }
    return null;
  }

  /// The description of [tag] in the file of form [code] of this package (the
  /// main form or one of its annexes).
  RegFieldInfo? fieldOf(String code, String tag) {
    if (code == this.code) return field(tag);
    for (final a in annexes) {
      if (a.code != code) continue;
      for (final f in a.fields) {
        if (f.tag == tag) return f;
      }
    }
    return null;
  }
}

/// The fields the module describes for the file of form [code] in [forms]
/// (a main form or an annex), in their order.
List<RegFieldInfo> regFieldsOf(List<RegForm> forms, String code) {
  for (final f in forms) {
    if (f.code == code) return f.fields;
    for (final a in f.annexes) {
      if (a.code == code && a.fields.isNotEmpty) return a.fields;
    }
  }
  return const [];
}

/// The tables of the official form for the file of form [code] in [forms] (a
/// main form or an annex), in their order.
List<RegTableInfo> regTablesOf(List<RegForm> forms, String code) {
  for (final f in forms) {
    if (f.code == code) return f.tables;
    for (final a in f.annexes) {
      if (a.code == code && a.tables.isNotEmpty) return a.tables;
    }
  }
  return const [];
}

/// Graph names for the lines of the file of form [code].
List<RegGraphInfo> regGraphsOf(List<RegForm> forms, String code) {
  for (final f in forms) {
    if (f.code == code) return f.graphs;
    for (final a in f.annexes) {
      if (a.code == code && a.graphs.isNotEmpty) return a.graphs;
    }
  }
  return const [];
}

/// The description of [tag] in a file of form [code] in [forms]: a main form,
/// or an annex of one of them (`regforms.form.list` does not list an annex as a
/// separate form).
RegFieldInfo? regFieldOf(List<RegForm> forms, String code, String tag) {
  for (final f in forms) {
    final info = f.fieldOf(code, tag);
    if (info != null) return info;
  }
  return null;
}

/// The card a remark of a package is about (`link` of an issue,
/// `{kind: CATALOG, type, id}`); other kinds of links are not offered.
class RegIssueLink {
  const RegIssueLink({required this.catalogType, required this.id});

  /// `null` for a link that is not to a catalog card.
  static RegIssueLink? fromJson(JsonMap json) {
    if (DrillTarget.fromJson(json) case CatalogDrill(:final type, :final id)) {
      return RegIssueLink(catalogType: type, id: id);
    }
    return null;
  }

  final String catalogType;
  final String id;
}

/// A problem of a built form (`issues` of `regforms.preview`).
class RegIssue {
  const RegIssue({
    required this.severity,
    required this.message,
    this.source = 'DATA',
    this.form = '',
    this.field,
    this.row,
    this.line,
    this.confirm = false,
    this.link,
  });

  factory RegIssue.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegIssue(
      severity:
          parseWire(RegformSeverity.values, r.optString('severity')) ??
          RegformSeverity.error,
      source: r.stringOr('source', 'DATA'),
      form: r.stringOr('form', ''),
      field: r.optString('field'),
      row: r.optString('row'),
      line: r.optString('line'),
      message: r.stringOr('message', ''),
      confirm: r.boolOr('confirm', false),
      link: switch (r.optMap('link')) {
        final JsonMap m => RegIssueLink.fromJson(m),
        null => null,
      },
    );
  }

  final RegformSeverity severity;

  /// The card that the remark is about («Стать невідома» leads to the
  /// individual's card); `null` if there is none.
  final RegIssueLink? link;

  /// `DATA` (values), `CHECK` (arithmetic controls), `XSD` (the schema).
  final String source;
  final String form;
  final String? field;
  final String? row;
  final String? line;
  final String message;

  /// A warning the accountant confirms before the export (the VAT
  /// return that does not match the books); the server refuses the export
  /// without the confirmation.
  final bool confirm;

  bool get isError => severity == RegformSeverity.error;

  String get sourceLabel => switch (source) {
    'CHECK' => 'Контроль',
    'XSD' => 'Схема XSD',
    _ => 'Дані',
  };

  /// Where in the form: «рядок 1.1 (R11GB)», «R11GB, рядок 2».
  String get place {
    final parts = <String>[
      if (line != null) 'рядок $line',
      if (field != null) line == null ? field! : '($field)',
      if (row != null) 'рядок таблиці $row',
    ];
    return parts.join(' ');
  }
}

/// Values of one file of a package (`files[].data`).
class RegFormData {
  const RegFormData({
    required this.code,
    this.values = const {},
    this.rows = const {},
    this.docCount,
  });

  factory RegFormData.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final rows = <String, Map<int, Object?>>{};
    for (final e in r.mapOr('rows').entries) {
      final cells = e.value;
      if (cells is! Map) continue;
      rows[e.key] = {
        for (final c in cells.entries) ?int.tryParse('${c.key}'): c.value,
      };
    }
    return RegFormData(
      code: r.stringOr('code', ''),
      values: r.mapOr('values'),
      rows: rows,
      docCount: r.optInt('docCount'),
    );
  }

  final String code;

  /// Single fields: `R11GB` → `"20025"`.
  final JsonMap values;

  /// Table columns: `RXXXXG010` → {1: `"1200.00"`}.
  final Map<String, Map<int, Object?>> rows;
  final int? docCount;

  /// Row numbers of the tables, ascending.
  List<int> get rowNumbers {
    final set = <int>{for (final c in rows.values) ...c.keys};
    return set.toList()..sort();
  }
}

/// A file of a built package.
class RegFile {
  const RegFile({
    required this.form,
    required this.title,
    required this.role,
    required this.fileName,
    required this.xml,
    required this.data,
    this.cDocType = 0,
    this.cDocCnt = 1,
    this.fieldTypes = const {},
    this.requisites = const {},
  });

  factory RegFile.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegFile(
      requisites: {
        for (final q in r.mapList('requisites').map(JsonReader.new))
          q.stringOr('tag', ''): q.stringOr('label', ''),
      },
      fieldTypes: {
        for (final e in r.mapOr('fieldTypes').entries)
          if (e.value case {'kind': final Object kind})
            e.key: ?RegformFieldTypeKind.parse(kind),
      },
      form: r.stringOr('form', ''),
      title: r.stringOr('title', ''),
      role: RegformRole.parse(r.optString('role')) ?? RegformRole.main,
      fileName: r.stringOr('fileName', ''),
      cDocType: r.intOr('cDocType', 0),
      cDocCnt: r.intOr('cDocCnt', 1),
      xml: r.stringOr('xml', ''),
      data: RegFormData.fromJson(r.mapOr('data')),
    );
  }

  final String form;
  final String title;
  final RegformRole role;
  final String fileName;
  final int cDocType;
  final int cDocCnt;
  final String xml;
  final RegFormData data;

  /// The XSD type of each field of [data] (`fieldTypes.<tag>.kind`): a code
  /// typed as text is shown as is, not as a sum. Empty with an older server; a
  /// kind known only to a newer server is omitted.
  final Map<String, RegformFieldTypeKind> fieldTypes;

  /// The tags of [data] that are header details, which the program fills from
  /// the card and the request, not lines of the official form: each tag
  /// (`HBOS`) maps to a name («Керівник»).
  final Map<String, String> requisites;

  String get roleLabel => switch (role) {
    RegformRole.main => 'Основна форма',
    RegformRole.annex => 'Додаток',
    RegformRole.linked => 'Подається разом',
  };
}

/// A row of the journal of submissions (`regforms.submission.list`).
class RegSubmission {
  const RegSubmission({
    required this.id,
    required this.packageId,
    required this.form,
    required this.packageForm,
    required this.title,
    required this.role,
    required this.period,
    required this.periodLabel,
    required this.state,
    required this.fileName,
    required this.status,
    required this.statusLabel,
    this.cDocType = 0,
    this.cDocCnt = 1,
    this.docId,
    this.size = 0,
    this.dFill,
    this.statusNote,
    this.statusAt,
    this.createdAt,
    this.deadline,
    this.deadlineNote,
  });

  factory RegSubmission.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegSubmission(
      id: r.requireString('id'),
      packageId: r.stringOr('packageId', r.requireString('id')),
      form: r.stringOr('form', ''),
      packageForm: r.stringOr('packageForm', r.stringOr('form', '')),
      title: r.stringOr('title', ''),
      role: RegformRole.parse(r.optString('role')) ?? RegformRole.main,
      period: r.stringOr('period', ''),
      periodLabel: r.stringOr('periodLabel', r.stringOr('period', '')),
      state:
          RegformDocState.parse(r.optString('state')) ??
          RegformDocState.original,
      cDocType: r.intOr('cDocType', 0),
      cDocCnt: r.intOr('cDocCnt', 1),
      docId: r.optString('docId'),
      fileName: r.stringOr('fileName', ''),
      size: r.intOr('size', 0),
      dFill: r.optString('dFill'),
      status: switch (r.optString('status')) {
        null => RegformStatus.exported,
        final code => regformStatusOf(code),
      },
      statusLabel: r.stringOr('statusLabel', r.stringOr('status', '')),
      statusNote: r.optString('statusNote'),
      statusAt: r.optString('statusAt'),
      createdAt: r.optString('createdAt'),
      deadline: r.optString('deadline'),
      deadlineNote: r.optString('deadlineNote'),
    );
  }

  final String id;
  final String packageId;
  final String form;
  final String packageForm;
  final String title;
  final RegformRole role;
  final String period;
  final String periodLabel;
  final RegformDocState state;
  final int cDocType;
  final int cDocCnt;
  final String? docId;
  final String fileName;
  final int size;
  final String? dFill;

  /// An unknown receipt fails the journal ([regformStatusOf]).
  final RegformStatus status;
  final String statusLabel;
  final String? statusNote;
  final String? statusAt;
  final String? createdAt;

  /// The last day to file the form for its period (`YYYY-MM-DD`); `null`
  /// for a form made for a document (a tax invoice, an adjustment).
  final String? deadline;

  /// The body the form is filed with by [deadline] (for a legal deadline set by
  /// a day of a month: statements filed separately go to statistics).
  final String? deadlineNote;

  bool get isMain => role == RegformRole.main;
  RegPeriod? get regPeriod => RegPeriod.tryParse(period);
}

/// Result of `regforms.preview` (nothing saved).
class RegBuild {
  const RegBuild({
    required this.form,
    required this.title,
    required this.period,
    required this.periodLabel,
    required this.state,
    required this.ok,
    this.cDocType = 0,
    this.files = const [],
    this.issues = const [],
    this.previous,
    this.filedBefore,
    this.deadline,
    this.deadlineNote,
    this.afterDeadline = false,
    this.periodNotEnded,
    this.confirm = const [],
    this.fingerprint = '',
  });

  factory RegBuild.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final prev = r['previous'];
    return RegBuild(
      form: r.stringOr('form', ''),
      title: r.stringOr('title', ''),
      period: r.stringOr('period', ''),
      periodLabel: r.stringOr('periodLabel', ''),
      state:
          RegformDocState.parse(r.optString('state')) ??
          RegformDocState.original,
      cDocType: r.intOr('cDocType', 0),
      ok: r.boolOr('ok', false),
      files: [for (final f in r.mapList('files')) RegFile.fromJson(f)],
      issues: [for (final i in r.mapList('issues')) RegIssue.fromJson(i)],
      previous: prev is Map ? RegSubmission.fromJson(asJsonMap(prev)) : null,
      filedBefore: r.optString('filedBefore'),
      deadline: r.optString('deadline'),
      deadlineNote: r.optString('deadlineNote'),
      afterDeadline: r.boolOr('afterDeadline', false),
      periodNotEnded: r.optString('periodNotEnded'),
      confirm: r.stringList('confirm'),
      fingerprint: r.stringOr('fingerprint', ''),
    );
  }

  final String form;
  final String title;
  final String period;
  final String periodLabel;
  final RegformDocState state;
  final int cDocType;

  /// No errors: the package can be exported.
  final bool ok;
  final List<RegFile> files;
  final List<RegIssue> issues;

  /// The previous filed document of the key, if any.
  final RegSubmission? previous;

  /// What has already been filed or exported for the period (a file with its
  /// receipt, the «подано» mark, the opening data), in the server's words;
  /// `null` if nothing has.
  final String? filedBefore;

  /// The last day to file the form for the period (`YYYY-MM-DD`); `null`
  /// when it has none (a form of a document, interim statements of a micro
  /// enterprise).
  final String? deadline;

  /// To whom and by which norm the form is filed by [deadline], or why there
  /// is no deadline.
  final String? deadlineNote;

  /// Today is after [deadline].
  final bool afterDeadline;

  /// The server's warning that the reporting period has not ended yet and the
  /// form is filed after it ends (п. 49.18 ПКУ); the export asks for
  /// confirmation.
  final String? periodNotEnded;

  /// Warnings the accountant confirms before the export (the VAT return that
  /// does not match the turnovers of 641): the server exports the package only
  /// if `confirmed` lists each of these texts word for word, so a warning that
  /// has changed since the preview must be confirmed again.
  final List<String> confirm;

  /// Fingerprint of the built files: `regforms.export` records the package only
  /// while it still builds the same files, the ones shown.
  final String fingerprint;

  List<RegIssue> get errors => [
    for (final i in issues)
      if (i.isError) i,
  ];

  List<RegIssue> get warnings => [
    for (final i in issues)
      if (!i.isError) i,
  ];
}

/// A file given to the user (`regforms.export` / `regforms.submission.download`).
class RegDownload {
  const RegDownload({
    required this.fileName,
    required this.contentType,
    required this.base64,
    this.size = 0,
    this.packageId,
    this.submissions = const [],
    this.warnings = const [],
  });

  factory RegDownload.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegDownload(
      fileName: r.stringOr('fileName', 'report.xml'),
      contentType: r.stringOr('contentType', 'application/xml'),
      size: r.intOr('size', 0),
      base64: r.stringOr('base64', ''),
      packageId: r.optString('packageId'),
      submissions: [
        for (final s in r.mapList('submissions')) RegSubmission.fromJson(s),
      ],
      warnings: [for (final w in r.mapList('warnings')) RegIssue.fromJson(w)],
    );
  }

  final String fileName;
  final String contentType;
  final int size;
  final String base64;
  final String? packageId;
  final List<RegSubmission> submissions;
  final List<RegIssue> warnings;
}

/// A violation found by `regforms.validate`.
class RegViolation {
  const RegViolation({required this.message, this.kind = '', this.field});

  factory RegViolation.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegViolation(
      kind: r.stringOr('kind', r.stringOr('code', '')),
      field: r.optString('field') ?? r.optString('path'),
      message: r.stringOr('message', ''),
    );
  }

  final String kind;
  final String? field;
  final String message;
}

/// Result of `regforms.validate` (a file from any program).
class RegValidation {
  const RegValidation({
    required this.valid,
    this.form,
    this.title,
    this.violations = const [],
    this.format = const [],
  });

  factory RegValidation.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegValidation(
      valid: r.boolOr('valid', false),
      form: r.optString('form'),
      title: r.optString('title'),
      violations: [
        for (final v in r.mapList('violations')) RegViolation.fromJson(v),
      ],
      format: [for (final v in r.mapList('format')) RegViolation.fromJson(v)],
    );
  }

  final bool valid;
  final String? form;
  final String? title;
  final List<RegViolation> violations;
  final List<RegViolation> format;

  List<RegViolation> get all => [...format, ...violations];
}

/// The label of tab [area] (the [RegForm.areaLabel] of a form on it). A tab
/// without forms (a filter from a link) takes the name of the module with that
/// code, as the server names it ([RegForm.moduleLabel]), or else the code
/// itself.
String regAreaLabel(String area, [Iterable<RegForm> forms = const []]) {
  for (final f in forms) {
    if (f.area == area && f.areaLabel.isNotEmpty) return f.areaLabel;
  }
  for (final f in forms) {
    if (f.module == area && f.moduleLabel.isNotEmpty) return f.moduleLabel;
  }
  return area.isEmpty ? 'Інші' : area;
}

/// One report in the grid: the editions of a form that differ only in
/// `C_DOC_VER` (J0500110 until 06.2026, J0500111 from 07.2026). They share
/// `C_DOC` and `C_DOC_SUB`, the first six characters of the code, as the server
/// matches them (`registry::version_for`). A form made for a document is always
/// a separate report.
class RegReport {
  const RegReport(this.editions);

  /// Kept in the order of `regforms.form.list` (the server's registration
  /// order); the first edition valid for a period is the one built for it.
  final List<RegForm> editions;

  /// `J05001` for several editions, otherwise the code of the only one.
  String get key => editions.length == 1
      ? editions.single.code
      : regReportFamily(editions.first.code);

  /// The periods of [year] in order, each with the edition it is filed in.
  List<(RegPeriod, RegForm)> periodsOf(int year) {
    final out = <RegPeriod, RegForm>{};
    for (final f in editions) {
      for (final p in f.periodsOf(year)) {
        out.putIfAbsent(p, () => f);
      }
    }
    final periods = out.keys.toList()..sort();
    return [for (final p in periods) (p, out[p]!)];
  }

  /// The editions filed for some period of [year]; the last one when none
  /// is (the card still names the form).
  List<RegForm> editionsOf(int year) {
    final used = {for (final (_, f) in periodsOf(year)) f.code};
    final inYear = [
      for (final f in editions)
        if (used.contains(f.code)) f,
    ];
    return inYear.isEmpty ? [editions.last] : inYear;
  }
}

/// `C_DOC` + `C_DOC_SUB` of a form code (`J0500111` → `J05001`).
String regReportFamily(String code) =>
    code.length < 6 ? code : code.substring(0, 6);

/// [forms] grouped into reports, in the order of their first edition.
List<RegReport> regReports(List<RegForm> forms) {
  final byFamily = <String, List<RegForm>>{};
  for (final f in forms) {
    final key = f.perDocument == null ? regReportFamily(f.code) : f.code;
    byFamily.putIfAbsent(key, () => []).add(f);
  }
  return [for (final e in byFamily.values) RegReport(e)];
}

/// «J0500110 — 01.2025–06.2026», «J0500111 — з 07.2026»: an edition and
/// the reporting months it is valid for.
String regEditionLabel(RegForm f) {
  String month(String ym) {
    final parts = ym.split('-');
    return parts.length == 2 ? '${parts[1]}.${parts[0]}' : ym;
  }

  final from = f.validFrom;
  final to = f.validTo;
  final range = switch ((from, to)) {
    (final a?, final b?) => '${month(a)}–${month(b)}',
    (final a?, null) => 'з ${month(a)}',
    (null, final b?) => 'до ${month(b)}',
    (null, null) => '',
  };
  return range.isEmpty ? f.code : '${f.code} — $range';
}

/// A statistical form of Держстат (`S…`): its files go to Держстат, not the DPS.
bool regIsStat(String? form) => form != null && form.startsWith('S');

/// The body that receives the files of [form]: «Держстат» or «ДПС».
String regRecipient(String? form) => regIsStat(form) ? 'Держстат' : 'ДПС';

/// The same in the genitive: «схемі ДПС» / «квитанція Держстату».
String regRecipientOf(String? form) => regIsStat(form) ? 'Держстату' : 'ДПС';

/// «прийнято ДПС» / «прийнято Держстатом» (the status of a submission).
String regAcceptedLabel(String? form, {required bool accepted}) =>
    '${accepted ? 'прийнято' : 'не прийнято'} '
    '${regIsStat(form) ? 'Держстатом' : 'ДПС'}';
