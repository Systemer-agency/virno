import 'dart:convert';

import '../format/period.dart';
import '../json.dart';
import 'actions.dart';
import 'condition.dart';
import 'document.dart';
import 'trace.dart';
import 'field_states.dart';
import 'party.dart';
import 'profile_condition.dart';
import 'server_enums.g.dart';
import 'server_notice.dart';

// These kinds come from the generated enums.
export 'server_enums.g.dart'
    show
        FieldCheck,
        FieldKind,
        FieldRole,
        FieldSemantic,
        RelatedKind,
        ValueOutcome;

/// The kind of a metadata field, as the backend declares it (`FieldMeta.kind`).
/// It is [FieldKind.parse] with a client fallback: an unknown kind (from a
/// newer server) becomes [FieldKind.string], so the value is still shown and
/// editable as text.
FieldKind fieldKindOf(String? wire) =>
    FieldKind.parse(wire) ?? FieldKind.string;

/// What the client derives from a kind (the kind itself is generated).
extension FieldKindView on FieldKind {
  /// Number of fraction digits for decimal kinds (kernel types).
  /// `decimal` has no fixed scale and keeps what the user typed.
  int? get scale => switch (this) {
    FieldKind.amount => 2,
    FieldKind.qty => 3,
    FieldKind.price => 4,
    FieldKind.rate => 8,
    FieldKind.int_ => 0,
    FieldKind.string ||
    FieldKind.text ||
    FieldKind.decimal ||
    FieldKind.date ||
    FieldKind.bool_ ||
    FieldKind.enum_ ||
    FieldKind.ref ||
    FieldKind.account ||
    FieldKind.period ||
    FieldKind.composite ||
    FieldKind.analytics ||
    FieldKind.costAddress ||
    FieldKind.analyticsSplit => null,
  };

  /// The number of decimals always shown; zeros beyond them are dropped from
  /// the wire form (the kernel type's `MIN_SHOWN`). The same as [scale] except
  /// for a rate: `41.2500`, but `0.0017576`.
  int? get minShown => this == FieldKind.rate ? 4 : scale;

  bool get isNumeric => switch (this) {
    FieldKind.int_ ||
    FieldKind.decimal ||
    FieldKind.amount ||
    FieldKind.qty ||
    FieldKind.price ||
    FieldKind.rate => true,
    FieldKind.string ||
    FieldKind.text ||
    FieldKind.date ||
    FieldKind.bool_ ||
    FieldKind.enum_ ||
    FieldKind.ref ||
    FieldKind.account ||
    FieldKind.period ||
    FieldKind.composite ||
    FieldKind.analytics ||
    FieldKind.costAddress ||
    FieldKind.analyticsSplit => false,
  };

  /// Whether values of this kind carry a `<name>$` text representation: a
  /// reference, a block of analytics (the names of its values, the account of
  /// an address) and the parts of «Розподілити рядок» («розподілено: 3
  /// частини»).
  bool get hasRepresentation =>
      this == FieldKind.ref ||
      this == FieldKind.analytics ||
      this == FieldKind.costAddress ||
      this == FieldKind.analyticsSplit;

  /// A value the client shows as the server's text (`<name>$`) and does not
  /// edit in its own field: an «Аналітика» or «Адреса витрат» block left whole
  /// (a form enters it through the fields of its types,
  /// `AnalyticsBlocks.expand`) and the parts of «Розподілити рядок» (edited in
  /// the row's dialog). Enter and Tab do not stop on it (Enter moves to the
  /// next field), because a field one cannot type into would hold the Enter.
  bool get isShownOnly =>
      this == FieldKind.analytics ||
      this == FieldKind.costAddress ||
      this == FieldKind.analyticsSplit;
}

class EnumValue {
  const EnumValue({
    required this.value,
    required this.label,
    this.hint,
    this.outcome,
    this.hiddenHint,
    this.sets = const {},
  });

  factory EnumValue.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final value = r.requireString('value');
    return EnumValue(
      value: value,
      label: r.stringOr('label', value),
      hint: r.optString('hint'),
      outcome: ValueOutcome.parse(json['outcome']),
      hiddenHint: r.optString('hiddenHint'),
      sets: r.mapOr('sets'),
    );
  }

  final String value;
  final String label;

  /// What the value means, with its norm («Переробка давальницької
  /// сировини… субрахунок 206»): the list of the field shows it.
  final String? hint;

  /// The meaning of a value that is a state of an object; `null` for an
  /// ordinary value.
  final ValueOutcome? outcome;

  /// Why the value is not offered to an organization whose profile does not
  /// enable it («організація не веде облік запасів»). Only the server evaluates
  /// the profile condition itself (`visible`): an instance gets the offered
  /// values in `fieldStates.<field>.options`.
  final String? hiddenHint;

  /// Fields of the same form that the server fills when this value is chosen
  /// (`{kind: "PURCHASE"}`), via `choice.links.calculate`,
  /// `doc.recalculate {changed}` and `catalog.new`.
  final JsonMap sets;

  JsonMap toJson() => {
    'value': value,
    'label': label,
    'hint': ?hint,
    if (outcome != null) 'outcome': outcome!.wire,
    'hiddenHint': ?hiddenHint,
    if (sets.isNotEmpty) 'sets': sets,
  };
}

/// What the client derives from the check-digit validation of a requisite field
/// ([FieldCheck], `FieldMeta.check`; a failed check is a server warning, never
/// an error).
extension FieldCheckView on FieldCheck {
  /// The semantic a check implies (`FieldSemantic::of_check`).
  FieldSemantic get semantic => switch (this) {
    FieldCheck.edrpou => FieldSemantic.edrpou,
    FieldCheck.rnokpp => FieldSemantic.rnokpp,
    FieldCheck.edrpouOrRnokpp => FieldSemantic.edrpouOrRnokpp,
    FieldCheck.ipn => FieldSemantic.ipn,
  };
}

/// Limits of a field value (`FieldMeta.constraints`): the single source the
/// server builds its LIVR rules from (`max_length`, `min_number`,
/// `max_number`, `like`).
class FieldConstraints {
  const FieldConstraints({
    this.maxLength,
    this.min,
    this.max,
    this.maxSetting,
    this.pattern,
  });

  factory FieldConstraints.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return FieldConstraints(
      maxLength: r.optInt('maxLength'),
      min: r.optInt('min'),
      max: r.optInt('max'),
      maxSetting: r.optString('maxSetting'),
      pattern: r.optString('pattern'),
    );
  }

  /// No limits.
  static const none = FieldConstraints();

  /// Most characters of a `string` / `text` value (after trimming).
  final int? maxLength;

  /// Least value of a number field.
  final int? min;

  /// Greatest value of a number field.
  final int? max;

  /// The greatest value is the value of this setting of the program (its
  /// code, `payroll.union_dues_max_percent`), checked by the server.
  final String? maxSetting;

  /// Regular expression the whole `string` value matches (JavaScript syntax
  /// without flags, as LIVR `like`).
  final String? pattern;

  bool get isEmpty =>
      maxLength == null &&
      min == null &&
      max == null &&
      maxSetting == null &&
      pattern == null;

  JsonMap toJson() => {
    'maxLength': ?maxLength,
    'min': ?min,
    'max': ?max,
    'maxSetting': ?maxSetting,
    'pattern': ?pattern,
  };
}

/// Subconto field whose reference type follows the account chosen in
/// another field of the same row/header (`FieldMeta.subcontoOf`).
class SubcontoOf {
  const SubcontoOf({required this.accountField, required this.index});

  factory SubcontoOf.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SubcontoOf(
      accountField: r.requireString('accountField'),
      index: r.intOr('index', 1),
    );
  }

  final String accountField;

  /// Subconto position 1..3.
  final int index;

  JsonMap toJson() => {'accountField': accountField, 'index': index};
}

class FieldMeta {
  const FieldMeta({
    required this.name,
    required this.label,
    required this.kind,
    this.required = false,
    this.readOnly = false,
    this.refType,
    this.subtype,
    this.refKind,
    this.enumValues = const [],
    this.defaultValue,
    this.hint,
    this.blankText,
    this.subcontoOf,
    this.refTypeOf,
    this.choice = const [],
    this.fillFrom = const [],
    this.derive,
    this.autoFill = false,
    this.visibleWhen,
    this._hidden = false,
    this._skipOnTab = false,
    this._plain = false,
    this.dimOf,
    this.subcontoKindsOf,
    this.analyticTypes = false,
    this.enumSource,
    this.codeOf,
    this.multiple = false,
    this.semantic,
    this.masked = false,
    this.constraints = FieldConstraints.none,
    this.check,
    this.computed = false,
    this.service = false,
    this.role,
    this.summary = false,
    this.key = false,
    this.exclusive = false,
    this.facet,
    this.currencyOf,
    this.unitOf,
    this.requiredWhen,
    this.readOnlyWhen,
    this.parts = const [],
    this.party,
    this.applies,
    this.wordings = const [],
  });

  factory FieldMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final name = r.requireString('name');
    return FieldMeta(
      name: name,
      label: r.stringOr('label', name),
      kind: fieldKindOf(r.optString('kind')),
      required: r.boolOr('required', false),
      readOnly: r.boolOr('readOnly', false),
      refType: r.optString('refType'),
      subtype: r.optString('subtype'),
      refKind: RefKind.parse(r.optString('refKind')),
      enumValues: [
        for (final e in r.mapList('enumValues')) EnumValue.fromJson(e),
      ],
      defaultValue: json['default'],
      hint: r.optString('hint'),
      blankText: r.optString('blankText'),
      subcontoOf: switch (r.optMap('subcontoOf')) {
        final JsonMap m => SubcontoOf.fromJson(m),
        null => null,
      },
      refTypeOf: r.optString('refTypeOf'),
      choice: [
        for (final c in r.mapList('choice')) ChoiceParamMeta.fromJson(c),
      ],
      fillFrom: [
        for (final f in r.mapList('fillFrom')) FillFromMeta.fromJson(f),
      ],
      derive: switch (r.optMap('derive')) {
        final JsonMap m => DeriveMeta.fromJson(m),
        null => null,
      },
      autoFill: r.boolOr('autoFill', false),
      visibleWhen: Condition.optFrom(r, 'visibleWhen'),
      hidden: r.boolOr('hidden', false),
      skipOnTab: r.boolOr('skipOnTab', false),
      plain: r.boolOr('plain', false),
      dimOf: r.optString('dimOf'),
      subcontoKindsOf: r.optString('subcontoKindsOf'),
      analyticTypes: r.boolOr('analyticTypes', false),
      enumSource: r.optString('enumSource'),
      codeOf: r.optString('codeOf'),
      multiple: r.boolOr('multiple', false),
      semantic: FieldSemantic.parse(json['semantic']),
      constraints: switch (r.optMap('constraints')) {
        final JsonMap m => FieldConstraints.fromJson(m),
        null => FieldConstraints.none,
      },
      check: FieldCheck.parse(json['check']),
      computed: r.boolOr('computed', false),
      service: r.boolOr('service', false),
      role: FieldRole.parse(json['role']),
      summary: r.boolOr('summary', false),
      key: r.boolOr('key', false),
      exclusive: r.boolOr('exclusive', false),
      facet: r.optString('facet'),
      currencyOf: r.optString('currencyOf'),
      unitOf: r.optString('unitOf'),
      requiredWhen: Condition.optFrom(r, 'requiredWhen'),
      readOnlyWhen: Condition.optFrom(r, 'readOnlyWhen'),
      parts: _fields(r, 'parts'),
      party: PartyMeta.optFrom(json),
      applies: ProfileCondition.optFrom(r, 'applies'),
      wordings: [
        for (final w in r.mapList('wordings')) FieldWording.fromJson(w),
      ],
    );
  }

  final String name;
  final String label;
  final FieldKind kind;
  final bool required;
  final bool readOnly;
  final String? refType;

  /// The item type the field chooses from within the subtyped catalog [refType]
  /// (`analytic_object` of the type «Проєкт»): pickers list and create only
  /// items of that type (`catalog.list {subtype}`, `catalog.new {subtype}`).
  /// The field of an analytics value ([AnalyticsField.valueField]) sets it.
  final String? subtype;

  /// [RefKind.document] when the reference points to a document of type
  /// [refType] (or to any document when [refType] is `document`); `null`
  /// for catalog references.
  final RefKind? refKind;
  final List<EnumValue> enumValues;
  final Object? defaultValue;
  final String? hint;

  /// The error of the required field left blank, instead of «Не заповнено поле
  /// «…»»: the opening balances ask for the amount «або 0».
  final String? blankText;
  final SubcontoOf? subcontoOf;

  /// Name of the field holding a subconto kind (`meta.subcontoKinds` code)
  /// that defines the reference type of this field.
  final String? refTypeOf;

  /// Choice parameters (1C «параметри вибору»): conditions on the values the
  /// picker offers. The server resolves them (`catalog.list {choice}`); the
  /// client only shows them and never evaluates them itself.
  final List<ChoiceParamMeta> choice;

  /// When this field is blank and the source field gets a value, the server
  /// fills it from an attribute of that object (`doc.recalculate {changed}`).
  final List<FillFromMeta> fillFrom;

  /// A derived field: the server derives its value from [DeriveMeta.from] until
  /// the accountant changes it by hand, which puts its name in `manualFields`
  /// of the map that holds it. The client derives nothing; it shows the mark
  /// «Змінено вручну».
  final DeriveMeta? derive;

  /// Whether the derived field was changed by hand in [values] (the header,
  /// the card data or a row that holds it).
  bool isManual(JsonMap values) {
    if (derive == null) return false;
    final marks = values[manualFieldsKey];
    return marks is List && marks.contains(name);
  }

  /// Whether the server fills in the blank field when it has exactly one
  /// candidate.
  final bool autoFill;

  /// The form shows the field only while another field of the same form (header
  /// or the same table row) has one of the given values.
  final Condition? visibleWhen;

  // The flags of the first model, as the server still sends them. The
  // semantic attributes supersede them: see [hidden], [skipOnTab], [plain].
  final bool _hidden;
  final bool _skipOnTab;
  final bool _plain;

  /// What the value means (`semantic`): IBAN, a year, a percent… The
  /// renderer picks the editor and the formatting by it.
  final FieldSemantic? semantic;

  /// A secret typed into a client dialog (a password, a token), so the input is
  /// masked. Client-only: fields of the client's own dialogs carry it, and the
  /// server never sends it (it is not a [FieldSemantic]).
  final bool masked;

  /// Limits of the value (`constraints`); [FieldConstraints.none] without
  /// them.
  final FieldConstraints constraints;

  /// Check-digit validation the server runs as a warning (`check`).
  final FieldCheck? check;

  /// The server fills the value (`doc.recalculate`, `doc.new`, fill
  /// commands): calculated columns, amounts and quantities for reading.
  final bool computed;

  /// A service field: stored and returned, never shown or printed.
  final bool service;

  /// Which standard requisite of a document this field is (`role`).
  final FieldRole? role;

  /// The field characterizes an item in a list and in a picker (the ЄДРПОУ
  /// of a counterparty, the unit of an item).
  final bool summary;

  /// A server search key (`#[field(key)]`): the server filters lists by this
  /// field (`catalog.list {dataIn}`, `doc.list {where}`), and rejects filtering
  /// by a field without it.
  final bool key;

  /// A yes/no table column that can be set in one row at most (`exclusive`):
  /// setting it in one row clears it in the others, like a radio button
  /// («Основний» among the kinds of activity: one main КВЕД).
  final bool exclusive;

  /// A semantic group of requisites («Оплата»); the client decides the layout.
  final String? facet;

  /// For an amount in a currency: the field of the same form that holds that
  /// currency.
  final String? currencyOf;

  /// The field is a quantity in the unit held by this field of the same form.
  final String? unitOf;

  /// The field is required while the condition holds (if the field is visible);
  /// the instance gets the result in `fieldStates.<field>.required`.
  final Condition? requiredWhen;

  /// The field cannot be changed while the condition holds on the SAVED version
  /// of the object, which only the server can tell
  /// (`fieldStates.<field>.readOnly`).
  final Condition? readOnlyWhen;

  /// The value is a list of values of this kind (a quick «in the list»
  /// filter of a report variant).
  final bool multiple;

  /// The parts of a [FieldKind.composite] value, in order: ordinary fields
  /// edited in the dialog of the field (for an address: the postal code, the
  /// region… the apartment). Empty for every other kind.
  final List<FieldMeta> parts;

  /// The field holds a party of the document and its role (`x-party` /
  /// `party`); `null` if it is not a party, or with an older server.
  final PartyMeta? party;

  /// The organizations the field applies to (`applies`); `null` means all. An
  /// instance reports this in `fieldStates.<field>.visible`; the wizard of a
  /// new organization evaluates it against its draft.
  final ProfileCondition? applies;

  /// The field's wordings by organization profile (`wordings`): the first whose
  /// condition holds gives the label and the hint; if none does, those of the
  /// field apply. An instance already has the chosen ones in
  /// `fieldStates.<field>.label` / `.help`; the wizard of a new organization
  /// chooses them for its draft ([wordedFor]).
  final List<FieldWording> wordings;

  /// Whether the field applies to an organization whose profile has [flags]
  /// ([applies]).
  bool appliesTo(Set<ProfileFlag> flags) => applies?.holds(flags) ?? true;

  /// This field with the label and the hint of the first wording whose
  /// condition holds for the profile [flags] ([wordings]); the field itself if
  /// none does.
  FieldMeta wordedFor(Set<ProfileFlag> flags) {
    for (final w in wordings) {
      if (w.when.holds(flags)) {
        return copyWith(label: w.label, hint: w.hint);
      }
    }
    return this;
  }

  /// The field as the form shows it for [values] (the header or a row of the
  /// document). A party whose role follows the operation
  /// ([PartyMeta.followsOperation], «Контрагент» of a money document) is
  /// labelled with the role of the instance (`<field>$role$`: «Постачальник»,
  /// «Покупець»), as BAS relabels the field with the operation. A field with a
  /// declared role keeps its own label, which already names the role.
  FieldMeta labelledByRoleIn(JsonMap values) {
    if (!(party?.followsOperation ?? false)) return this;
    final role = partyRoleLabelIn(values, name);
    return role == null || role == label ? this : copyWith(label: role);
  }

  /// A service field, stored and returned but never shown on the form:
  /// [service], or the server's older `hidden` flag.
  bool get hidden => service || _hidden;

  /// A column of a table part that Tab skips: the server computes it
  /// ([computed]), or the older `skipOnTab` flag says so.
  bool get skipOnTab => computed || _skipOnTab;

  /// A number shown without thousands separators, such as a year («2012», not
  /// «2 012») or a numeric code: a number with [semantic] `YEAR` / `CODE`, or
  /// the server's older `plain` flag.
  bool get plain =>
      _plain ||
      (kind.isNumeric &&
          (semantic == FieldSemantic.year || semantic == FieldSemantic.code));

  /// For an `enum` of register dimensions: the name of the field holding the
  /// register whose dimensions are the allowed values (`meta.registers`).
  final String? dimOf;

  /// For an `enum` of subconto kinds («Деталізація» of a report): the name of
  /// the account field whose subconto kinds are the allowed values, in the
  /// order of the account; all kinds while the account is empty.
  final String? subcontoKindsOf;

  /// An `enum` of analytic types: `enumValues` holds the types of the build
  /// (the subconto kinds, «Об'єкт витрат», the types of the modules), and the
  /// client adds the organization's types on the report's date
  /// (`analytics.field.list`, the user's `user.t<n>`). With [subcontoKindsOf],
  /// it is a level of «Деталізація» that reads any of them.
  final bool analyticTypes;

  /// Where the server took `enumValues` from (`registers`).
  final String? enumSource;

  /// For a `string` field holding the code of an item of this catalog type (the
  /// timesheet letter code from `hr.time_code`): F4 and typing open the catalog
  /// picker, and the chosen item's `code` becomes the value.
  final String? codeOf;

  /// The reference type depends on other values of the form.
  bool get isDependent => subcontoOf != null || refTypeOf != null;

  /// Whether the form shows the field for its current [values] (header, table
  /// row, catalog `data` or report params): it is not [hidden] and the
  /// [visibleWhen] condition holds.
  bool isVisibleIn(JsonMap values) =>
      !hidden && (visibleWhen?.holdsIn(values) ?? true);

  /// Whether the form requires the field for its current [values]: it is
  /// [required], or [requiredWhen] holds (for a cell, checked over its [row]
  /// first, then the header). The server's `fieldStates` have the final say
  /// (`FieldStates.viewOf`).
  bool isRequiredIn(JsonMap values, {JsonMap? row, Set<String>? rowFields}) =>
      required ||
      (requiredWhen?.holdsIn(values, row: row, rowFields: rowFields) ?? false);

  /// There are soft choice conditions that «Показати всі» can lift.
  bool get hasSoftChoice => choice.any((c) => !c.strict);

  /// Whether the field may hold a group of a hierarchical catalog: it declares
  /// `$isGroup` with `true` among the values (`$isGroup ∈ {true, false}` means
  /// a group or an item, 1С «Выбор групп и элементов»; `$isGroup = true` means
  /// a group). Its pickers keep the groups the server lists by the choice of
  /// the field; any other field offers items only.
  bool get choosesGroups => choice.any(
    (c) =>
        c.param == r'$isGroup' &&
        !c.negate &&
        switch (c.value) {
          final List<Object?> values => values.contains(true),
          final Object? value => value == true,
        },
  );

  /// Copy with the reference type resolved (subconto fields), the field
  /// locked or relabelled.
  FieldMeta copyWith({
    String? name,
    String? refType,
    String? subtype,
    RefKind? refKind,
    bool? readOnly,
    bool? required,
    String? label,
    String? hint,
    Condition? visibleWhen,
  }) => FieldMeta(
    name: name ?? this.name,
    label: label ?? this.label,
    kind: kind,
    required: required ?? this.required,
    readOnly: readOnly ?? this.readOnly,
    refType: refType ?? this.refType,
    subtype: subtype ?? this.subtype,
    refKind: refKind ?? this.refKind,
    enumValues: enumValues,
    defaultValue: defaultValue,
    hint: hint ?? this.hint,
    blankText: blankText,
    subcontoOf: subcontoOf,
    refTypeOf: refTypeOf,
    choice: choice,
    fillFrom: fillFrom,
    derive: derive,
    autoFill: autoFill,
    visibleWhen: visibleWhen ?? this.visibleWhen,
    hidden: _hidden,
    skipOnTab: _skipOnTab,
    plain: _plain,
    dimOf: dimOf,
    subcontoKindsOf: subcontoKindsOf,
    analyticTypes: analyticTypes,
    enumSource: enumSource,
    codeOf: codeOf,
    multiple: multiple,
    semantic: semantic,
    masked: masked,
    constraints: constraints,
    check: check,
    computed: computed,
    service: service,
    role: role,
    summary: summary,
    key: key,
    exclusive: exclusive,
    facet: facet,
    currencyOf: currencyOf,
    unitOf: unitOf,
    requiredWhen: requiredWhen,
    readOnlyWhen: readOnlyWhen,
    parts: parts,
    party: party,
    applies: applies,
    wordings: wordings,
  );

  /// Resolves a subconto field against the account selected in [data]: its
  /// reference type becomes the account's subconto kind at [SubcontoOf.index]
  /// (mapped through [kinds], `meta.subcontoKinds`); without such a subconto
  /// the field is read-only. A kind without a catalog (`settlement_document`)
  /// refers to any document.
  FieldMeta resolveFor(
    JsonMap data,
    Map<String, AccountMeta> accounts, [
    Map<String, SubcontoKind> kinds = const {},
  ]) {
    final kindField = refTypeOf;
    if (kindField != null) {
      final code = data[kindField]?.toString();
      if (code == null || code.isEmpty) return copyWith(readOnly: true);
      return _withKind(code, kinds);
    }
    final s = subcontoOf;
    if (s == null) return this;
    final account = accounts[data[s.accountField]?.toString()];
    final codes = account?.subconto ?? const <String>[];
    if (s.index < 1 || s.index > codes.length) {
      return copyWith(readOnly: true);
    }
    return _withKind(codes[s.index - 1], kinds);
  }

  /// The field of the subconto kind [code]: its catalog (or any document), with
  /// the name of the kind after the field label («Субконто 1: Контрагенти»), as
  /// the parameters of a report show it, so that «Інше списання» does not show
  /// just «Субконто 1», «Субконто 2».
  FieldMeta _withKind(String code, Map<String, SubcontoKind> kinds) {
    final kind = kinds[code];
    if (kind == null) return copyWith(refType: code);
    final catalog = kind.refType;
    final named = '$label: ${kind.label}';
    return catalog == null
        ? copyWith(
            refType: anyDocumentRef,
            refKind: documentRefKind,
            label: named,
          )
        : copyWith(refType: catalog, label: named);
  }

  /// Those of [fields] whose reference type follows the field [name]; their
  /// values become meaningless when [name] changes.
  static Iterable<FieldMeta> dependentsOf(
    Iterable<FieldMeta> fields,
    String name,
  ) => fields.where(
    (f) => f.refTypeOf == name || f.subcontoOf?.accountField == name,
  );

  /// Those of [fields] whose choice conditions or `fillFrom` read the field
  /// [name]; the server may clear or fill them when [name] changes. Only a hint
  /// for a fallback with an older server: the decision itself belongs to
  /// `choice.links.calculate` / `doc.recalculate {changed}`.
  static Iterable<FieldMeta> choiceDependentsOf(
    Iterable<FieldMeta> fields,
    String name,
  ) => fields.where(
    (f) =>
        f.name != name &&
        (f.choice.any((c) => c.sourceFields.contains(name)) ||
            f.fillFrom.any((r) => r.field == name)),
  );

  /// `refType` of a reference to a document of any type.
  static const anyDocumentRef = 'document';

  /// `refKind` of references to documents.
  static const documentRefKind = RefKind.document;

  /// The field references a document (picked from `doc.list`), not a
  /// catalog item.
  bool get isDocumentRef =>
      kind == FieldKind.ref &&
      (refKind == documentRefKind || refType == anyDocumentRef);

  /// Key holding the textual representation of a reference value.
  String get reprKey => '$name\$';

  String? enumLabel(Object? value) {
    if (value == null) return null;
    for (final e in enumValues) {
      if (e.value == value.toString()) return e.label;
    }
    return value.toString();
  }

  JsonMap toJson() => {
    'name': name,
    'label': label,
    'kind': kind.wire,
    'required': required,
    'readOnly': readOnly,
    if (refType != null) 'refType': refType,
    if (subtype != null) 'subtype': subtype,
    'refKind': ?refKind?.wire,
    if (enumValues.isNotEmpty)
      'enumValues': [for (final e in enumValues) e.toJson()],
    if (defaultValue != null) 'default': defaultValue,
    if (hint != null) 'hint': hint,
    if (subcontoOf != null) 'subcontoOf': subcontoOf!.toJson(),
    if (refTypeOf != null) 'refTypeOf': refTypeOf,
    if (choice.isNotEmpty) 'choice': [for (final c in choice) c.toJson()],
    if (fillFrom.isNotEmpty) 'fillFrom': [for (final f in fillFrom) f.toJson()],
    if (derive != null) 'derive': derive!.toJson(),
    if (autoFill) 'autoFill': true,
    if (visibleWhen != null) 'visibleWhen': visibleWhen!.toJson(),
    if (_hidden) 'hidden': true,
    if (_skipOnTab) 'skipOnTab': true,
    if (_plain) 'plain': true,
    if (dimOf != null) 'dimOf': dimOf,
    if (subcontoKindsOf != null) 'subcontoKindsOf': subcontoKindsOf,
    if (analyticTypes) 'analyticTypes': true,
    if (enumSource != null) 'enumSource': enumSource,
    if (codeOf != null) 'codeOf': codeOf,
    if (multiple) 'multiple': true,
    if (semantic != null) 'semantic': semantic!.wire,
    if (!constraints.isEmpty) 'constraints': constraints.toJson(),
    if (check != null) 'check': check!.wire,
    if (computed) 'computed': true,
    if (service) 'service': true,
    if (role != null) 'role': role!.wire,
    if (summary) 'summary': true,
    if (key) 'key': true,
    if (exclusive) 'exclusive': true,
    if (facet != null) 'facet': facet,
    if (currencyOf != null) 'currencyOf': currencyOf,
    if (unitOf != null) 'unitOf': unitOf,
    if (requiredWhen != null) 'requiredWhen': requiredWhen!.toJson(),
    if (readOnlyWhen != null) 'readOnlyWhen': readOnlyWhen!.toJson(),
    if (parts.isNotEmpty) 'parts': [for (final p in parts) p.toJson()],
    if (party != null) 'party': party!.toJson(),
  };
}

List<FieldMeta> _fields(JsonReader r, String key) => [
  for (final f in r.mapList(key)) FieldMeta.fromJson(f),
];

/// Files attached to the objects of a type (`attachments` of a catalog or a
/// document type): the type shows the tab «Файли».
class AttachmentsMeta {
  const AttachmentsMeta({this.inDocuments, this.fromFields = const []});

  static AttachmentsMeta? fromJsonOrNull(Object? json) => switch (json) {
    final Map<String, Object?> m => AttachmentsMeta(
      inDocuments: JsonReader(m).optString('inDocuments'),
      fromFields: JsonReader(m).stringList('fromFields'),
    ),
    _ => null,
  };

  /// A catalog: the documents that reference an item show its files with
  /// this label («з договору»).
  final String? inDocuments;

  /// For a document: the header fields whose items bring their files with them.
  final List<String> fromFields;
}

/// The owner of the items of a subordinate catalog (`CatalogTypeMeta.owner`): a
/// contract belongs to a counterparty, a bank account to an organization or a
/// counterparty.
class OwnerMeta {
  const OwnerMeta({required this.field, this.types = const []});

  factory OwnerMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return OwnerMeta(
      field: r.requireString('field'),
      types: r.stringList('types'),
    );
  }

  /// The item's data field that references the owner.
  final String field;

  /// Catalog types the owner may be.
  final List<String> types;
}

/// A related object of a document or catalog type (`related`): reverse
/// references («Договори» on a counterparty card), the register movements
/// of a document, a report about this object.
class RelatedMeta {
  const RelatedMeta({
    required this.kind,
    required this.label,
    this.type,
    this.field,
    this.code,
    this.param,
  });

  /// Related links of [json] under [key]; a link of a kind this client does
  /// not know (a newer server) is left out.
  static List<RelatedMeta> listFrom(JsonReader r, String key) => [
    for (final j in r.mapList(key))
      if (RelatedKind.parse(j['kind']) case final kind?)
        RelatedMeta(
          kind: kind,
          label: JsonReader(j).stringOr('label', ''),
          type: JsonReader(j).optString('type'),
          field: JsonReader(j).optString('field'),
          code: JsonReader(j).optString('code'),
          param: JsonReader(j).optString('param'),
        ),
  ];

  final RelatedKind kind;
  final String label;

  /// Catalog or document type ([RelatedKind.catalog], [RelatedKind.document]).
  final String? type;

  /// The field of [type] that references this object.
  final String? field;

  /// Register or report code ([RelatedKind.register], [RelatedKind.report]).
  final String? code;

  /// The report parameter that receives this object.
  final String? param;
}

class CatalogTypeMeta {
  const CatalogTypeMeta({
    required this.code,
    required this.label,
    required this.labelPlural,
    this.hierarchical = false,
    this.subtyped = false,
    this.orgScoped = false,
    this.module = '',
    this.fields = const [],
    this.livrItem,
    this.livrGroup,
    this.creatable = true,
    this.nameComputed = false,
    this.nameOptional = false,
    this.nameHint,
    String? codeLabel,
    String? nameLabel,
    this.nameFillFrom = const [],
    this.tables = const [],
    this.searchBy = const [],
    this.quick = const [],
    this.presentation,
    this.owner,
    this.related = const [],
    this.actions = const [],
    this.internalCodes = false,
    this.attachments,
    this.capabilities = const [],
  }) : codeLabel = codeLabel ?? defaultCodeLabel,
       nameLabel = nameLabel ?? defaultNameLabel;

  /// The default label of the standard field `code`, used when the type gives
  /// none.
  static const defaultCodeLabel = 'Код';

  /// The default label of the standard field `name`, used when the type gives
  /// none.
  static const defaultNameLabel = 'Назва';

  factory CatalogTypeMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    final label = r.stringOr('label', code);
    return CatalogTypeMeta(
      code: code,
      label: label,
      labelPlural: r.stringOr('labelPlural', label),
      hierarchical: r.boolOr('hierarchical', false),
      subtyped: r.boolOr('subtyped', false),
      orgScoped: r.boolOr('orgScoped', false),
      module: r.stringOr('module', ''),
      fields: _fields(r, 'fields'),
      livrItem: _livr(json, 'item'),
      livrGroup: _livr(json, 'group'),
      creatable: r.boolOr('creatable', true),
      nameComputed: r.boolOr('nameComputed', false),
      nameOptional: r.boolOr('nameOptional', false),
      nameHint: r.optString('nameHint'),
      codeLabel: r.optString('codeLabel'),
      nameLabel: r.optString('nameLabel'),
      nameFillFrom: [
        for (final f in r.mapList('nameFillFrom')) FillFromMeta.fromJson(f),
      ],
      tables: [for (final t in r.mapList('tables')) TableMeta.fromJson(t)],
      searchBy: r.stringList('searchBy'),
      quick: r.stringList('quick'),
      presentation: r.optString('presentation'),
      owner: switch (r.optMap('owner')) {
        final JsonMap m => OwnerMeta.fromJson(m),
        null => null,
      },
      related: RelatedMeta.listFrom(r, 'related'),
      actions: CommandMeta.listFrom(r, 'actions'),
      internalCodes: r.boolOr('internalCodes', false),
      attachments: AttachmentsMeta.fromJsonOrNull(json['attachments']),
      capabilities: r.stringList('capabilities'),
    );
  }

  /// The items can have attached files (the tab «Файли»); `null` if not.
  final AttachmentsMeta? attachments;

  /// The capabilities the catalog provides (`Cap` of the engine): a field of
  /// another module refers to it by capability, not by code.
  final List<String> capabilities;

  /// The item codes are program identifiers (`fx_loss`), not requisites the
  /// accountant enters: lists and pickers have no «Код» column, but search by
  /// code still works.
  final bool internalCodes;

  /// What the user's typed text is searched in, in order (`code`, `name`, a
  /// data field): «введення за рядком» of 1С.
  final List<String> searchBy;

  /// The fields of the quick card of a new item, as the server declares them:
  /// `code`, `name` and the fields of the card ([isQuickField]).
  final List<String> quick;

  /// Template of an item's display text (`{code} {name}`); `null` means the
  /// name.
  final String? presentation;

  /// The owner of the items of a subordinate catalog.
  final OwnerMeta? owner;

  /// Related objects: subordinate catalogs, documents, registers, reports.
  final List<RelatedMeta> related;

  /// The type's commands as data: the standard ones (`create`, `edit`,
  /// `markDeletion`, `print`) and the module's own.
  final List<CommandMeta> actions;

  /// The command [id] of the type, `null` when it has none.
  CommandMeta? action(String id) => _commandOf(actions, id);

  /// Fields that characterize an item in a list and in a picker
  /// ([FieldMeta.summary]), in the order of the metadata.
  List<FieldMeta> get summaryFields => [
    for (final f in fields)
      if (f.summary) f,
  ];

  final String code;
  final String label;
  final String labelPlural;
  final bool hierarchical;

  /// An item names its type within the catalog in `subtype` (`catalog.save`,
  /// `catalog.list`): the objects of an analytics type.
  final bool subtyped;
  final bool orgScoped;

  /// A new item can be created right from a picker («Створити», Ins);
  /// `false` for organizations, tax offices and other classifiers.
  final bool creatable;

  /// On save the server composes the name from the card fields («Фізична особа»
  /// → «Прізвище Ім'я По батькові»), so the form does not ask for it.
  final bool nameComputed;

  /// The name may be left blank (`nameOptional`): the server composes it on
  /// save from the card fields («Гіг-контракт № 12 від 01.11.2026»), and keeps
  /// a typed one. It is not required and has [nameHint] under it.
  final bool nameOptional;

  /// Tells the accountant where the computed name comes from; `null` if there
  /// is no hint.
  final String? nameHint;

  /// The label of the standard field `code` (`codeLabel`), naming what the
  /// items keep there, such as an employee's «Табельний номер» or «Код КВЕД»;
  /// «Код» if the server gives none. The card, the columns of the list and
  /// picker and the check messages use it to name the field.
  final String codeLabel;

  /// The label of the standard field `name` (`nameLabel`): «Прізвище, ім'я, по
  /// батькові» for an individual and an employee; «Назва» if none.
  final String nameLabel;

  /// Where the server takes a blank name from (`nameFillFrom`: an employee's
  /// full name from the chosen individual). Only a hint here: the name arrives
  /// with the links of the choice (`choice.links.calculate`, path `name`).
  final List<FillFromMeta> nameFillFrom;

  /// Module that defined the type (`engine`, `cash`, …).
  final String module;
  final List<FieldMeta> fields;

  /// LIVR schema of an element (`livr.item` of `meta.catalogTypes`): the
  /// formats of the data fields, the required ones and the name required.
  /// `null` with an older server.
  final JsonMap? livrItem;

  /// LIVR schema of a group (`livr.group`): formats only.
  final JsonMap? livrGroup;

  /// The table parts of an item (`tables` of `meta.catalogTypes`: an
  /// individual's children, the materials of a BOM), stored in `data.<table>`
  /// as lists of rows and checked by the server row by row
  /// (`data.<table>[i].<f>`).
  final List<TableMeta> tables;

  TableMeta? table(String name) {
    for (final t in tables) {
      if (t.name == name) return t;
    }
    return null;
  }
}

/// `livr.<key>` of a metadata object, when the server publishes it.
JsonMap? _livr(JsonMap json, String key) {
  final livr = json['livr'];
  if (livr is! Map) return null;
  final schema = livr[key];
  return schema is Map ? asJsonMap(schema) : null;
}

CommandMeta? _commandOf(List<CommandMeta> actions, String id) {
  for (final a in actions) {
    if (a.id == id) return a;
  }
  return null;
}

/// A table whose rows are the cells of a matrix (`TableMeta.shape` of kind
/// `MATRIX`): a timesheet is employees × days, and a cell is a code with its
/// hours. The rows are stored, validated and sent as usual.
class MatrixShape {
  const MatrixShape({
    required this.rowsBy,
    required this.colsBy,
    required this.value,
    this.details = const [],
    this.colsFrom,
    this.multiple = false,
    this.rowColumns = const [],
    this.rowTotals = const [],
    this.colAttributes = const [],
    this.emphasis,
    this.valueTones = const {},
    this.rowsTable,
  });

  /// The boolean column attribute that shades the column when `false` (a day
  /// off in the calendar): the grid's only rule for a non-working column.
  static const workingAttribute = 'working';

  /// The row field whose values are the rows of the matrix.
  final String rowsBy;

  /// The row field whose values are the columns of the matrix.
  final String colsBy;

  /// The field shown in the cell.
  final String value;

  /// Other fields of the cell, shown or edited with the value.
  final List<String> details;

  /// The header field whose value defines the range of columns (a month gives
  /// its days); `null` means the columns are the values present in the rows.
  final String? colsFrom;

  /// A cell may hold several rows.
  final bool multiple;

  /// Row attributes shown as frozen columns next to the row name («Таб. №»);
  /// their values are in [MatrixInfo.rowInfo].
  final List<FieldMeta> rowColumns;

  /// The totals of a row the server computes (worked days and hours,
  /// absences), frozen after the columns; their values are
  /// [MatrixInfo.rowInfo].
  final List<FieldMeta> rowTotals;

  /// The attributes of a column (the norm of a day, a working day, a
  /// holiday); their values are [MatrixInfo.colInfo].
  final List<FieldMeta> colAttributes;

  /// The boolean field of a cell's row that, when `true`, shows the value in
  /// bold: a flag of a manual change. The grid sets it on what the accountant
  /// types or chooses in the dialog of a cell (not on a copy, F9); `null` if
  /// none.
  final String? emphasis;

  /// The tone of a value of [value] (`{"В": ValueTone.info}`: an absence).
  final Map<String, ValueTone> valueTones;

  /// A table part of the same form whose rows are the rows of the matrix by the
  /// same field [rowsBy] («Працівники» of the timesheet): removing a row of the
  /// matrix (Del on whole rows) removes its row there too; `null` if none.
  final String? rowsTable;

  /// Whether the document provides figures for the rows or columns
  /// ([MatrixInfo]).
  bool get hasInfo =>
      rowColumns.isNotEmpty || rowTotals.isNotEmpty || colAttributes.isNotEmpty;
}

/// The figures of a document matrix (`matrixInfo.<table>` of `doc.get`,
/// `doc.recalculate` and form commands), supplied by the server like
/// `fieldStates`: the matrix rows in grid order, each with its `rowsBy` value,
/// [MatrixShape.rowColumns] and [MatrixShape.rowTotals]; and the columns, each
/// with its `colsBy` value and [MatrixShape.colAttributes].
class MatrixInfo {
  const MatrixInfo({this.rowInfo = const [], this.colInfo = const []});

  factory MatrixInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return MatrixInfo(
      rowInfo: [for (final m in r.mapList('rowInfo')) deepCopyMap(m)],
      colInfo: [for (final m in r.mapList('colInfo')) deepCopyMap(m)],
    );
  }

  /// The `matrixInfo` of a document: the figures by table name.
  static Map<String, MatrixInfo> mapFrom(Object? json) {
    if (json is! Map) return const {};
    return {
      for (final e in asJsonMap(json, 'matrixInfo').entries)
        if (e.value is Map)
          e.key: MatrixInfo.fromJson(asJsonMap(e.value, e.key)),
    };
  }

  final List<JsonMap> rowInfo;
  final List<JsonMap> colInfo;
}

/// The data shape of a table part (`TableMeta.shape`): a list of rows or a
/// matrix. It describes meaning only; the client chooses the widget.
class TableShape {
  const TableShape.matrix(MatrixShape this.matrix);
  const TableShape._rows() : matrix = null;

  /// `{"kind": "ROWS"}`,
  /// `{"kind": "MATRIX", "rowsBy": …, "colsBy": …, "value": …}`. A missing,
  /// unknown or incomplete shape is a list of rows, since the rows are the same
  /// data in both shapes.
  factory TableShape.fromJson(JsonMap? json) {
    if (json == null) return rows;
    final r = JsonReader(json);
    if (r.optString('kind') != 'MATRIX') return rows;
    final rowsBy = r.optString('rowsBy');
    final colsBy = r.optString('colsBy');
    final value = r.optString('value');
    if (rowsBy == null || colsBy == null || value == null) return rows;
    return TableShape.matrix(
      MatrixShape(
        rowsBy: rowsBy,
        colsBy: colsBy,
        value: value,
        details: r.stringList('details'),
        colsFrom: r.optString('colsFrom'),
        multiple: r.boolOr('multiple', false),
        rowColumns: _fields(r, 'rowColumns'),
        rowTotals: _fields(r, 'rowTotals'),
        colAttributes: _fields(r, 'colAttributes'),
        emphasis: r.optString('emphasis'),
        valueTones: {
          for (final e in r.mapOr('valueTones').entries)
            e.key: ?ValueTone.parse(e.value),
        },
        rowsTable: r.optString('rowsTable'),
      ),
    );
  }

  /// A list of rows (every table unless described otherwise).
  static const rows = TableShape._rows();

  /// The matrix of a `MATRIX` shape; `null` for a list of rows.
  final MatrixShape? matrix;

  bool get isMatrix => matrix != null;
}

class TableMeta {
  const TableMeta({
    required this.name,
    required this.label,
    this.fields = const [],
    this.shape = TableShape.rows,
    this.applies,
    this.skipsBlankRows = false,
  });

  factory TableMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final name = r.requireString('name');
    return TableMeta(
      name: name,
      label: r.stringOr('label', name),
      fields: _fields(r, 'fields'),
      shape: TableShape.fromJson(r.optMap('shape')),
      applies: ProfileCondition.optFrom(r, 'applies'),
      skipsBlankRows: r.boolOr('skipsBlankRows', false),
    );
  }

  final String name;
  final String label;
  final List<FieldMeta> fields;

  /// The organizations the table part applies to (`applies`): the «ЄСВ за себе»
  /// table of a ФОП does not exist for a legal entity. An instance reports this
  /// in `fieldStates.<table>.visible`; `null` means every organization.
  final ProfileCondition? applies;

  /// The shape of the data: rows (the default) or a matrix.
  final TableShape shape;

  /// The rows left blank at the end (the one Ins adds) are not stored, so they
  /// are not checked either.
  final bool skipsBlankRows;

  FieldMeta? field(String name) {
    for (final f in fields) {
      if (f.name == name) return f;
    }
    return null;
  }
}

/// A module-specific command of a document form (`DocumentTypeMeta.commands`),
/// e.g. «Заповнити за обліковими залишками»: the client sends `{doc}` to
/// [method] and replaces the edited document with the returned one (like
/// `doc.recalculate`, nothing is saved).
class DocumentCommandMeta {
  const DocumentCommandMeta({
    required this.method,
    required this.label,
    this.hint,
    this.needs = const [],
    this.params = const [],
    this.onNew = false,
    this.onChange = const [],
  });

  factory DocumentCommandMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final method = r.requireString('method');
    return DocumentCommandMeta(
      method: method,
      label: r.stringOr('label', method),
      hint: r.optString('hint'),
      needs: r.stringList('needs'),
      params: [for (final p in r.mapList('params')) FieldMeta.fromJson(p)],
      onNew: r.boolOr('onNew', false),
      onChange: r.stringList('onChange'),
    );
  }

  final String method;
  final String label;
  final String? hint;

  /// Header fields that must be filled before the command can run.
  final List<String> needs;

  /// What the command asks for before it runs ([CommandMeta.params]).
  final List<FieldMeta> params;

  /// The form runs the command itself on a new draft right after opening it:
  /// what needs the history of the books is filled by this separate request,
  /// not by `doc.new`, which is an interactive read.
  final bool onNew;

  /// Paths (`date`, a header field) whose accepted change makes the form run
  /// the command itself, right after the recalculation that reported the change
  /// to the server, so that whatever the type computes from the history of the
  /// books over these fields follows them.
  final List<String> onChange;
}

class DocumentTypeMeta {
  const DocumentTypeMeta({
    required this.code,
    required this.label,
    required this.labelPlural,
    this.module = '',
    this.fields = const [],
    this.tables = const [],
    this.basedOn = const [],
    this.postable = true,
    this.movements = TypeMovements.records,
    this.printable = false,
    this.system = false,
    this.numberPrefix = '',
    this.totalLabels = const {},
    this.commands = const [],
    this.printForms = const [],
    this.livrSave,
    this.livrPost,
    this.standardFields = const [],
    this.related = const [],
    this.actions = const [],
    this.capabilities = const [],
    this.hryvniaOnly = false,
    this.datedByBase = false,
    this.attachments,
    this.totalLabelList = const [],
    this.costColumns = const [],
  });

  factory DocumentTypeMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    final label = r.stringOr('label', code);
    return DocumentTypeMeta(
      code: code,
      label: label,
      labelPlural: r.stringOr('labelPlural', label),
      module: r.stringOr('module', ''),
      fields: _fields(r, 'fields'),
      tables: [for (final t in r.mapList('tables')) TableMeta.fromJson(t)],
      basedOn: r.stringList('basedOn'),
      postable: r.boolOr('postable', true),
      movements:
          TypeMovements.parse(json['movements']) ?? TypeMovements.records,
      printable: r.boolOr('printable', false),
      system: r.boolOr('system', false),
      numberPrefix: r.stringOr('numberPrefix', ''),
      totalLabels: {
        for (final t in r.mapList('totals'))
          if (JsonReader(t).optString('key') case final key?
              when key.isNotEmpty)
            key: JsonReader(t).stringOr('label', key),
      },
      commands: [
        for (final c in r.mapList('commands')) DocumentCommandMeta.fromJson(c),
      ],
      printForms: PrintFormMeta.listFrom(r, 'printForms'),
      livrSave: _livr(json, 'save'),
      livrPost: _livr(json, 'post'),
      standardFields: _fields(r, 'standardFields'),
      related: RelatedMeta.listFrom(r, 'related'),
      actions: CommandMeta.listFrom(r, 'actions'),
      capabilities: r.stringList('capabilities'),
      hryvniaOnly: r.boolOr('hryvniaOnly', false),
      datedByBase: r.boolOr('datedByBase', false),
      attachments: AttachmentsMeta.fromJsonOrNull(json['attachments']),
      totalLabelList: [
        for (final t in r.mapList('totalLabels')) TotalLabelMeta.fromJson(t),
      ],
      costColumns: [
        for (final c in r.mapList('costColumns')) CostColumnMeta.fromJson(c),
      ],
    );
  }

  /// The type's cost columns (`costColumns`): a posted document shows the cost
  /// of its entries, a draft the estimate from its fill, with the figures
  /// marked «орієнтовно».
  final List<CostColumnMeta> costColumns;

  /// Whether the total [key] is the sum of a cost column (an estimate in a
  /// draft).
  bool isCostTotal(String key) => costColumns.any((c) => c.total == key);

  /// The labels of all totals the document fills (`totalLabels`), with the
  /// figure a total repeats: they label the totals line of the form
  /// (`document_totals.dart`).
  final List<TotalLabelMeta> totalLabelList;

  /// The documents can have attached files (the tab «Файли»), and show those of
  /// the items in [AttachmentsMeta.fromFields] (the contract); `null` if none.
  final AttachmentsMeta? attachments;

  final String code;
  final String label;
  final String labelPlural;
  final String module;

  /// The standard requisites every document has outside the header (`number`,
  /// `date`, `org`, `comment`), with their roles. Empty with an older server.
  final List<FieldMeta> standardFields;

  /// Related objects: documents entered on this one, the registers it
  /// moves, reports about it.
  final List<RelatedMeta> related;

  /// Commands of the type as data: the standard ones (`create`, `copy`,
  /// `edit`, `markDeletion`, `post`, `unpost`, `print`) and the form
  /// commands of [commands] (their id is the method).
  final List<CommandMeta> actions;

  /// What the document is in accounting terms (`UPPER_SNAKE` codes the
  /// modules declare: `VAT_FIRST_EVENT_CUSTOMER`).
  final List<String> capabilities;

  /// The document's amounts are always in hryvnias, regardless of the currency
  /// of its contract (tax documents).
  final bool hryvniaOnly;

  /// A document entered «на підставі» takes its date from its base document,
  /// not from the working period: a customs declaration takes the date of the
  /// receipt (the customs value is at the NBU rate on the day of the
  /// declaration).
  final bool datedByBase;

  /// The command [id] of the type, `null` when it has none.
  CommandMeta? action(String id) => _commandOf(actions, id);

  bool hasCapability(String code) => capabilities.contains(code);

  /// The header field [name], `null` when the type has none.
  FieldMeta? field(String name) {
    for (final f in fields) {
      if (f.name == name) return f;
    }
    return null;
  }

  /// The requisite with the [role]: a standard one ([standardFields]) or a
  /// header field. Each role occurs at most once on a form.
  FieldMeta? fieldByRole(FieldRole role) {
    for (final f in standardFields.followedBy(fields)) {
      if (f.role == role) return f;
    }
    return null;
  }

  /// The header field holding the deal's party, the one the document settles
  /// with (`x-party.settles`). With an older server, which has no roles, it is
  /// the type's «Контрагент» requisite ([FieldRole.counterparty]), otherwise
  /// the field [dealPartyField]. `null` if the document has no such party (a
  /// payroll, an order).
  FieldMeta? get settlingParty {
    for (final f in fields) {
      if (f.party?.settles ?? false) return f;
    }
    return fieldByRole(FieldRole.counterparty) ?? field(dealPartyField);
  }

  /// All party fields of the type: those of the header ([table] `null`), then
  /// of the tables in their order. Empty with an older server.
  Iterable<({String? table, FieldMeta field})> get partyFields sync* {
    for (final f in fields) {
      if (f.party != null) yield (table: null, field: f);
    }
    for (final t in tables) {
      for (final f in t.fields) {
        if (f.party != null) yield (table: t.name, field: f);
      }
    }
  }

  /// LIVR schema of the document object for saving (`livr.save` of
  /// `meta.documentTypes`: the formats of the fields). `null` with an older
  /// server.
  final JsonMap? livrSave;

  /// LIVR schema for posting (`livr.post`): formats and required fields.
  final JsonMap? livrPost;

  /// Labels of the document totals, if the server describes them (the optional
  /// `totals: [{key, label}]`). They take precedence over labels that depend on
  /// the state of the document; every other total is labelled by
  /// [totalLabelList].
  final Map<String, String> totalLabels;

  /// Header fields.
  final List<FieldMeta> fields;
  final List<TableMeta> tables;

  /// Source document types this type can be "entered on the basis of".
  final List<String> basedOn;
  final bool postable;

  /// What a posted document of this type leaves in the books: a type with
  /// [TypeMovements.none] (a declaration, a staff order) never has entries or
  /// movements, and its form shows the entries panel folded.
  final TypeMovements movements;
  final bool printable;

  /// Service document written by the server (e.g. `month_closing`): it is
  /// not offered for creation and cannot be edited, posted or copied.
  final bool system;

  /// Number prefix (`РН`, `ПН`, …).
  final String numberPrefix;

  /// Module-specific form commands (toolbar buttons).
  final List<DocumentCommandMeta> commands;

  /// Print forms of the type in menu order (own forms first, then the
  /// generic one); exactly one of them is the default.
  final List<PrintFormMeta> printForms;

  /// Users can create, edit and post documents of this type.
  bool get editable => !system;

  TableMeta? table(String name) {
    for (final t in tables) {
      if (t.name == name) return t;
    }
    return null;
  }
}

class ReportMeta {
  const ReportMeta({
    required this.code,
    required this.label,
    this.module = '',
    this.params = const [],
    this.printForms = const [],
    this.sortable = true,
    this.registerForm = false,
    this.drillOnly = false,
  });

  factory ReportMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    return ReportMeta(
      code: code,
      label: r.stringOr('label', code),
      module: r.stringOr('module', ''),
      params: _fields(r, 'params'),
      printForms: PrintFormMeta.listFrom(r, 'printForms'),
      sortable: r.boolOr('sortable', true),
      registerForm: r.boolOr('registerForm', false),
      drillOnly: r.boolOr('drillOnly', false),
    );
  }

  /// The report opens only from another report (a drill-down target): it has
  /// no place in the menu and no entry in the list of reports.
  final bool drillOnly;

  /// An accounting register (наказ МФУ № 356): its PDF and XLSX carry the
  /// requisites and signatures of a register.
  final bool registerForm;

  final String code;
  final String label;
  final String module;
  final List<FieldMeta> params;

  /// Rows may be re-sorted by a column click; chronological reports
  /// (`account_card`, `cash.book`, …) send `sortable: false`.
  final bool sortable;

  /// Print forms of the report (own forms first, then the generic one).
  final List<PrintFormMeta> printForms;
}

/// A language a print form prints in (`languages: [{value, label}]` of
/// `print.form.list`): `UK`, `EN`, `UK_EN` and its name.
class PrintLanguageOption {
  const PrintLanguageOption({required this.value, required this.label});

  factory PrintLanguageOption.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final value = r.requireString('value');
    return PrintLanguageOption(value: value, label: r.stringOr('label', value));
  }

  final String value;
  final String label;

  JsonMap toJson() => {'value': value, 'label': label};
}

/// A print form available for a document type or a report
/// (`printForms: [{code, label, default, languages?, language?}]`,
/// `print.form.list`).
class PrintFormMeta {
  const PrintFormMeta({
    required this.code,
    required this.label,
    this.isDefault = false,
    this.languages = const [],
    this.language,
  });

  factory PrintFormMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    return PrintFormMeta(
      code: code,
      label: r.stringOr('label', code),
      isDefault: r.boolOr('default', false),
      languages: [
        for (final l in r.mapList('languages')) PrintLanguageOption.fromJson(l),
      ],
      language: r.optString('language'),
    );
  }

  static List<PrintFormMeta> listFrom(JsonReader r, String key) => [
    for (final f in r.mapList(key)) PrintFormMeta.fromJson(f),
  ];

  /// The form printed by «Друк» / Ctrl+P: the one marked `default`, or the
  /// first one when the server marks none.
  static PrintFormMeta? defaultOf(List<PrintFormMeta> forms) {
    for (final f in forms) {
      if (f.isDefault) return f;
    }
    return forms.firstOrNull;
  }

  final String code;
  final String label;
  final bool isDefault;

  /// The languages the form prints in (empty: Ukrainian only).
  final List<PrintLanguageOption> languages;

  /// The print language: the default of the form for this document (from the
  /// server) or the one chosen in the menu; `null` lets the server decide.
  final String? language;

  /// The same form printed in [value].
  PrintFormMeta inLanguage(String value) => PrintFormMeta(
    code: code,
    label: label,
    isDefault: isDefault,
    languages: languages,
    language: value,
  );

  /// The name of [language] among [languages] (`null` when not known).
  String? get languageLabel {
    for (final l in languages) {
      if (l.value == language) return l.label;
    }
    return null;
  }

  JsonMap toJson() => {
    'code': code,
    'label': label,
    'default': isDefault,
    if (languages.isNotEmpty)
      'languages': [for (final l in languages) l.toJson()],
    'language': ?language,
  };
}

/// Chart of accounts entry (`meta.accounts`).
class AccountMeta {
  const AccountMeta({
    required this.code,
    required this.name,
    this.kind = 'AP',
    this.parentCode,
    this.quantitative = false,
    this.currency = false,
    this.offBalance = false,
    this.subconto = const [],
    this.isLeaf = true,
    this.selectable = true,
  });

  factory AccountMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AccountMeta(
      code: r.requireString('code'),
      name: r.stringOr('name', ''),
      kind: r.stringOr('kind', 'AP'),
      parentCode: r.optString('parentCode'),
      quantitative: r.boolOr('quantitative', false),
      currency: r.boolOr('currency', false),
      offBalance: r.boolOr('offBalance', false),
      subconto: r.stringList('subconto'),
      isLeaf: r.boolOr('isLeaf', true),
      selectable: r.boolOr('selectable', true),
    );
  }

  final String code;
  final String name;

  /// `A`, `P` or `AP`.
  final String kind;
  final String? parentCode;
  final bool quantitative;
  final bool currency;
  final bool offBalance;
  final List<String> subconto;

  /// Entries can be posted only to leaf accounts (no sub-accounts).
  final bool isLeaf;

  /// `meta.accounts {choice}` returns the parents of the matching accounts
  /// with `selectable: false` so that the hierarchy stays visible; such a
  /// row cannot be chosen.
  final bool selectable;

  String get display => name.isEmpty ? code : '$code $name';
}

/// Kind of analytics on accounts (`meta.subcontoKinds`).
class SubcontoKind {
  const SubcontoKind({required this.code, required this.label, this.refType});

  factory SubcontoKind.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    return SubcontoKind(
      code: code,
      label: r.stringOr('label', code),
      refType: r.optString('refType'),
    );
  }

  final String code;
  final String label;

  /// Catalog type of the values; `null` when the values are documents.
  final String? refType;
}

/// The label of a total of a document (`meta.documentTypes[].totalLabels`).
class TotalLabelMeta {
  const TotalLabelMeta({
    required this.key,
    required this.label,
    this.duplicates,
    this.kind,
  });

  factory TotalLabelMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final key = r.stringOr('key', '');
    return TotalLabelMeta(
      key: key,
      label: r.stringOr('label', key),
      duplicates: r.optString('duplicates'),
      kind: FieldKind.parse(r.optString('kind')),
    );
  }

  final String key;
  final String label;

  /// This total repeats the figure of another one (the total of a payroll
  /// accrual is its accrued amount), so it is shown once when they are equal.
  final String? duplicates;

  /// The kind of a figure that is not money (`INT`: the days worked in a
  /// timesheet); `null` for an amount (or a kind from a newer server).
  final FieldKind? kind;
}

/// A cost column of a document type (`meta.documentTypes[].costColumns`): the
/// column [column] of the table [table] and its total [total] (`null` if none)
/// hold the cost of the entries of a posted document, or the estimate from the
/// fill of a draft.
class CostColumnMeta {
  const CostColumnMeta({required this.table, required this.column, this.total});

  factory CostColumnMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CostColumnMeta(
      table: r.stringOr('table', ''),
      column: r.stringOr('column', ''),
      total: r.optString('total'),
    );
  }

  final String table;
  final String column;
  final String? total;
}

class ClosingStepMeta {
  const ClosingStepMeta({
    required this.code,
    required this.label,
    required this.order,
    required this.scope,
    this.processors = const [],
    this.yearProcessors = const [],
  });

  factory ClosingStepMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    return ClosingStepMeta(
      code: code,
      label: r.stringOr('label', code),
      order: r.intOr('order', 0),
      scope: r.stringOr('scope', ''),
      processors: r.stringList('processors'),
      yearProcessors: r.stringList('yearProcessors'),
    );
  }

  final String code;
  final String label;
  final int order;
  final String scope;

  /// Processors of `meta.sections` the closing screen opens for the step
  /// (the preview of depreciation). Read, but the closing page does not
  /// use it yet.
  final List<String> processors;

  /// Processors the closing screen offers for the year (the check of the
  /// costing). Read, but not used yet.
  final List<String> yearProcessors;
}

/// Backend module (`system.info.modules`).
class ModuleInfo {
  const ModuleInfo({
    required this.code,
    required this.label,
    this.reportGroup = '',
  });

  /// Accepts both `{code, label}` objects and bare codes.
  factory ModuleInfo.fromJson(Object? json) {
    if (json is Map) {
      final r = JsonReader(asJsonMap(json));
      final code = r.stringOr('code', '');
      final label = r.stringOr('label', code);
      return ModuleInfo(
        code: code,
        label: label,
        reportGroup: r.stringOr('reportGroup', label),
      );
    }
    final code = json?.toString() ?? '';
    return ModuleInfo(code: code, label: code);
  }

  final String code;
  final String label;

  /// The group of «Звіти» that lists the module's reports («Закриття і
  /// фінзвітність» for closing and the statements). It determines the groups of
  /// «Звіти» (`reportGroupOf`) and the help area of a module (`helpAreaOf`).
  final String reportGroup;
}

class SystemInfo {
  const SystemInfo({
    required this.version,
    this.dbPath = '',
    this.modules = const [],
    this.today,
    this.mode,
    this.baseId,
    this.baseName,
    this.dataDirRelativePath,
    this.schemaVersion,
    this.build,
    this.formatEpoch,
    this.releasesUrl,
    this.bugReports = true,
    this.bugReportsVia,
    this.bugReportEmail,
    this.issuesUrl,
  });

  factory SystemInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SystemInfo(
      version: r.stringOr('appVersion', r.stringOr('version', '')),
      dbPath: r.stringOr('dbPath', ''),
      modules: [for (final m in r.list('modules')) ModuleInfo.fromJson(m)],
      today: r.optString('today'),
      mode: r.optString('mode'),
      baseId: r.optString('baseId'),
      baseName: r.optString('baseName'),
      dataDirRelativePath: r.optString('dataDirRelativePath'),
      schemaVersion: r.optString('schemaVersion'),
      build: r.optString('build'),
      formatEpoch: r.optInt('formatEpoch'),
      releasesUrl: r.optString('releasesUrl'),
      bugReports: r.boolOr('bugReports', true),
      bugReportsVia: r.optString('bugReportsVia'),
      bugReportEmail: r.optString('bugReportEmail'),
      issuesUrl: r.optString('issuesUrl'),
    );
  }

  final String version;
  final String dbPath;
  final List<ModuleInfo> modules;

  /// Server's business date `YYYY-MM-DD`.
  final String? today;

  /// `app` (embedded client, database registry) or `serve` (development);
  /// `null` with older servers, which means `serve`.
  final String? mode;
  final String? baseId;
  final String? baseName;

  /// The path of the database file relative to the data directory
  /// (`bases/<id>/oblik.db`), never an absolute path containing the user name.
  final String? dataDirRelativePath;
  final String? schemaVersion;

  /// Build of the server: `<git describe> <YYYY-MM-DD>` (`nogit …` outside
  /// git); `null` with older servers.
  final String? build;

  /// The format epoch of the stored data (`store::FORMAT_EPOCH`).
  final int? formatEpoch;

  /// The page where new versions are published; `null` if the build names none
  /// (the open build), and then «Про програму» shows no link.
  final String? releasesUrl;

  /// Whether this server accepts problem reports (`bug.report`). The report
  /// repositories belong to the build, and the open one has none. Older servers
  /// do not report this and always accepted reports.
  final bool bugReports;

  /// Where reports go: `RELAY` is the program's report server (data from the
  /// database is sent only when the user adds it), `GITHUB` a team's server;
  /// `null` if none, or with an older server (treated as `GITHUB`).
  final String? bugReportsVia;

  /// Whether the reports go to the server of reports of the program.
  bool get bugReportsRelay => bugReportsVia == 'RELAY';

  /// The address to mail a report saved to a file; `null` if the build names
  /// none.
  final String? bugReportEmail;

  /// The public issues page where users describe a problem when the server
  /// takes no reports ([bugReports] is false).
  final String? issuesUrl;

  bool get isAppMode => mode == 'app';

  /// The database file name for display, without directories: an absolute path
  /// would expose the OS user name in screenshots.
  String get dbFileName {
    final p = dataDirRelativePath ?? dbPath;
    if (p.isEmpty) return '';
    return p.split(RegExp(r'[\\/]')).last;
  }

  /// Year of the server's business date.
  int get todayYear =>
      int.tryParse((today ?? '').split('-').first) ?? DateTime.now().year;
}

// --- choice parameters ------

/// Where the expected value of a [ChoiceParamMeta] comes from.
enum ChoiceSourceKind {
  /// A constant (`{"value": "SERVICE"}`, `{"value": ["SALE", "OTHER"]}`).
  value,

  /// A field of the same table row, otherwise of the header / `data` / params.
  field,

  /// An attribute of the object chosen in another field
  /// (`{"field": "bankAccount", "attr": "currency"}`).
  attr,

  /// A map from the value of an enum field (`{"field": "operation",
  /// "map": {...}}`).
  map,

  /// The form context: `ORG`, `DATE` or `PERIOD`.
  context,
}

/// One choice parameter of a field (`FieldMeta.choice[]`), as the server
/// declares it. The client does not evaluate it: it is parsed for
/// display, for the inventory and for finding dependent fields.
class ChoiceParamMeta {
  const ChoiceParamMeta({
    required this.param,
    required this.source,
    this.field,
    this.attr,
    this.map = const {},
    this.context,
    this.value,
    this.strict = true,
    this.negate = false,
    this.when,
    this.message,
    this.implicit = false,
  });

  factory ChoiceParamMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final source = json['map'] is Map
        ? ChoiceSourceKind.map
        : r.has('attr')
        ? ChoiceSourceKind.attr
        : r.has('field')
        ? ChoiceSourceKind.field
        : r.has('context')
        ? ChoiceSourceKind.context
        : ChoiceSourceKind.value;
    return ChoiceParamMeta(
      param: r.requireString('param'),
      source: source,
      field: r.optString('field'),
      attr: r.optString('attr'),
      map: r.optMap('map') ?? const {},
      context: r.optString('context'),
      value: json['value'],
      strict: r.boolOr('strict', true),
      negate: r.boolOr('not', false),
      when: Condition.optFrom(r, 'when'),
      message: r.optString('message'),
      implicit: r.boolOr('implicit', false),
    );
  }

  /// What is filtered on the target: a data/header field (`counterparty`,
  /// `kind`), a system attribute (`$org`, `$isGroup`, `$account`, `$leaf`…)
  /// or a module predicate (`@employedOn`).
  final String param;
  final ChoiceSourceKind source;

  /// Source field of [ChoiceSourceKind.field], [ChoiceSourceKind.attr] and
  /// [ChoiceSourceKind.map].
  final String? field;
  final String? attr;
  final JsonMap map;

  /// `ORG`, `DATE` or `PERIOD` for [ChoiceSourceKind.context].
  final String? context;

  /// The constant of [ChoiceSourceKind.value] (a scalar or a list).
  final Object? value;

  /// `false` means a soft condition: the picker filters by it by default,
  /// «Показати всі» lifts it, and a violation is only a warning.
  final bool strict;

  /// The target value must NOT be among the expected ones.
  final bool negate;
  final Condition? when;
  final String? message;

  /// Added by the server itself (implicit rules I1–I6).
  final bool implicit;

  /// Form fields this condition reads.
  Iterable<String> get sourceFields => [?field, ...?when?.fields];

  JsonMap toJson() => {
    'param': param,
    if (field != null) 'field': field,
    if (attr != null) 'attr': attr,
    if (source == ChoiceSourceKind.map) 'map': map,
    if (context != null) 'context': context,
    if (source == ChoiceSourceKind.value) 'value': value,
    if (!strict) 'strict': false,
    if (negate) 'not': true,
    if (when != null) 'when': when!.toJson(),
    if (message != null) 'message': message,
    if (implicit) 'implicit': true,
  };
}

/// The key under which a map (header, row, card data) lists its derived fields
/// changed by hand.
const manualFieldsKey = 'manualFields';

/// `derive` of a field: the rule of the server and the fields it
/// reads.
class DeriveMeta {
  const DeriveMeta({required this.rule, required this.from});

  factory DeriveMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DeriveMeta(
      rule: r.requireString('rule'),
      from: r.stringList('from'),
    );
  }

  final String rule;
  final List<String> from;

  JsonMap toJson() => {'rule': rule, 'from': from};
}

/// `fillFrom`: when the field is blank and [field] gets a value, the server
/// takes that object's [attr].
class FillFromMeta {
  const FillFromMeta({required this.field, required this.attr});

  factory FillFromMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return FillFromMeta(
      field: r.requireString('field'),
      attr: r.requireString('attr'),
    );
  }

  final String field;
  final String attr;

  JsonMap toJson() => {'field': field, 'attr': attr};
}

/// The context of one choice request: which field of which form, with the
/// form's current values (the input `choice` of `catalog.list`, `doc.list`,
/// `meta.accounts`; the body of `choice.links.calculate`).
///
/// * [form]: `document:<type>`, `catalog:<type>` or `report:<code>`
///   ([ChoiceForm]);
/// * [values]: the document header, the catalog item `data` or the report
///   params; [row]: the current table row when [table] is set.
typedef ChoiceRequest = ({
  String form,
  String field,
  String? table,
  String? org,
  String? date,
  JsonMap values,
  JsonMap? row,
});

/// Builds a [ChoiceRequest] lazily: pickers call it when they open, so the
/// request carries the form values at that moment.
typedef ChoiceRequestBuilder = ChoiceRequest Function();

/// `form` values of a [ChoiceRequest].
abstract final class ChoiceForm {
  static String document(String type) => 'document:$type';
  static String catalog(String type) => 'catalog:$type';
  static String report(String code) => 'report:$code';

  /// Options of a module's accounting policy section (`meta.policyOptions`):
  /// `values` is the module's section, `org` the policy's organization.
  static String policy(String module) => 'policy:$module';

  /// The form of a manually entered information register record: its dimensions
  /// and values (`meta.infoRegisters`, [infoRegisterForm]).
  static String register(String code) => 'register:$code';
}

/// The wire form of a [ChoiceRequest]. [withField] is `false` for
/// `choice.links.calculate`, which takes the changed paths instead of one field
/// and has no `table` / `row` (the server rejects a param it does not declare).
JsonMap choiceRequestToJson(ChoiceRequest r, {bool withField = true}) => {
  'form': r.form,
  if (withField) 'field': r.field,
  if (withField) 'table': ?r.table,
  'org': ?r.org,
  'date': ?r.date,
  'values': r.values,
  if (withField) 'row': ?r.row,
};

/// A condition the server applied to a list (`applied[]` of `catalog.list`
/// / `doc.list` / `meta.accounts`): a chip «Контрагент = ТОВ «Офіс-Центр»».
class ChoiceApplied {
  const ChoiceApplied({
    required this.param,
    required this.label,
    this.value = '',
    this.strict = true,
    this.negate = false,
  });

  factory ChoiceApplied.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final param = r.requireString('param');
    final value = json['value'];
    return ChoiceApplied(
      param: param,
      label: r.stringOr('label', param),
      value: switch (value) {
        null => '',
        final List<Object?> l => [
          for (final v in l)
            if (v != null) v.toString(),
        ].join(' або '),
        _ => value.toString(),
      },
      strict: r.boolOr('strict', true),
      negate: r.boolOr('negate', r.boolOr('not', false)),
    );
  }

  static List<ChoiceApplied> listFrom(Object? json) => [
    for (final j in asJsonList(json, 'applied'))
      ChoiceApplied.fromJson(asJsonMap(j, 'applied')),
  ];

  final String param;

  /// Label of the condition («Контрагент», «Працює на дату»).
  final String label;

  /// Display text of the expected value («ТОВ «Офіс-Центр»»); several
  /// values are joined with «або».
  final String value;

  /// Strict conditions cannot be lifted by «Показати всі».
  final bool strict;

  /// The value must NOT be [value] («Вид ≠ Послуга»).
  final bool negate;

  /// Chip text: `Контрагент = ТОВ «Офіс-Центр»`, `Вид ≠ Послуга`. A bare
  /// wire month or date reads as the user types it: `2025-03` →
  /// «березень 2025», `2025-03-10` → «10.03.2025».
  String get display => value.isEmpty
      ? label
      : '$label ${negate ? '≠' : '='} ${_readable(value)}';

  static final _wireMonth = RegExp(r'^\d{4}-\d{2}$');
  static final _wireDate = RegExp(r'^(\d{4})-(\d{2})-(\d{2})$');

  static String _readable(String v) {
    if (_wireMonth.hasMatch(v)) {
      final p = Period.tryParse(v);
      if (p != null) return p.label.toLowerCase();
    }
    final d = _wireDate.firstMatch(v);
    if (d != null) return '${d[3]}.${d[2]}.${d[1]}';
    return v;
  }
}

/// A list page answering a choice request: the page plus the conditions the
/// server applied (`applied`) and whether `choiceAll` lifted the soft ones
/// (`relaxed`). Without `choice` both are empty, so any [Paged] consumer works
/// unchanged.
class ChoicePaged<T> extends Paged<T> {
  const ChoicePaged({
    required super.items,
    required super.total,
    this.applied = const [],
    this.relaxed = false,
    this.actions = AvailableActions.unknown,
    this.next,
  });

  final List<ChoiceApplied> applied;

  /// The cursor of the next page (`next` of `doc.list` ordered by moment): that
  /// page starts after the last row of this one, so a document added meanwhile
  /// neither repeats nor hides a row. `null` if there is no next page, or the
  /// list is in another order (`offset`).
  final String? next;

  /// The commands for the list as a whole (`availableActions` in the answer of
  /// `doc.list` with one type and of `catalog.list`): whether «Створити» can
  /// run here and, if not, why (the missing-right text the method would
  /// return). [AvailableActions.unknown] if the server said nothing (a journal
  /// of several types, an older server).
  final AvailableActions actions;

  /// `choiceAll` dropped soft conditions.
  final bool relaxed;

  /// Some applied condition is soft: «Показати всі» makes sense.
  bool get hasSoft => applied.any((a) => !a.strict);
}

/// One change of `choice.links.calculate`: set [path] to [value] (and `<path>$` to
/// [repr] for references); `value == null` clears the field.
class ChoiceChange {
  const ChoiceChange({required this.path, this.value, this.repr});

  factory ChoiceChange.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ChoiceChange(
      path: r.requireString('path'),
      value: json['value'],
      repr: r.optString('repr'),
    );
  }

  /// Field name of the form (`division`), or `<table>[i].<field>`.
  final String path;
  final Object? value;
  final String? repr;
}

/// Result of `choice.links.calculate`.
class ChoiceLinks {
  const ChoiceLinks({
    this.changes = const [],
    this.notices = const [],
    this.fieldStates = FieldStates.empty,
  });

  factory ChoiceLinks.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ChoiceLinks(
      changes: [for (final c in r.mapList('changes')) ChoiceChange.fromJson(c)],
      notices: r.notices('notices'),
      fieldStates: json['fieldStates'] == null
          ? FieldStates.empty
          : FieldStates.fromJson(json['fieldStates']),
    );
  }

  final List<ChoiceChange> changes;
  final List<ServerNotice> notices;

  /// The states of the fields the links decide, for the values after the
  /// changes (`fieldStates` of a catalog item form: an employee's name is
  /// read-only while an individual is chosen). The form overlays them on its
  /// own, path by path ([FieldStates.withStates]).
  final FieldStates fieldStates;

  bool get isEmpty => changes.isEmpty && notices.isEmpty && fieldStates.isEmpty;
}

/// One entry of «Ввести на підставі» (`doc.basedOnOption.list`).
class BasedOnOption {
  const BasedOnOption({
    required this.type,
    required this.label,
    this.available = true,
    this.reason,
    this.needsPost = false,
    this.alternative,
    this.alternativeLabel,
    this.unique = false,
    this.hint,
    this.alternativeUnique = false,
  });

  factory BasedOnOption.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final type = r.requireString('type');
    return BasedOnOption(
      type: type,
      label: r.stringOr('label', type),
      available: r.boolOr('available', true),
      reason: r.optString('reason'),
      needsPost: r.boolOr('needsPost', false),
      alternative: r.optString('alternative'),
      alternativeLabel: r.optString('alternativeLabel'),
      unique: r.boolOr('unique', false),
      hint: r.optString('hint'),
      alternativeUnique: r.boolOr('alternativeUnique', false),
    );
  }

  /// Document type to create.
  final String type;
  final String label;

  /// `false` means the menu entry is disabled and explains [reason].
  final bool available;

  /// Why the entry is unavailable or needs the source posted (Ukrainian).
  final String? reason;

  /// The source must be posted first («Провести і створити»).
  final bool needsPost;

  /// Document type to create instead (`vat.incoming_tax_invoice`).
  final String? alternative;
  final String? alternativeLabel;

  /// A source normally has one document of [type] (a tax invoice), so the
  /// client asks, showing [hint], before creating another one.
  final bool unique;

  /// Why one document of [type] per source (the text of the question).
  final String? hint;

  /// [alternative] has one document per source as well.
  final bool alternativeUnique;
}

/// The caption on the policy form for a class of accounting policy options
/// (`PolicyOption.class`). The form groups the options of a section by class;
/// the order prints only the elements and the taxpayer's decisions.
extension OptionClassTitle on OptionClass {
  String get title => switch (this) {
    OptionClass.element => 'Елементи облікової політики',
    OptionClass.taxChoice => 'Рішення платника податків',
    OptionClass.orgSetting => 'Налаштування організації',
  };
}

/// An option in a section of the accounting policy (`meta.policyOptions`). Its
/// value is at `policy.<module>.<field.name>`, at
/// `policy.<module>.<group>.<field.name>` for a [group] of the section, or at
/// the top-level key `policy.<field.name>` for a [flat] option (the accounting
/// core).
class PolicyOptionMeta {
  const PolicyOptionMeta({
    required this.module,
    required this.moduleLabel,
    required this.field,
    this.flat = false,
    this.clause,
    this.optionClass = OptionClass.element,
    this.setup = false,
    this.group,
  });

  factory PolicyOptionMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final module = r.requireString('module');
    final clause = r.optMap('clause');
    return PolicyOptionMeta(
      module: module,
      moduleLabel: r.stringOr('moduleLabel', module),
      field: FieldMeta.fromJson(r.mapOr('field')),
      flat: r.boolOr('flat', false),
      clause: clause == null ? null : PolicyClauseMeta.fromJson(clause),
      // An unknown or missing class (an older server): an element.
      optionClass: OptionClass.parse(r['class']) ?? OptionClass.element,
      setup: r.boolOr('setup', false),
      group: r.optString('group'),
    );
  }

  final String module;
  final String moduleLabel;
  final FieldMeta field;

  /// The value is a top-level key of the policy (`policy.<name>`), not a key
  /// of the module section.
  final bool flat;

  /// The clause of the accounting policy order; `null` for a requisite of the
  /// order itself (its number, date, place) or an option the order does not
  /// mention.
  final PolicyClauseMeta? clause;

  /// What the option is (`class` on the wire).
  final OptionClass optionClass;

  /// Whether the wizard of a new organization asks for the option.
  final bool setup;

  /// The key of the nested object in the section that holds the value
  /// (`doubtfulDebts`); `null` if the value is a key of the section itself.
  final String? group;

  /// The option on the form, in links and in refusals:
  /// `<module>.<group>.<name>` or `<module>.<name>` (`closing.doubtfulDebts.method`,
  /// `core.inventoryMethod`).
  String get id =>
      group == null ? '$module.${field.name}' : '$module.$group.${field.name}';

  /// The path of the value in the policy object, as the server names it
  /// (`link.option`, the error field `policy.<key>`): [id], or the bare name of
  /// a [flat] option (`inventoryMethod`).
  String get key => flat ? field.name : id;

  /// Whether [path] (without `policy.`) names the option: its [id] or its
  /// [key].
  bool isNamedBy(String path) => path == id || path == key;

  /// The choice form for the option's values (`policy:<formKey>`): the section,
  /// or the group inside it (`closing.doubtfulDebts`).
  String get formKey => group == null ? module : '$module.$group';

  /// The values the option lives among in [policy]: the module section, the
  /// group inside it, or the policy itself for a [flat] option (conditions
  /// `visibleWhen`, the `values` of a choice request).
  JsonMap sectionOf(JsonMap policy) {
    if (flat) return policy;
    final s = policy[module];
    if (s is! Map) return const {};
    final section = asJsonMap(s);
    final g = group;
    if (g == null) return section;
    final holder = section[g];
    return holder is Map ? asJsonMap(holder) : const {};
  }

  /// Whether [policy] holds a value for the option (`null` does not count).
  bool isSetIn(JsonMap policy) => sectionOf(policy)[field.name] != null;

  /// The option's value in [policy], or its default if not set.
  Object? valueIn(JsonMap policy) {
    final section = sectionOf(policy);
    return section.containsKey(field.name)
        ? section[field.name]
        : field.defaultValue;
  }

  /// [policy] with the option set to [value]; the other keys of the policy, the
  /// section and the group are kept.
  JsonMap withValue(JsonMap policy, Object? value) {
    if (flat) return {...policy, field.name: value};
    final s = policy[module];
    final section = s is Map ? asJsonMap(s) : const <String, Object?>{};
    final g = group;
    if (g == null) {
      return {
        ...policy,
        module: {...section, field.name: value},
      };
    }
    return {
      ...policy,
      module: {
        ...section,
        g: {...sectionOf(policy), field.name: value},
      },
    };
  }
}

/// The accounting policy order clause an option is printed as
/// (`PolicyOption.clause`).
class PolicyClauseMeta {
  const PolicyClauseMeta({
    required this.number,
    this.section = '',
    this.norm,
    this.printed = true,
    this.valueNotes = const [],
    this.orderText,
  });

  factory PolicyClauseMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final norm = r.optMap('norm');
    return PolicyClauseMeta(
      number: r.stringOr('number', ''),
      section: r.stringOr('section', ''),
      norm: norm == null ? null : NormRef.fromJson(norm),
      printed: r.boolOr('printed', true),
      valueNotes: [
        for (final n in r.mapList('valueNotes')) PolicyValueNote.fromJson(n),
      ],
      orderText: r.optString('orderText'),
    );
  }

  /// `section.clause` («1.1», «13.2»): permanent, never reused.
  final String number;

  /// The key of the order section where the clause is printed.
  final String section;

  /// The norm the option comes from; [NormRef.verified] means it was checked
  /// against the primary source (`null` in the open build).
  final NormRef? norm;

  /// Whether the order prints the clause; `false` means the number is issued,
  /// but the clause is left out of the order.
  final bool printed;

  /// What the order adds to a chosen value (its legal ground).
  final List<PolicyValueNote> valueNotes;

  /// The text of the clause in the order when the label of the option does not
  /// name the method (20.1); `null` means the label.
  final String? orderText;

  /// The number as integers for ordering: «13.2» → [13, 2].
  List<int> get numberParts => [
    for (final p in number.split('.')) int.tryParse(p) ?? 0,
  ];

  /// The number of the order section: «13.2» → 13; 0 if none.
  int get sectionNo => numberParts.first;

  /// Orders clauses by their numbers («2.10» after «2.9»).
  static int compare(PolicyClauseMeta a, PolicyClauseMeta b) {
    final x = a.numberParts;
    final y = b.numberParts;
    for (var i = 0; i < x.length && i < y.length; i++) {
      final c = x[i].compareTo(y[i]);
      if (c != 0) return c;
    }
    return x.length.compareTo(y.length);
  }
}

/// A text the order adds to one value of an option (`clause.valueNotes[]`):
/// «ні — забезпечення на оплату відпусток не створюється; …».
class PolicyValueNote {
  const PolicyValueNote({
    required this.value,
    required this.note,
    this.warning = false,
  });

  factory PolicyValueNote.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PolicyValueNote(
      value: r.stringOr('value', ''),
      note: r.stringOr('note', ''),
      warning: NoteTone.parse(r.optString('tone')) == NoteTone.warning,
    );
  }

  /// The JSON text of the value: `false`, `AVERAGE`, `null`.
  final String value;
  final String note;

  /// The choice needs the accountant's attention (`tone: WARNING`).
  final bool warning;

  /// The JSON text of [v] as the server keys notes: a string as it is,
  /// anything else encoded (`false`, `20`, `null`).
  static String keyOf(Object? v) => v is String ? v : jsonEncode(v);
}

/// A field of the block «Аналітика» for an organization on a date, that is, a
/// type of analytics the organization's rules switch on then
/// (`analytics.field.list`). This metadata depends on the organization and the
/// date of a document, not on the session. Its label is data («Проєкт», «Напрям
/// бізнесу»), so the client shows a field the form of a document does not
/// describe.
class AnalyticsField {
  const AnalyticsField({
    required this.type,
    required this.label,
    required this.labelMany,
    required this.values,
    this.costObject = false,
    this.accounts = const [],
    this.defaultValue,
    this.defaultField,
    this.presenceByAccount = const {},
  });

  factory AnalyticsField.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AnalyticsField(
      type: r.requireString('analyticType'),
      label: r.stringOr('label', ''),
      labelMany: r.stringOr('labelMany', ''),
      values: AnalyticsValues.fromJson(r.mapOr('values')),
      costObject: r.boolOr('costObject', false),
      accounts: [
        for (final a in r.mapList('accounts'))
          AnalyticsFieldAccount.fromJson(a),
      ],
      defaultValue: r.optString('default'),
      defaultField: r.optString('defaultField'),
      presenceByAccount: {
        for (final a in r.mapList('presenceByAccount'))
          if (a['account'] case final String account)
            if (Presence.parse(a['presence']) case final Presence p) account: p,
      },
    );
  }

  /// The code of the type (`cost_object`, `projects.project`, `user.t1`).
  final String type;

  /// The name of a single value, used as the label of the field («Проєкт»).
  final String label;

  /// The plural name, used as the title of the list of values («Проєкти»).
  final String labelMany;

  /// Where the values are chosen from.
  final AnalyticsValues values;

  /// The type may be the cost object of a side (НП(С)БО 16 п. 4).
  final bool costObject;

  /// The accounts of the rule with the presence and the role the server
  /// decided (the ceiling of the core and the type).
  final List<AnalyticsFieldAccount> accounts;

  /// The value the rule gives when the document leaves the field empty.
  final String? defaultValue;

  /// The document field from which a module takes the default.
  final String? defaultField;

  /// The presence of the type on each chart account the rule covers, as the
  /// server resolved it (from the most specific mask that matches the account).
  final Map<String, Presence> presenceByAccount;

  /// The presence the rule sets for the type on [account], as the server
  /// resolved it; `null` if the rule does not name the account.
  Presence? presenceOn(String account) => presenceByAccount[account];

  /// The reference field for choosing a value of the type: its catalog, the
  /// type within the catalog ([FieldMeta.subtype], for the objects of an own
  /// list) and the filter the module declared. The field takes the type's
  /// label. [visibleWhen] is the condition for showing it as a column of a row
  /// (the type is not a subconto of the row's account).
  FieldMeta valueField(
    String name, {
    bool required = false,
    Condition? visibleWhen,
  }) => FieldMeta(
    name: name,
    label: label,
    kind: FieldKind.ref,
    refType: values.catalog,
    subtype: values.subtype,
    choice: values.choice,
    required: required,
    visibleWhen: visibleWhen,
  );
}

/// Where the values of a type of analytics are: the catalog to choose from
/// and its filters (`values` of `analytics.field.list`).
class AnalyticsValues {
  const AnalyticsValues({
    required this.catalog,
    this.subtype,
    this.choice = const [],
    this.hierarchy = false,
  });

  factory AnalyticsValues.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AnalyticsValues(
      catalog: r.stringOr('catalog', ''),
      subtype: r.optString('subtype'),
      choice: [
        for (final c in r.mapList('choice')) ChoiceParamMeta.fromJson(c),
      ],
      hierarchy: r.boolOr('hierarchy', false),
    );
  }

  /// The catalog to choose from (`analytic_object` for an own list).
  final String catalog;

  /// The type of the objects within the catalog: set for an own list of
  /// values (`catalog.list {subtype}`), `null` for a type whose values are
  /// the items of an existing catalog.
  final String? subtype;

  /// The choice filter the module declared for its type.
  final List<ChoiceParamMeta> choice;

  /// The values form a hierarchy within the type (a project and its
  /// stages).
  final bool hierarchy;
}

/// An account in a type's rule, with its presence and role.
class AnalyticsFieldAccount {
  const AnalyticsFieldAccount({
    required this.mask,
    required this.presence,
    required this.role,
  });

  factory AnalyticsFieldAccount.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AnalyticsFieldAccount(
      mask: r.requireString('mask'),
      presence: Presence.parse(json['presence']) ?? Presence.allowed,
      role: Role.parse(json['role']) ?? Role.dimension,
    );
  }

  /// The account with its sub-accounts.
  final String mask;
  final Presence presence;
  final Role role;
}
