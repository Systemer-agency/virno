import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';

/// Dimension of an accumulation register (`meta.registers[].dims[]`).
class RegisterDim {
  const RegisterDim({required this.name, required this.label, this.refType});

  factory RegisterDim.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final name = r.requireString('name');
    return RegisterDim(
      name: name,
      label: r.stringOr('label', name),
      refType: r.optString('refType'),
    );
  }

  final String name;
  final String label;

  /// Catalog / document type of the values; `null` for codes.
  final String? refType;
}

/// Accumulation register as `meta.registers` describes it: the client needs
/// only its dimensions (the grouping choices of «Регістри накопичення»).
class RegisterMeta {
  const RegisterMeta({
    required this.code,
    required this.label,
    this.kind = '',
    this.dims = const [],
  });

  factory RegisterMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    return RegisterMeta(
      code: code,
      label: r.stringOr('label', code),
      kind: r.stringOr('kind', ''),
      dims: [for (final d in r.mapList('dims')) RegisterDim.fromJson(d)],
    );
  }

  final String code;
  final String label;

  /// `balance` or `turnover`.
  final String kind;
  final List<RegisterDim> dims;
}

/// The application's registers by code (`registers` of the build's model); if
/// there are none, a dimension field offers all dimensions.
final registersMetaProvider =
    FutureProvider.autoDispose<Map<String, RegisterMeta>>((ref) async {
      final model = await metaModelOf(ref);
      return {
        for (final j in model.registers)
          if (RegisterMeta.fromJson(j) case final r) r.code: r,
      };
    });

/// Reference catalogs needed to lay the parameters of a report out.
class ReportFormContext {
  const ReportFormContext({
    this.accounts = const {},
    this.kinds = const {},
    this.registers = const {},
    this.analyticTypes = const {},
    this.analyticValues = const {},
    this.typeNames = const {},
  });

  final Map<String, AccountMeta> accounts;
  final Map<String, SubcontoKind> kinds;
  final Map<String, RegisterMeta> registers;

  /// The organization's analytic types on the report date, code → name
  /// (`analytics.field.list`): what an analytic-types field
  /// ([FieldMeta.analyticTypes]) offers beyond the build's types.
  final Map<String, String> analyticTypes;

  /// Where the values of each of the [analyticTypes] are
  /// (`analytics.field.list` `values`): the catalog and, for a type with its
  /// own list, the type within `analytic_object`. This is what «Значення» of an
  /// analytics type R chooses from (a project's «Картка аналітики»).
  final Map<String, AnalyticsValues> analyticValues;

  /// Every analytics type in the database, including those not kept on the
  /// date, code → name («Види аналітики»): the name of a type of R the
  /// organization does not keep, shown after «Значення» («Значення: Канал», not
  /// the code `user.t2`).
  final Map<String, String> typeNames;
}

/// The fields that a report's parameter form shows for [params], in order:
/// - hidden fields and fields whose `visibleWhen` does not hold are left out
///   (their values stay in [params]);
/// - subconto fields follow the chosen account (reference type), and subconto
///   that the account lacks are not shown at all; the shown ones are labelled
///   by subconto kind («Субконто 1: Контрагенти»);
/// - a dimension field (`dimOf`) offers only the dimensions of the chosen
///   register; until a register is chosen it is read-only with the hint
///   [registerFirstHint];
/// - a detail field (`subcontoKindsOf`, «Деталізація 1–3») offers only the
///   subconto kinds of the chosen account (with its sub-accounts), in chart
///   order; there are no more such fields than the account has kinds; with no
///   account, every kind, as the server sent them;
/// - a detail field of analytic types ([FieldMeta.analyticTypes], the trial
///   balance by the analytics of a posting) offers, after the account's kinds,
///   the types that are not subconto kinds («Об'єкт витрат», the modules'
///   types, the organization's types ([ReportFormContext.analyticTypes])) on
///   every level; the server rejects a type that the account side cannot carry;
/// - any other analytic-types field («Вид аналітики») offers the organization's
///   types too;
/// - a value of the kind chosen in another field (`refTypeOf`, «Значення» of
///   «Картка аналітики») is an item of the catalog of a subconto kind, or of an
///   analytics type R of the organization; for a type with its own list, it is
///   one of that type's objects ([ReportFormContext.analyticValues]). For a
///   kind that neither knows, the field is read-only (the type code is not
///   taken for a catalog).
List<FieldMeta> reportFormFields(
  List<FieldMeta> fields,
  JsonMap params,
  ReportFormContext ctx,
) {
  final out = <FieldMeta>[];
  final detailIndex = <String, int>{};
  for (final f in fields) {
    if (!f.isVisibleIn(params)) continue;
    final kindsOf = f.subcontoKindsOf;
    if (kindsOf != null) {
      final index = detailIndex[kindsOf] ?? 0;
      detailIndex[kindsOf] = index + 1;
      final account = params[kindsOf]?.toString() ?? '';
      final under = account.isEmpty
          ? null
          : subcontoKindsUnder(ctx.accounts, account);
      final kinds = under == null || !f.analyticTypes
          ? under
          : [
              ...under,
              for (final t in _analyticTypesOf(f, ctx))
                if (!ctx.kinds.containsKey(t) && !under.contains(t)) t,
            ];
      if (kinds == null) {
        out.add(_withOrgTypes(f, ctx));
      } else if (index < kinds.length) {
        out.add(_kindsOf(f, kinds, ctx));
      }
      continue;
    }
    if (f.analyticTypes) {
      out.add(
        _withOrgTypes(f, ctx).resolveFor(params, ctx.accounts, ctx.kinds),
      );
      continue;
    }
    final s = f.subcontoOf;
    if (s != null) {
      final account = ctx.accounts[params[s.accountField]?.toString()];
      final codes = account?.subconto ?? const <String>[];
      if (s.index < 1 || s.index > codes.length) continue;
      // The kind name comes with it: «Субконто 1: Контрагенти».
      out.add(f.resolveFor(params, ctx.accounts, ctx.kinds));
      continue;
    }
    final kindField = f.refTypeOf;
    final kind = kindField == null ? '' : params[kindField]?.toString() ?? '';
    // (while `meta.subcontoKinds` loads, a kind not yet known is not taken
    // for a type of R)
    if (kind.isNotEmpty &&
        !ctx.kinds.containsKey(kind) &&
        (ctx.kinds.isNotEmpty || ctx.analyticValues.containsKey(kind))) {
      out.add(_valueOfAnalyticType(f, kind, fields, ctx));
      continue;
    }
    final dimOf = f.dimOf;
    if (dimOf != null) {
      final register = params[dimOf]?.toString() ?? '';
      out.add(
        register.isEmpty
            ? _waitingForRegister(f)
            : _dimsOf(f, ctx.registers[register]),
      );
      continue;
    }
    out.add(f.resolveFor(params, ctx.accounts, ctx.kinds));
  }
  return out;
}

/// [field] as the value of analytic type [type] of R (not a subconto kind): an
/// item of the catalog of its values, or, for a type with its own list, an
/// object of that type (`subtype`; the picker lists only those, and the server
/// checks the same), labelled «Значення: Проєкт». A type the organization does
/// not keep on the date has nothing to choose from, so the field is read-only.
FieldMeta _valueOfAnalyticType(
  FieldMeta field,
  String type,
  List<FieldMeta> fields,
  ReportFormContext ctx,
) {
  final values = ctx.analyticValues[type];
  final kindField = fields.where((f) => f.name == field.refTypeOf).firstOrNull;
  final name =
      ctx.analyticTypes[type] ??
      ctx.typeNames[type] ??
      kindField?.enumValues.where((v) => v.value == type).firstOrNull?.label ??
      type;
  if (values == null || values.catalog.isEmpty) {
    return field.copyWith(readOnly: true, label: '${field.label}: $name');
  }
  return field.copyWith(
    refType: values.catalog,
    subtype: values.subtype,
    label: '${field.label}: $name',
  );
}

/// The subconto kinds of [account] and of its sub-accounts (a sub-account's
/// code starts with its parent's), the account's own first; `null` while the
/// chart is not loaded or does not know the account.
List<String>? subcontoKindsUnder(
  Map<String, AccountMeta> accounts,
  String account,
) {
  final own = accounts[account];
  if (own == null) return null;
  final out = <String>[...own.subconto];
  final codes = accounts.keys.where((c) => c.startsWith(account)).toList()
    ..sort();
  for (final c in codes) {
    for (final k in accounts[c]!.subconto) {
      if (!out.contains(k)) out.add(k);
    }
  }
  return out;
}

/// The types [field] offers: those of the server, then those of the
/// organization the server did not name (the user's `user.t<n>`).
List<String> _analyticTypesOf(FieldMeta field, ReportFormContext ctx) {
  final out = [for (final v in field.enumValues) v.value];
  for (final t in ctx.analyticTypes.keys) {
    if (!out.contains(t)) out.add(t);
  }
  return out;
}

/// [field] of analytic types with the types of the organization after
/// those of the server; any other field as it is.
FieldMeta _withOrgTypes(FieldMeta field, ReportFormContext ctx) {
  if (!field.analyticTypes) return field;
  final types = _analyticTypesOf(field, ctx);
  if (types.length == field.enumValues.length) return field;
  return _kindsOf(field, types, ctx);
}

/// [field] offering only [kinds], labelled as the server labels them (or by
/// `meta.subcontoKinds`, or by the types of the organization).
FieldMeta _kindsOf(FieldMeta field, List<String> kinds, ReportFormContext ctx) {
  final labels = {for (final v in field.enumValues) v.value: v.label};
  return FieldMeta.fromJson({
    ...field.toJson(),
    'enumValues': [
      for (final k in kinds)
        {
          'value': k,
          'label':
              labels[k] ?? ctx.kinds[k]?.label ?? ctx.analyticTypes[k] ?? k,
        },
    ],
  });
}

/// Hint of a grouping field («Групування 1») while «Регістр» is empty.
const registerFirstHint = 'Спершу оберіть регістр';

/// [field] before its register is chosen: read-only, with nothing to offer and
/// the hint [registerFirstHint], because the dimensions of all registers
/// together would be a list of about twenty unrelated choices («Митниця»,
/// «Ставка ПДВ»…).
///
/// It is an empty read-only text, not a list: a list without a value shows «—»,
/// and the hint appears only inside an empty text.
FieldMeta _waitingForRegister(FieldMeta field) {
  final json = {
    ...field.toJson(),
    'kind': FieldKind.string.wire,
    'readOnly': true,
    'hint': registerFirstHint,
  }..remove('enumValues');
  return FieldMeta.fromJson(json);
}

/// [field] offering only the dimensions of [register], in the register's order;
/// for a register unknown to `meta.registers` (an older server), all dimensions
/// as the server sent them.
FieldMeta _dimsOf(FieldMeta field, RegisterMeta? register) {
  if (register == null) return field;
  return FieldMeta.fromJson({
    ...field.toJson(),
    'enumValues': [
      for (final d in register.dims) {'value': d.name, 'label': d.label},
    ],
  });
}

final _groupName = RegExp(r'^group(\d+)$');

/// Parameters that the client clears itself when [changed] gets a new value:
/// - fields whose dimension list follows [changed] (`dimOf`) and the value
///   filters of these groupings (`groupN` → `valueN`);
/// - the detail fields of the account [changed] (`subcontoKindsOf`), since
///   another account has other kinds;
/// - with [structural] (an older server without `choice.links.calculate`), also
///   the subconto fields of an account and the fields whose choice conditions
///   read [changed] (`FieldMeta.dependentsOf`, `choiceDependentsOf`).
Set<String> localDependents(
  List<FieldMeta> fields,
  String changed, {
  bool structural = false,
}) {
  final names = {for (final f in fields) f.name};
  final out = <String>{
    for (final f in fields)
      if (f.dimOf == changed || f.subcontoKindsOf == changed) f.name,
    if (structural) ...[
      for (final f in FieldMeta.dependentsOf(fields, changed)) f.name,
      for (final f in FieldMeta.choiceDependentsOf(fields, changed)) f.name,
    ],
  };
  for (final n in [changed, ...out]) {
    final m = _groupName.firstMatch(n);
    final value = m == null ? null : 'value${m.group(1)}';
    if (value != null && names.contains(value)) out.add(value);
  }
  out.remove(changed);
  return out;
}

/// Hidden filter set by a drill-down (`valueN` of «Регістри накопичення»):
/// shown as a chip «Склад: Основний склад» that can be removed.
class HiddenFilter {
  const HiddenFilter({
    required this.name,
    required this.label,
    required this.value,
  });

  final String name;
  final String label;
  final String value;
}

/// Hidden parameters of [fields] that have a value in [params]. The label
/// of `valueN` is the dimension chosen in `groupN`.
List<HiddenFilter> hiddenFilters(List<FieldMeta> fields, JsonMap params) {
  final byName = {for (final f in fields) f.name: f};
  final out = <HiddenFilter>[];
  for (final f in fields) {
    if (!f.hidden) continue;
    final v = params[f.name];
    if (v == null || v.toString().isEmpty) continue;
    var label = f.label;
    final m = RegExp(r'^value(\d+)$').firstMatch(f.name);
    if (m != null) {
      final group = byName['group${m.group(1)}'];
      final dim = params['group${m.group(1)}'];
      if (group != null && dim != null) {
        label = group.enumLabel(dim) ?? label;
      }
    }
    out.add(
      HiddenFilter(
        name: f.name,
        label: label,
        value: params[f.reprKey]?.toString() ?? v.toString(),
      ),
    );
  }
  return out;
}

/// The choice-parameter context of report [code] for its form (the pickers'
/// `choice`, `choice.links.calculate`): the values are the parameters without
/// representations, and the date is the end of the report interval.
ChoiceRequest reportChoiceRequest(String code, String field, JsonMap params) {
  final values = {
    for (final e in params.entries)
      if (!e.key.endsWith(r'$')) e.key: e.value,
  };
  final date = params['to'] ?? params['date'];
  return (
    form: ChoiceForm.report(code),
    field: field,
    table: null,
    org: params['org']?.toString(),
    date: date?.toString(),
    values: values,
    row: null,
  );
}
