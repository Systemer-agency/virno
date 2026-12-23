import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/decimal.dart';
import '../../core/format/formatters.dart';
import '../../core/format/plural.dart';
import '../../core/json.dart';
import '../../core/models/actions.dart' show AvailableActions;
import '../../core/models/document.dart' show BusinessState;
import '../../core/models/server_enums.g.dart';
import '../../core/models/server_notice.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/wire_enum.dart';

/// The name in the norms view of the legal basis of a norm version
/// ([BasisKind], `status` in the API). It does not say whether the version
/// applies today; [NormVersion.effect] does.
extension BasisKindLabel on BasisKind {
  String get label => switch (this) {
    BasisKind.enacted => 'Нормативний акт',
    BasisKind.proposed => 'Проєкт акта',
    BasisKind.clarification => "Роз'яснення",
  };
}

/// [BasisKind.parse] with the fallback of the client: an unknown status is
/// [BasisKind.enacted].
BasisKind basisKindOf(String? wire) =>
    BasisKind.parse(wire) ?? BasisKind.enacted;

/// Whether a version applies on the date of the states (`effect.code` of
/// `norms.versions.list`). The server decides it; the client orders the
/// history by it.
enum NormEffect {
  current,
  resumes,
  future,
  notApplied,
  overridden,
  superseded,
  withdrawn,
  past,
}

/// The name of a version's layer ([Origin], `origin`): the release's or the
/// accountant's.
extension OriginLabel on Origin {
  String get label => switch (this) {
    Origin.builtin => 'Вбудована',
    Origin.user => 'Ваша',
  };
}

/// [Origin.parse] with the fallback of the client: an unknown layer is
/// [Origin.builtin].
Origin originOf(String? wire) => Origin.parse(wire) ?? Origin.builtin;

/// [NormDateState.parse] (`state` of `norms.effective.get`) with the
/// fallback of the client: an unknown state is [NormDateState.unset].
NormDateState normDateStateOf(Object? wire) =>
    NormDateState.parse(wire) ?? NormDateState.unset;

/// An interval in which calculations take a version (`intervals`).
class NormInterval {
  const NormInterval({required this.from, this.to});

  factory NormInterval.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormInterval(from: r.requireString('from'), to: r.optString('to'));
  }

  final String from;

  /// `null` means no end.
  final String? to;

  /// «з 01.01.2018 по 31.12.2024» / «з 01.01.2027».
  String get label => to == null
      ? 'з ${Fmt.date(from)}'
      : 'з ${Fmt.date(from)} по ${Fmt.date(to)}';
}

/// A variant of a choice (`choices`).
class NormVariant {
  const NormVariant({required this.code, required this.label});

  factory NormVariant.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormVariant(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
    );
  }

  final String code;
  final String label;
}

/// A column of a row of a list (`columns`): its key in the JSON of a row,
/// its label and the unit of its cells ([NormUnit]).
class NormColumn {
  const NormColumn({required this.name, required this.label, this.unit});

  factory NormColumn.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormColumn(
      name: r.requireString('name'),
      label: r.stringOr('label', ''),
      unit: NormUnit.parse(r.optString('unit')),
    );
  }

  final String name;
  final String label;
  final NormUnit? unit;

  /// A yes / no cell: kept as `true` / `false` in the JSON of a row.
  bool get isFlag => unit == NormUnit.flag;

  /// A text cell: a code or a month, kept as a string.
  bool get isText =>
      unit == null || unit == NormUnit.code || unit == NormUnit.month;

  /// A cell of a row for the accountant: `так` / `ні`, a number with a
  /// decimal comma, a text as it is.
  String cell(Object? value) => switch (value) {
    null => '',
    true => 'так',
    false => 'ні',
    num() when !isText => Fmt.decimal(value.toString()),
    String() when !isText && Decimal.tryParse(value) != null => Fmt.decimal(
      value,
    ),
    _ => value.toString(),
  };
}

/// A calculation rule that reads a norm (`readBy`).
class NormReader {
  const NormReader({required this.code, required this.label});

  factory NormReader.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormReader(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
    );
  }

  final String code;
  final String label;
}

/// A norm on a date (`norms.effective.get`, `effective` of `norms.list`): its
/// state, the value shown to the accountant and the one-line «звідки значення»
/// written by the server.
class NormOnDate {
  const NormOnDate({
    required this.code,
    required this.date,
    required this.state,
    required this.label,
    this.valueLabel = '',
    this.overrides,
    this.validFrom,
    this.origin,
    this.act = '',
    this.legalRef = '',
  });

  factory NormOnDate.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormOnDate(
      code: r.stringOr('code', ''),
      date: r.stringOr('date', ''),
      state: normDateStateOf(json['state']),
      label: r.stringOr('label', ''),
      valueLabel: r.stringOr('valueLabel', ''),
      overrides: r.optString('overrides'),
      validFrom: r.optString('validFrom'),
      origin: r.has('origin') ? originOf(r.optString('origin')) : null,
      act: r.stringOr('act', ''),
      legalRef: r.stringOr('legalRef', ''),
    );
  }

  final String code;
  final String date;
  final NormDateState state;

  /// «8 647,00 — вбудована версія з 01.01.2026, Закон № 4695-IX, ст. 8».
  final String label;

  /// The value in force (`8 647,00`, `22 %`, `так`); empty without one.
  final String valueLabel;

  /// The value of the built-in version that the accountant's version overrides.
  final String? overrides;
  final String? validFrom;
  final Origin? origin;
  final String act;
  final String legalRef;

  bool get inForce => state == NormDateState.inForce;

  /// The value for a cell of the list: the value in force, else «не діє» /
  /// «не задано».
  String get shortLabel => switch (state) {
    NormDateState.inForce => valueLabel,
    NormDateState.notInForce => 'не діє',
    NormDateState.unset => 'не задано',
  };

  /// The basis of the version in force: the act and the article.
  String get basis => [act, legalRef].where((s) => s.isNotEmpty).join(', ');
}

/// A legal norm as `norms.list` describes it: what it is, who declared it and
/// who reads it, its state on the list date, the flag of an accountant's
/// version and whether the caller may write a version of it
/// (`availableActions`: `set`).
class NormInfo {
  const NormInfo({
    required this.code,
    required this.label,
    this.group = '',
    this.groupLabel = '',
    this.form = NormForm.value,
    this.kind,
    this.unit,
    this.unitLabel,
    this.scale,
    this.owner = '',
    this.prefix,
    this.choices = const [],
    this.columns = const [],
    this.readBy = const [],
    this.effective,
    this.hasOwnVersion = false,
    this.actions = AvailableActions.unknown,
  });

  factory NormInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormInfo(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
      group: r.stringOr('group', ''),
      groupLabel: r.stringOr('groupLabel', ''),
      form: parseWire(NormForm.values, json['form']) ?? NormForm.value,
      kind: NormKind.parse(r.optString('kind')),
      unit: NormUnit.parse(r.optString('unit')),
      unitLabel: r.optString('unitLabel'),
      scale: r.optInt('scale'),
      owner: r.stringOr('owner', ''),
      prefix: r.optString('prefix'),
      choices: [for (final c in r.mapList('choices')) NormVariant.fromJson(c)],
      columns: [for (final c in r.mapList('columns')) NormColumn.fromJson(c)],
      readBy: [for (final c in r.mapList('readBy')) NormReader.fromJson(c)],
      effective: switch (r.optMap('effective')) {
        final e? => NormOnDate.fromJson(e),
        null => null,
      },
      hasOwnVersion: r.boolOr('hasOwnVersion', false),
      actions: AvailableActions.fromJson(json['availableActions']),
    );
  }

  final String code;
  final String label;

  /// The accounting area (`PAYROLL`) and its label for the accountant.
  final String group;
  final String groupLabel;
  final NormForm form;

  /// The kind of a version's text; `null` if not given (or a kind of a newer
  /// server).
  final NormKind? kind;
  final NormUnit? unit;
  final String? unitLabel;

  /// Maximum number of decimal places of the value.
  final int? scale;

  /// The module that declared the norm.
  final String owner;

  /// The code prefix of a family of norms (`statements.eur_avg_rate_`): not a
  /// single norm, so the list does not show it.
  final String? prefix;
  final List<NormVariant> choices;
  final List<NormColumn> columns;
  final List<NormReader> readBy;
  final NormOnDate? effective;
  final bool hasOwnVersion;
  final AvailableActions actions;

  /// «Нова версія»: whether the caller may write one, and why not.
  bool get canSet => actions.isEnabled('set');
  String? get setRefusal => actions.reasonOf('set');

  bool get isList => form == NormForm.list;
}

/// Norm units whose value is a money amount, shown with kopecks.
extension NormUnitMoney on NormUnit {
  bool get isMoney => switch (this) {
    NormUnit.uah ||
    NormUnit.uahPerDay ||
    NormUnit.uahPerHour ||
    NormUnit.eur => true,
    NormUnit.rate ||
    NormUnit.percent ||
    NormUnit.share ||
    NormUnit.multiple ||
    NormUnit.days ||
    NormUnit.months ||
    NormUnit.hours ||
    NormUnit.count ||
    NormUnit.uahPerEur ||
    NormUnit.code ||
    NormUnit.month ||
    NormUnit.flag => false,
  };
}

/// Formats [value] of a version of [norm] for the accountant the way the server
/// writes `valueLabel` (`NormDef::format_value`): an amount with digit groups
/// and kopecks (`9 000,00`), a rate stored as a fraction in percent (`0.22` →
/// `22 %`), a percent with its sign, a switch or a flag as «так» / «ні», a
/// variant by its label and any other number with a decimal comma. A version
/// not yet written has no `valueLabel` (the question «Записати версію в
/// закритий період?»), so the client formats it the same way.
String normValueLabel(NormInfo norm, String value) {
  final v = value.trim();
  if (norm.form == NormForm.switch_ || norm.unit == NormUnit.flag) {
    return switch (v) {
      '1' => 'так',
      '0' => 'ні',
      _ => v,
    };
  }
  for (final c in norm.choices) {
    if (c.code == v) return c.label;
  }
  if (norm.kind == NormKind.code) return v;
  final d = Decimal.tryParse(v);
  if (d == null) return v;
  if ((norm.unit?.isMoney ?? false) ||
      (norm.unit == null && norm.kind == NormKind.amount)) {
    return d.trimToMinScale(2).format();
  }
  return switch (norm.unit) {
    NormUnit.rate => Fmt.percent(d),
    NormUnit.percent => '${d.normalize().format()} %',
    NormUnit.uah ||
    NormUnit.uahPerDay ||
    NormUnit.uahPerHour ||
    NormUnit.share ||
    NormUnit.multiple ||
    NormUnit.days ||
    NormUnit.months ||
    NormUnit.hours ||
    NormUnit.count ||
    NormUnit.eur ||
    NormUnit.uahPerEur ||
    NormUnit.code ||
    NormUnit.month ||
    NormUnit.flag ||
    null => d.normalize().format(),
  };
}

/// One version of a norm (`norms.versions.list`): its dates, value, basis and
/// layer, plus what the server says about it: its state on the date the states
/// are computed for (`effect`), its basis (`basis`), whether calculations use
/// it on that date (`inForce`), the intervals in which they use it and what the
/// caller may do with it (`availableActions`: `withdraw`, `acceptBuiltin`).
class NormVersion {
  const NormVersion({
    required this.code,
    required this.validFrom,
    this.validTo,
    this.ownValidTo,
    required this.value,
    this.valueLabel = '',
    this.status = BasisKind.enacted,
    this.legalRef = '',
    this.act = '',
    this.actDate,
    this.redaction,
    this.note = '',
    this.verifiedOn,
    this.origin = Origin.user,
    this.withdrawn = false,
    this.inForce = false,
    this.intervals = const [],
    this.effect,
    this.basis,
    this.actions = AvailableActions.unknown,
  });

  factory NormVersion.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormVersion(
      code: r.requireString('code'),
      validFrom: r.requireString('validFrom'),
      validTo: r.optString('validTo'),
      ownValidTo: r.optString('ownValidTo'),
      value: r.stringOr('value', ''),
      valueLabel: r.stringOr('valueLabel', ''),
      status: basisKindOf(r.optString('status')),
      legalRef: r.stringOr('legalRef', ''),
      act: r.stringOr('act', ''),
      actDate: r.optString('actDate'),
      redaction: r.optString('redaction'),
      note: r.stringOr('note', ''),
      verifiedOn: r.optString('verifiedOn'),
      origin: originOf(r.optString('origin')),
      withdrawn: r.boolOr('withdrawn', false),
      inForce: r.boolOr('inForce', false),
      intervals: [
        for (final i in r.mapList('intervals')) NormInterval.fromJson(i),
      ],
      effect: BusinessState.fromJson(json['effect']),
      basis: BusinessState.fromJson(json['basis']),
      actions: AvailableActions.fromJson(json['availableActions']),
    );
  }

  final String code;
  final String validFrom;

  /// «Діє по» as calculations see it: the end of the last interval in which
  /// they use the version (`null` if it has no end).
  final String? validTo;

  /// «Діє по» stored with the version (the editor of a new one starts from
  /// it).
  final String? ownValidTo;
  final String value;

  /// The value for the accountant (`8 647,00`, `22 %`, `перелік: 3 рядки`).
  final String valueLabel;
  final BasisKind status;

  /// The article of the basis («ПКУ, п. 167.1»).
  final String legalRef;

  /// The act that set the version, the date it was adopted, the redaction
  /// the version was checked against, how the value was obtained.
  final String act;
  final String? actDate;
  final String? redaction;
  final String note;
  final String? verifiedOn;
  final Origin origin;
  final bool withdrawn;
  final bool inForce;
  final List<NormInterval> intervals;

  /// «Діє зараз», «Діятиме знову з …», «Діяло до …», «Перекрита вашою»…
  /// with its outcome and hint.
  final BusinessState? effect;

  /// «Нормативний акт», «Проєкт акта», «Роз'яснення».
  final BusinessState? basis;
  final AvailableActions actions;

  /// [effect] as a value of [NormEffect] (`null` when unknown).
  NormEffect? get effectCode => parseWire(NormEffect.values, effect?.code);

  /// The value for the accountant: the server's label, else the value.
  String get display => valueLabel.isNotEmpty ? valueLabel : value;

  /// «Діє по» in the history: the end of the version. If a temporary version
  /// interrupts it, the end of its first interval and when it is in force
  /// again: «31.12.2024; знову з 01.01.2027».
  String get validToLabel {
    if (intervals.length < 2) return Fmt.date(validTo);
    return [
      Fmt.date(intervals.first.to),
      for (final i in intervals.skip(1))
        i.to == null
            ? 'знову з ${Fmt.date(i.from)}'
            : 'знову ${Fmt.date(i.from)}–${Fmt.date(i.to)}',
    ].join('; ');
  }

  /// The basis for one cell: the act and the article.
  String get basisLabel =>
      [act, legalRef].where((s) => s.isNotEmpty).join(', ');

  bool get canWithdraw => actions['withdraw'] != null;
  bool get canAcceptBuiltin => actions['acceptBuiltin'] != null;

  /// `norms.versions.set` of the version (the key is code + validFrom +
  /// status; the server writes it in the layer of the accountant).
  JsonMap toJson() => {
    'code': code,
    'validFrom': validFrom,
    'validTo': ?validTo,
    'value': value,
    'status': status.wire,
    if (legalRef.isNotEmpty) 'legalRef': legalRef,
    if (act.isNotEmpty) 'act': act,
    'actDate': ?actDate,
    'redaction': ?redaction,
    if (note.isNotEmpty) 'note': note,
  };

  /// Whether [other] is the same history row: code, «діє з», layer and kind of
  /// basis.
  bool sameRow(NormVersion other) =>
      code == other.code &&
      validFrom == other.validFrom &&
      origin == other.origin &&
      status == other.status;
}

/// The closed months of one organization a change touches.
class NormClosedMonths {
  const NormClosedMonths({
    required this.org,
    this.orgName = '',
    this.periods = const [],
    this.restored = const [],
  });

  factory NormClosedMonths.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormClosedMonths(
      org: r.stringOr('org', ''),
      orgName: r.stringOr('orgName', ''),
      periods: r.stringList('periods'),
      restored: r.stringList('restored'),
    );
  }

  final String org;
  final String orgName;

  /// `YYYY-MM` of the months that will need re-closing.
  final List<String> periods;

  /// `YYYY-MM` of the months that become closed again.
  final List<String> restored;
}

/// The response to a write to the accountant's layer (`norms.versions.set`,
/// `.withdraw`, `.acceptBuiltin`). With `trial`, what the write would touch;
/// nothing is saved.
class NormWriteResult {
  const NormWriteResult({
    this.ok = false,
    this.trial = false,
    this.closedMonths = const [],
    this.notices = const [],
    this.mayTouchClosed = true,
    this.reason,
  });

  factory NormWriteResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormWriteResult(
      ok: r.boolOr('ok', false),
      trial: r.boolOr('trial', false),
      closedMonths: [
        for (final m in r.mapList('closedMonths')) NormClosedMonths.fromJson(m),
      ],
      notices: r.notices('notices'),
      mayTouchClosed: r.boolOr('mayTouchClosed', true),
      reason: r.optString('reason'),
    );
  }

  final bool ok;
  final bool trial;
  final List<NormClosedMonths> closedMonths;

  /// The notice of the closed months the change touches
  /// (`engine.norm_change_touches_closed_months`: «Після збереження
  /// «потребує перезакриття»: ТОВ «…» — березень 2026» and what to do).
  final List<ServerNotice> notices;
  final bool mayTouchClosed;

  /// Why the change cannot be saved: it touches closed months that the caller
  /// may not change (the text of the error the write gets).
  final String? reason;

  bool get touchesClosed => closedMonths.isNotEmpty;
}

/// A row present in both redactions of a list with other cells.
class NormRowChange {
  const NormRowChange({
    required this.key,
    required this.before,
    required this.after,
    required this.cells,
  });

  factory NormRowChange.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormRowChange(
      key: r.stringOr('key', ''),
      before: r.mapOr('before'),
      after: r.mapOr('after'),
      cells: r.stringList('cells'),
    );
  }

  final String key;
  final JsonMap before;
  final JsonMap after;

  /// The columns whose cells differ.
  final List<String> cells;
}

/// Two redactions of a list side by side (`norms.versions.diff`).
class NormListDiff {
  const NormListDiff({
    required this.columns,
    this.before,
    required this.after,
    this.added = const [],
    this.removed = const [],
    this.changed = const [],
    this.unchanged = 0,
  });

  factory NormListDiff.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormListDiff(
      columns: [for (final c in r.mapList('columns')) NormColumn.fromJson(c)],
      before: switch (r.optMap('before')) {
        final b? => NormVersion.fromJson(b),
        null => null,
      },
      after: NormVersion.fromJson(r.mapOr('after')),
      added: r.mapList('added'),
      removed: r.mapList('removed'),
      changed: [
        for (final c in r.mapList('changed')) NormRowChange.fromJson(c),
      ],
      unchanged: r.intOr('unchanged', 0),
    );
  }

  final List<NormColumn> columns;

  /// The redaction compared against (`null` for the first one).
  final NormVersion? before;
  final NormVersion after;
  final List<JsonMap> added;
  final List<JsonMap> removed;
  final List<NormRowChange> changed;
  final int unchanged;
}

/// The rows of a version of a list (its value is the JSON of the rows);
/// none when the value is no list.
List<JsonMap> normRows(String value) {
  try {
    final decoded = jsonDecode(value);
    if (decoded is! List) return const [];
    return [
      for (final row in decoded)
        if (row is Map<String, Object?>) row,
    ];
  } on FormatException {
    return const [];
  }
}

/// Accounting policy as edited in «Налаштування». Unknown keys from the
/// server are kept and sent back unchanged.
class AccountingPolicy {
  const AccountingPolicy({
    required this.values,
    this.validFrom,
    this.warnings = const [],
  });

  factory AccountingPolicy.fromJson(JsonMap json) {
    final values = deepCopyMap(json)
      ..remove('validFrom')
      ..remove('org')
      ..remove('warnings');
    return AccountingPolicy(
      values: values,
      validFrom: JsonReader(json).optString('validFrom'),
      warnings: JsonReader(json).notices('warnings'),
    );
  }

  /// Policy fields (`inventoryMethod`, `allowNegativeStock`, …).
  final JsonMap values;

  /// Date of the policy record in force, if any was saved.
  final String? validFrom;

  /// `policy.set` warnings about the saved policy (a change during a year
  /// without its ground); the policy is saved anyway.
  final List<ServerNotice> warnings;
}

/// Units whose settings are whole numbers with bounds.
extension SettingUnitNumber on SettingUnit {
  bool get isNumber => switch (this) {
    SettingUnit.days ||
    SettingUnit.months ||
    SettingUnit.count ||
    SettingUnit.kilobytes ||
    SettingUnit.percent => true,
    SettingUnit.daysList || SettingUnit.flag || SettingUnit.choice => false,
  };
}

/// A variant of a setting of [SettingUnit.choice].
class SettingVariant {
  const SettingVariant({required this.code, required this.label});

  final String code;
  final String label;
}

/// A program setting (`settings.list`): a behavior of the program that no law
/// prescribes. It has its declaration (label, description, unit, default,
/// bounds, level), the module that declared it and the current value.
class ProgramSetting {
  const ProgramSetting({
    required this.code,
    required this.label,
    required this.description,
    required this.module,
    required this.unit,
    required this.defaultValue,
    required this.value,
    this.group = '',
    this.groupLabel = '',
    this.unitLabel = '',
    this.min,
    this.max,
    this.choices = const [],
    this.level = SettingLevel.base,
    this.origin = SettingOrigin.default_,
    this.updatedAt,
    this.updatedBy,
  });

  factory ProgramSetting.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ProgramSetting(
      code: r.requireString('code'),
      label: r.stringOr('label', r.requireString('code')),
      description: r.stringOr('description', ''),
      module: r.stringOr('module', ''),
      group: r.stringOr('group', ''),
      groupLabel: r.stringOr('groupLabel', ''),
      unit: parseWire(SettingUnit.values, json['unit']) ?? SettingUnit.count,
      unitLabel: r.stringOr('unitLabel', ''),
      defaultValue: json['default'],
      value: json['value'],
      min: r.optInt('min'),
      max: r.optInt('max'),
      choices: [
        for (final c in r.mapList('choices'))
          SettingVariant(
            code: JsonReader(c).stringOr('code', ''),
            label: JsonReader(c).stringOr('label', ''),
          ),
      ],
      level: parseWire(SettingLevel.values, json['level']) ?? SettingLevel.base,
      origin:
          parseWire(SettingOrigin.values, json['origin']) ??
          SettingOrigin.default_,
      updatedAt: r.optString('updatedAt'),
      updatedBy: r.optString('updatedBy'),
    );
  }

  /// `<space>.<name>`: `cash.advance_report_window_days`.
  final String code;
  final String label;

  /// What the setting affects.
  final String description;

  /// The module that declared it (`cash`).
  final String module;

  /// The accounting area (`MONEY`) and its label («Гроші»).
  final String group;
  final String groupLabel;
  final SettingUnit unit;

  /// The unit as the server names it («днів», «КБ»).
  final String unitLabel;

  /// The declared default, as JSON (`60`, `true`, `[30, 60, 90]`).
  final Object? defaultValue;

  /// The current value, as JSON.
  final Object? value;
  final int? min;
  final int? max;
  final List<SettingVariant> choices;
  final SettingLevel level;
  final SettingOrigin origin;

  /// When the stored value was written and by whom (`null` for the default).
  final String? updatedAt;
  final String? updatedBy;

  /// Whether the value is a stored one rather than the default.
  bool get changed => origin != SettingOrigin.default_;

  /// The value of the cell: «60 днів», «так», «30, 60, 90 днів».
  String get valueText => settingValueText(this, value);

  /// «60 днів» of the default.
  String get defaultText => settingValueText(this, defaultValue);

  /// «від 1 до 366 днів»; empty for a flag and a choice.
  String get boundsText {
    final (lo, hi) = (min, max);
    if (lo == null && hi == null) return '';
    final unit = _unitAfter(this, hi ?? lo ?? 0);
    final tail = unit.isEmpty ? '' : ' $unit';
    if (lo != null && hi != null) {
      return 'від ${_number(lo)} до ${_number(hi)}$tail';
    }
    if (lo != null) return 'не менше ${_number(lo)}$tail';
    return 'не більше ${_number(hi!)}$tail';
  }

  /// «Значення бази», «Значення організації», «Типове».
  String get originLabel => switch (origin) {
    SettingOrigin.default_ => 'Типове',
    SettingOrigin.base => 'Змінено для бази',
    SettingOrigin.organization => 'Змінено для організації',
  };
}

String _number(int n) => Fmt.decimal('$n');

/// The unit after the number [n], agreed with it: «1 день», «5 днів», «КБ».
String _unitAfter(ProgramSetting s, int n) => switch (s.unit) {
  SettingUnit.days ||
  SettingUnit.daysList => pluralForm(n, 'день', 'дні', 'днів'),
  SettingUnit.months => pluralForm(n, 'місяць', 'місяці', 'місяців'),
  SettingUnit.kilobytes => 'КБ',
  SettingUnit.percent => '%',
  SettingUnit.count || SettingUnit.flag || SettingUnit.choice => '',
};

/// [value] of the setting [s] for the accountant: «60 днів», «так», «30, 60,
/// 90 днів», the label of a variant; a value of another shape as its JSON.
String settingValueText(ProgramSetting s, Object? value) {
  switch (s.unit) {
    case SettingUnit.flag:
      return switch (value) {
        true => 'так',
        false => 'ні',
        _ => '$value',
      };
    case SettingUnit.choice:
      final code = '$value';
      return s.choices.where((c) => c.code == code).firstOrNull?.label ?? code;
    case SettingUnit.daysList:
      if (value is! List || value.isEmpty) return '$value';
      final numbers = [for (final v in value) v is num ? v.toInt() : null];
      if (numbers.contains(null)) return '$value';
      final last = numbers.last!;
      return '${numbers.map((n) => _number(n!)).join(', ')} '
          '${_unitAfter(s, last)}';
    case SettingUnit.days ||
        SettingUnit.months ||
        SettingUnit.count ||
        SettingUnit.kilobytes ||
        SettingUnit.percent:
      if (value is! num) return '$value';
      final n = value.toInt();
      final unit = _unitAfter(s, n);
      return unit.isEmpty
          ? _number(n)
          : (s.unit == SettingUnit.percent
                ? '${_number(n)} %'
                : '${_number(n)} $unit');
  }
}

/// Whether the session user may change the program settings (the «Налаштування
/// програми» right of the «Налаштування обліку» brick) and, if not, the
/// server's rejection text: the same as for 1007, with the roles that grant the
/// right.
class SettingsWriteAccess {
  const SettingsWriteAccess({required this.granted, this.refusal});

  /// Until the server says otherwise, every logged-in user may write (the
  /// rights dispatcher checks it; the screen only explains).
  static const unknown = SettingsWriteAccess(granted: true);

  final bool granted;

  /// The reason of the server (`api.method … reason`).
  final String? refusal;

  /// Why «Змінити» and «Повернути типове» are off.
  String get reason =>
      refusal ??
      'Змінювати налаштування програми може лише той, хто має право '
          '«Налаштування програми» (ділянка «Налаштування обліку»).';
}

/// `period.lock.set`: «Встановити» and «Зняти заборону» of the change lock date
/// follow the server's verdict on this method for the caller.
const periodLockSetMethod = 'period.lock.set';

class SettingsApi {
  const SettingsApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, JsonMap params) async =>
      asJsonMap(await rpc.call(method, params), method);

  /// `norms.list {date}`: the norms (families of codes left out) with
  /// their state on [date].
  Future<List<NormInfo>> norms(String date) async => [
    for (final j in asJsonList(
      await rpc.call('norms.list', {'date': date}),
      'norms.list',
    ))
      if (asJsonMap(j, 'norms.list')['prefix'] == null)
        NormInfo.fromJson(asJsonMap(j, 'norms.list')),
  ];

  /// `norms.versions.list {code, asOf}`: the history of [code], the states
  /// on [asOf].
  Future<List<NormVersion>> normVersions(String code, String asOf) async => [
    for (final j in asJsonList(
      await rpc.call('norms.versions.list', {'code': code, 'asOf': asOf}),
      'norms.versions.list',
    ))
      NormVersion.fromJson(asJsonMap(j, 'norms.versions.list')),
  ];

  /// `norms.effective.get {code, date}`.
  Future<NormOnDate> normOnDate(String code, String date) async =>
      NormOnDate.fromJson(
        await _map('norms.effective.get', {'code': code, 'date': date}),
      );

  Future<NormWriteResult> _write(
    String method,
    JsonMap params, {
    required bool trial,
    required bool confirm,
  }) async => NormWriteResult.fromJson(
    await _map(method, {
      ...params,
      if (trial) 'trial': true,
      if (confirm) 'confirmClosedMonths': true,
    }),
  );

  /// `norms.versions.set`: [trial] names the closed months the version would
  /// touch and writes nothing; [confirm] says the accountant has confirmed
  /// them.
  Future<NormWriteResult> setNormVersion(
    NormVersion v, {
    bool trial = false,
    bool confirm = false,
  }) =>
      _write('norms.versions.set', v.toJson(), trial: trial, confirm: confirm);

  /// `norms.versions.withdraw` of a version of the accountant.
  Future<NormWriteResult> withdrawNormVersion(
    NormVersion v, {
    bool trial = false,
    bool confirm = false,
  }) => _write(
    'norms.versions.withdraw',
    {'code': v.code, 'validFrom': v.validFrom, 'status': v.status.wire},
    trial: trial,
    confirm: confirm,
  );

  /// `norms.versions.acceptBuiltin` of a built-in version the accountant's
  /// overrides.
  Future<NormWriteResult> acceptBuiltinNorm(
    NormVersion v, {
    bool trial = false,
    bool confirm = false,
  }) => _write(
    'norms.versions.acceptBuiltin',
    {'code': v.code, 'validFrom': v.validFrom},
    trial: trial,
    confirm: confirm,
  );

  /// `norms.versions.diff` between redaction [v] of a list and the one before
  /// it that calculations see.
  Future<NormListDiff> compareNormVersions(NormVersion v) async =>
      NormListDiff.fromJson(
        await _map('norms.versions.diff', {
          'code': v.code,
          'validFrom': v.validFrom,
          'origin': v.origin.wire,
        }),
      );

  Future<String?> getLock(String org) async =>
      JsonReader(await _map('period.lock.get', {'org': org}))
          .optString('lockDate');

  Future<String?> setLock(String org, String? date) async =>
      JsonReader(await _map(periodLockSetMethod, {'org': org, 'date': date}))
          .optString('lockDate');

  Future<AccountingPolicy> policyGet(String org, String date) async =>
      AccountingPolicy.fromJson(
        await _map('policy.get', {'org': org, 'date': date}),
      );

  Future<AccountingPolicy> policySet(
    String org,
    String validFrom,
    JsonMap policy,
  ) async => AccountingPolicy.fromJson(
    await _map('policy.set', {
      'org': org,
      'validFrom': validFrom,
      'policy': policy,
    }),
  );

  /// `settings.list {module?, org?}`: the program settings with their current
  /// values; with [org], that organization's values.
  Future<List<ProgramSetting>> programSettings({
    String? module,
    String? org,
  }) async => [
    for (final j in asJsonList(
      await rpc.call('settings.list', {'module': ?module, 'org': ?org}),
      'settings.list',
    ))
      ProgramSetting.fromJson(asJsonMap(j, 'settings.list')),
  ];

  /// `settings.set {code, value, org?}`: the row with the new value. A value
  /// outside the bounds is the error of the field `value` (1001).
  Future<ProgramSetting> setProgramSetting(
    String code,
    Object? value, {
    String? org,
  }) async => ProgramSetting.fromJson(
    await _map('settings.set', {'code': code, 'value': value, 'org': ?org}),
  );

  /// `settings.reset {code, org?}`: back to the default (for an organization,
  /// to the database value, if there is one).
  Future<ProgramSetting> resetProgramSetting(
    String code, {
    String? org,
  }) async => ProgramSetting.fromJson(
    await _map('settings.reset', {'code': code, 'org': ?org}),
  );

  /// `api.method {name: settings.set}` for the caller (the method description
  /// as the caller sees it): whether they may change the settings, and the
  /// rejection text. The client names the method, not the code of the right. If
  /// the server does not answer or gives no verdict (an older server, a token
  /// without read access), the write is left to the dispatcher
  /// ([SettingsWriteAccess.unknown]).
  Future<SettingsWriteAccess> settingsWriteAccess() async {
    final JsonMap json;
    try {
      json = await _map('api.method', {'name': 'settings.set'});
    } on Object {
      return SettingsWriteAccess.unknown;
    }
    final r = JsonReader(json);
    if (!r.has('available')) return SettingsWriteAccess.unknown;
    if (r.boolOr('available', true)) {
      return const SettingsWriteAccess(granted: true);
    }
    return SettingsWriteAccess(granted: false, refusal: r.optString('reason'));
  }

  /// Recreates the database; with [seedDemo] fills a demo year.
  Future<void> reset({required bool seedDemo, required int year}) => rpc.call(
    'system.reset',
    {'seedDemo': seedDemo, if (seedDemo) 'year': year},
  );
}

final settingsApiProvider = Provider<SettingsApi>(
  (ref) => SettingsApi(ref.watch(rpcProvider)),
);

/// `norms.list` on a date, reloaded when a version changes (`norms` in the
/// feed of changes).
final normsProvider = FutureProvider.autoDispose.family<List<NormInfo>, String>(
  (ref, date) {
    reloadOnChanges(ref, (c) => c.kind == AuditEntity.norms);
    return ref.watch(settingsApiProvider).norms(date);
  },
);

/// The history of a norm (`norms.versions.list`) with the states on a date,
/// newest first; reloaded when a version changes.
final normVersionsProvider = FutureProvider.autoDispose
    .family<List<NormVersion>, ({String code, String asOf})>((ref, key) async {
      reloadOnChanges(ref, (c) => c.kind == AuditEntity.norms);
      final list = await ref
          .watch(settingsApiProvider)
          .normVersions(key.code, key.asOf);
      return list..sort((a, b) {
        final c = b.validFrom.compareTo(a.validFrom);
        // Of one date the accountant's version first, over the built-in one.
        return c != 0 ? c : b.origin.index.compareTo(a.origin.index);
      });
    });

/// A norm on a date (`norms.effective.get`): the line «звідки значення».
final normOnDateProvider = FutureProvider.autoDispose
    .family<NormOnDate, ({String code, String date})>((ref, key) {
      reloadOnChanges(ref, (c) => c.kind == AuditEntity.norms);
      return ref.watch(settingsApiProvider).normOnDate(key.code, key.date);
    });

/// `settings.list` for organization [org] (`null` for the database values),
/// re-read on every setting change (`settings` in the change feed,
/// `changes.since`) and when the database is replaced.
final programSettingsProvider = FutureProvider.autoDispose
    .family<List<ProgramSetting>, String?>((ref, org) {
      reloadOnChanges(
        ref,
        (c) => c.kind == AuditEntity.settings || c.entity == '*',
      );
      return ref.watch(settingsApiProvider).programSettings(org: org);
    });

/// Whether the session user may change the program settings
/// ([SettingsApi.settingsWriteAccess]), re-read when the roles change.
final settingsWriteAccessProvider =
    FutureProvider.autoDispose<SettingsWriteAccess>((ref) {
      reloadOnChanges(
        ref,
        (c) =>
            c.kind == AuditEntity.access ||
            c.kind == AuditEntity.user ||
            c.entity == '*',
      );
      return ref.watch(settingsApiProvider).settingsWriteAccess();
    });

final periodLockProvider = FutureProvider.autoDispose.family<String?, String>(
  (ref, org) => ref.watch(settingsApiProvider).getLock(org),
);

final policyProvider = FutureProvider.autoDispose
    .family<AccountingPolicy, ({String org, String date})>(
      (ref, key) => ref.watch(settingsApiProvider).policyGet(key.org, key.date),
    );

/// Server business date, falling back to the device clock.
final settingsTodayProvider = Provider<String>((ref) {
  final today = ref.watch(systemInfoProvider).value?.today;
  return today ?? Fmt.iso(DateTime.now());
});
