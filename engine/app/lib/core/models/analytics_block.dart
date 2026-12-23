/// The «Аналітика» and «Адреса витрат» blocks of a form. The metadata know only
/// the block (`FieldKind.analytics`, `FieldKind.costAddress`); the types it
/// shows are data, namely the fields of `analytics.field.list` for the
/// organization on the date of the document.
///
/// A form shows a block as the fields of its types: the block `analytics`
/// becomes `analytics.<код виду>` (a reference to a value of the type), and the
/// address `costAddress` becomes `costAddress.account`, the subconto of the
/// account and the types from the rules on it. The field names match the paths
/// in server errors (`analytics.projects.project`,
/// `services[3].analytics.projects.project`), so an error appears under its
/// field and the cursor moves to its cell, using the paths every field has. The
/// body keeps the block the way the server reads it
/// (`{"analytics": {"<код>": "<id>"}}`): [AnalyticsBlocks.flatten] gives a form
/// its fields, and [AnalyticsBlocks.assign] writes an edit of one back into the
/// block.
library;

import '../json.dart';
import 'condition.dart';
import 'meta.dart';
import 'server_enums.g.dart';

/// A key in the value of «Адреса витрат»
/// (`{"account": "92", "analytics": {…}}`).
const _account = 'account';
const _analytics = 'analytics';

/// The maximum number of subconto per account (up to three in the chart of the
/// program, Інструкція № 291).
const _subcontoSlots = 3;

/// The names of the subconto slots in an address (`<поле>.s1`…).
const _slotNames = ['s1', 's2', 's3'];

/// The analytics block fields of one form, built from the types the
/// organization keeps on the date of the document ([fields], in server order).
/// Without types there are no fields: such a block shows nothing.
class AnalyticsBlocks {
  const AnalyticsBlocks(this.fields);

  /// No type of analytics: the blocks show nothing.
  static const none = AnalyticsBlocks([]);

  final List<AnalyticsField> fields;

  /// Whether [f] is a block this class expands.
  static bool isBlock(FieldMeta f) =>
      f.kind == FieldKind.analytics || f.kind == FieldKind.costAddress;

  /// Whether any field of [fields] is a block.
  static bool anyIn(Iterable<FieldMeta> fields) => fields.any(isBlock);

  /// Returns the block field in [metaFields] that [name] is a type field of
  /// (`analytics.projects.project` → `analytics`), otherwise [name]. The server
  /// knows the block, not the fields of its types: the context of a choice
  /// (`choice.field`) names the block, and the type of the values is the
  /// `subtype` of the list.
  static String fieldOfChoice(Iterable<FieldMeta> metaFields, String name) {
    for (final f in metaFields) {
      if (isBlock(f) && name.startsWith('${f.name}.')) return f.name;
    }
    return name;
  }

  /// The fields of a header or card with each block replaced by its fields: a
  /// field per type for «Аналітика»; for «Адреса витрат», the account, the
  /// subconto of the account chosen in [values] and the types from the rules on
  /// it, each type once (a type that is a subconto of the account appears as
  /// its subconto field).
  List<FieldMeta> expand(
    Iterable<FieldMeta> metaFields, {
    JsonMap values = const {},
    Map<String, AccountMeta> accounts = const {},
    Map<String, SubcontoKind> kinds = const {},
  }) => [
    for (final f in metaFields)
      if (f.kind == FieldKind.analytics)
        ..._typeFields(f, fields, named: _several(metaFields))
      else if (f.kind == FieldKind.costAddress)
        ..._addressFields(
          f,
          _addressOf(values[f.name]).account,
          accounts,
          kinds,
        )
      else
        f,
  ];

  /// The columns of a table part with each block replaced by its columns: a
  /// column per type for the block of a row; for «Адреса витрат», the account,
  /// its subconto (`<поле>.s1`…, with the kind following the account of the
  /// row) and a column per type, blank in a row whose account in [accounts] has
  /// the type as its subconto, so that each type appears once in a row.
  List<FieldMeta> expandColumns(
    Iterable<FieldMeta> metaFields, {
    Map<String, AccountMeta> accounts = const {},
  }) => [
    for (final f in metaFields)
      if (f.kind == FieldKind.analytics)
        ..._typeFields(f, fields, named: _several(metaFields))
      else if (f.kind == FieldKind.costAddress) ...[
        _accountField(f),
        // The parts the address declares (the item of expenses, the division,
        // the product) get a column each, shown where the account of the row
        // keeps the kind. A kind that is also one of the organization's types
        // is a single column on every account, holding the subconto or the
        // type. A hidden part is a kind the address does not take (the division
        // for wages comes from the personnel record): it gets no column, and
        // neither does its type.
        if (_kindParts(f).isNotEmpty)
          for (final p in _kindParts(f).where((p) => !p.hidden))
            fields.any((t) => t.type == _kindOf(p))
                ? _part(f, p)
                : _part(
                    f,
                    p,
                  ).copyWith(visibleWhen: _subcontoOf(_kindOf(p), f, accounts))
        else
          for (var i = 1; i <= _subcontoSlots; i++)
            FieldMeta(
              name: '${f.name}.s$i',
              label: 'Аналітика $i',
              kind: FieldKind.ref,
              subcontoOf: SubcontoOf(
                accountField: '${f.name}.account',
                index: i,
              ),
            ),
        for (final t in fields)
          if (!_kindParts(f).any((p) => _kindOf(p) == t.type))
            t
                .valueField(
                  '${f.name}.$_analytics.${t.type}',
                  visibleWhen: _notSubcontoOf(
                    t.type,
                    '${f.name}.account',
                    accounts,
                  ),
                )
                .copyWith(readOnly: f.readOnly ? true : null),
      ] else
        f,
  ];

  /// Copies [values], adding each value of the blocks of [metaFields] under the
  /// name of its field ([expand], [expandColumns]) and its text under
  /// `<name>$`: the text the form set when the value was chosen or the one the
  /// server gave with the row (`expense.analytics.expense_item$`), otherwise
  /// [names] of the value (a card read by its id). The block itself stays as it
  /// is. If [values] has no block values, returns the same object.
  JsonMap flatten(
    JsonMap values,
    Iterable<FieldMeta> metaFields, {
    Map<String, AccountMeta> accounts = const {},
    String? Function(String id)? names,
  }) {
    JsonMap? out;
    void put(String name, String? id, {String? path}) {
      if (id == null) return;
      final o = out ??= {...values};
      o[name] = id;
      final repr =
          values['$name\$'] ??
          (path == null ? null : values['$path\$']) ??
          names?.call(id);
      if (repr != null) o['$name\$'] = repr;
    }

    for (final f in metaFields) {
      if (f.kind == FieldKind.analytics) {
        for (final e in _blockOf(values[f.name]).entries) {
          put('${f.name}.${e.key}', e.value);
        }
      } else if (f.kind == FieldKind.costAddress) {
        final a = _addressOf(values[f.name]);
        if (a.account case final account?) {
          (out ??= {...values})['${f.name}.account'] = account;
        }
        for (final e in a.analytics.entries) {
          put('${f.name}.$_analytics.${e.key}', e.value);
        }
        final codes = accounts[a.account]?.subconto ?? const <String>[];
        for (var i = 0; i < codes.length && i < _subcontoSlots; i++) {
          put(
            '${f.name}.s${i + 1}',
            a.analytics[codes[i]],
            path: '${f.name}.$_analytics.${codes[i]}',
          );
        }
      }
    }
    return out ?? values;
  }

  /// Applies an edit of the block field [name] of [metaFields] to [value].
  /// Returns the block field and its new value (the other types keep their
  /// values; an empty value drops its type), or `null` if [name] is not a field
  /// of a block. A new account of an address drops the values of those subconto
  /// of the old account that the new one does not have.
  ///
  /// [path] is what changed, for `doc.recalculate {changed}`: the type rather
  /// than the whole block (`analytics.<код>`, `costAddress.analytics.<код>`,
  /// `costAddress.account`; for a subconto `costAddress.s1`, the type of that
  /// subconto of the account). This way the server can tell a removed cost
  /// object from a typed value (a value derived from the object is removed with
  /// it, even in a draft not yet saved).
  static ({String field, Object? value, String path})? assign(
    JsonMap values,
    Iterable<FieldMeta> metaFields,
    String name,
    Object? value, {
    Map<String, AccountMeta> accounts = const {},
  }) {
    for (final f in metaFields) {
      if (!isBlock(f) || !name.startsWith('${f.name}.')) continue;
      final rest = name.substring(f.name.length + 1);
      final id = switch (value) {
        final String s when s.trim().isNotEmpty => s.trim(),
        _ => null,
      };
      if (f.kind == FieldKind.analytics) {
        final block = Map<String, String>.of(_blockOf(values[f.name]));
        id == null ? block.remove(rest) : block[rest] = id;
        return (field: f.name, value: block.isEmpty ? null : block, path: name);
      }
      final a = _addressOf(values[f.name]);
      final analytics = Map<String, String>.of(a.analytics);
      var account = a.account;
      // The slot of a subconto (`s1`…`s3`): its index among the subconto of the
      // account.
      final slot = _slotNames.indexOf(rest);
      var path = name;
      if (rest == _account) {
        account = id;
        final before = accounts[a.account]?.subconto ?? const <String>[];
        final after = accounts[id]?.subconto ?? const <String>[];
        for (final code in before) {
          if (!after.contains(code)) analytics.remove(code);
        }
      } else if (slot >= 0) {
        final codes = accounts[account]?.subconto ?? const <String>[];
        final i = slot;
        if (i >= codes.length) {
          return (field: f.name, value: values[f.name], path: name);
        }
        id == null ? analytics.remove(codes[i]) : analytics[codes[i]] = id;
        path = '${f.name}.$_analytics.${codes[i]}';
      } else if (rest.startsWith('$_analytics.')) {
        final code = rest.substring(_analytics.length + 1);
        id == null ? analytics.remove(code) : analytics[code] = id;
      } else {
        return null;
      }
      if (account == null && analytics.isEmpty) {
        return (field: f.name, value: null, path: path);
      }
      return (
        path: path,
        field: f.name,
        value: {
          _account: ?account,
          if (analytics.isNotEmpty) _analytics: analytics,
        },
      );
    }
    return null;
  }

  /// The ids of the block values (of [metaFields]) in [values] that have no
  /// text yet, each with its catalog, so that the form can read their names.
  List<({String catalog, String id})> unnamed(
    JsonMap values,
    Iterable<FieldMeta> metaFields,
  ) {
    final out = <({String catalog, String id})>[];
    // [of] is the part of an address that declares the kind (its catalog).
    void add(String name, String code, String? id, {FieldMeta? of}) {
      if (id == null || values['$name\$'] != null) return;
      final t = fields.where((t) => t.type == code).firstOrNull;
      final catalog = t?.values.catalog ?? of?.refType;
      if (catalog != null) out.add((catalog: catalog, id: id));
    }

    for (final f in metaFields) {
      if (f.kind == FieldKind.analytics) {
        for (final e in _blockOf(values[f.name]).entries) {
          add('${f.name}.${e.key}', e.key, e.value);
        }
      } else if (f.kind == FieldKind.costAddress) {
        for (final e in _addressOf(values[f.name]).analytics.entries) {
          add(
            '${f.name}.$_analytics.${e.key}',
            e.key,
            e.value,
            of: _kindParts(f).where((p) => _kindOf(p) == e.key).firstOrNull,
          );
        }
      }
    }
    return out;
  }

  /// The field of each type of [types] for the block [block]. With [named], the
  /// label also names the block («Аналітика Дт: Проєкт»): otherwise a form with
  /// several blocks (the sides of an entry of a manual operation) would have
  /// several columns with the same name.
  static List<FieldMeta> _typeFields(
    FieldMeta block,
    List<AnalyticsField> types, {
    bool named = false,
  }) => [
    for (final t in types)
      t
          .valueField('${block.name}.${t.type}')
          .copyWith(
            readOnly: block.readOnly ? true : null,
            label: named ? '${block.label}: ${t.label}' : null,
          ),
  ];

  /// Whether [metaFields] have more than one block «Аналітика».
  static bool _several(Iterable<FieldMeta> metaFields) =>
      metaFields.where((f) => f.kind == FieldKind.analytics).length > 1;

  /// The condition for showing the row column of type [code]: the account in
  /// [accountField] is none of the [accounts] that have the type as a subconto
  /// (there the subconto column holds its value); `null` if no account has it.
  static Condition? _notSubcontoOf(
    String code,
    String accountField,
    Map<String, AccountMeta> accounts,
  ) {
    final having = [
      for (final a in accounts.values)
        if (a.subconto.contains(code)) a.code,
    ];
    return having.isEmpty ? null : Condition.fieldNotIn(accountField, having);
  }

  /// The account of [address]: its part `account` when the address declares
  /// it (the hint and the choice of the accounts), named by the address.
  static FieldMeta _accountField(FieldMeta address) {
    final part = address.parts.where((p) => p.name == _account).firstOrNull;
    if (part != null) {
      return part.copyWith(
        name: '${address.name}.account',
        label: address.label,
        required: address.required,
        readOnly: address.readOnly ? true : null,
        hint: part.hint ?? address.hint,
      );
    }
    return FieldMeta(
      name: '${address.name}.account',
      label: address.label,
      kind: FieldKind.account,
      required: address.required,
      readOnly: address.readOnly,
      hint: address.hint,
    );
  }

  /// The parts of [address] that hold analytics values by kind.
  static List<FieldMeta> _kindParts(FieldMeta address) => [
    for (final p in address.parts)
      if (p.name.startsWith('$_analytics.')) p,
  ];

  /// The kind code of a part named `analytics.<code>`.
  static String _kindOf(FieldMeta part) =>
      part.name.substring(_analytics.length + 1);

  /// The part [p] of [address] as a field of the form: named by the
  /// address (`expense.analytics.expense_item`, the path of the server).
  static FieldMeta _part(FieldMeta address, FieldMeta p) => p.copyWith(
    name: '${address.name}.${p.name}',
    readOnly: address.readOnly ? true : null,
  );

  /// The condition for showing the column of kind [code]: the account of the
  /// row keeps it as a subconto. `null` if no account of [accounts] does (the
  /// column is then always shown).
  static Condition? _subcontoOf(
    String code,
    FieldMeta address,
    Map<String, AccountMeta> accounts,
  ) {
    final having = [
      for (final a in accounts.values)
        if (a.subconto.contains(code)) a.code,
    ];
    return having.isEmpty
        ? null
        : Condition.fieldIn('${address.name}.account', having);
  }

  /// The «Адреса витрат» fields of a header: the account, its subconto by kind,
  /// and the types the rules allow on the account (required where a rule
  /// requires it), each type once. A kind the address declares hidden gets no
  /// field.
  List<FieldMeta> _addressFields(
    FieldMeta address,
    String? account,
    Map<String, AccountMeta> accounts,
    Map<String, SubcontoKind> kinds,
  ) {
    final out = [_accountField(address)];
    if (account == null) return out;
    final codes = accounts[account]?.subconto ?? const <String>[];
    for (var i = 0; i < codes.length && i < _subcontoSlots; i++) {
      // Use the part the address declares for the kind (its label, hint and
      // choice), otherwise the subconto of the account by its number.
      final part = _kindParts(address)
          .where((p) => _kindOf(p) == codes[i])
          .firstOrNull;
      if (part != null) {
        // A hidden part means the address does not take the kind (the division
        // for wages comes from the personnel record), so there is no field.
        if (!part.hidden) out.add(_part(address, part));
        continue;
      }
      final kind = kinds[codes[i]];
      out.add(
        FieldMeta(
          name: '${address.name}.$_analytics.${codes[i]}',
          label: 'Аналітика ${i + 1}: ${kind?.label ?? codes[i]}',
          kind: FieldKind.ref,
          refType: kind?.refType ?? codes[i],
          readOnly: address.readOnly,
        ),
      );
    }
    final hidden = {
      for (final p in _kindParts(address))
        if (p.hidden) _kindOf(p),
    };
    for (final t in fields) {
      // A type the address hides gets no field even where the rules keep it on
      // the account: the server takes its value from elsewhere («Підрозділ» of
      // the wages comes from the personnel record).
      if (codes.contains(t.type) || hidden.contains(t.type)) continue;
      final presence = t.presenceOn(account);
      if (presence == null || presence == Presence.forbidden) continue;
      out.add(
        t
            .valueField(
              '${address.name}.$_analytics.${t.type}',
              required: presence == Presence.required,
            )
            .copyWith(readOnly: address.readOnly ? true : null),
      );
    }
    return out;
  }

  /// The values of a block (`{"<код>": "<id>"}`); empty for anything else.
  static Map<String, String> _blockOf(Object? v) => {
    if (v is Map)
      for (final e in v.entries)
        if (e.key is String &&
            e.value is String &&
            (e.value as String).isNotEmpty)
          e.key as String: e.value as String,
  };

  static ({String? account, Map<String, String> analytics}) _addressOf(
    Object? v,
  ) {
    if (v is! Map) return (account: null, analytics: const {});
    final account = v[_account];
    return (
      account: account is String && account.isNotEmpty ? account : null,
      analytics: _blockOf(v[_analytics]),
    );
  }
}

/// The source of a block value the document filled in without the accountant
/// (`analyticsDefaults` of `doc.get` / `doc.recalculate`): a rule of the
/// organization, a field of the document («з договору») or the cost object of
/// the row. The form shows [label] under the field, like a server hint about
/// its state.
class AnalyticsDefault {
  const AnalyticsDefault({required this.source, required this.label});

  /// `RULE`, `FIELD` or `COST_OBJECT`.
  final String source;

  /// The hint text («з договору»): always from the server; the client adds no
  /// words to it.
  final String label;

  /// The `analyticsDefaults` hints keyed by the paths of the field states
  /// (`analytics.projects.project`, or `services/0/analytics.x` for a cell).
  /// The server names a value of a row `services.0.analytics.x` or
  /// `services[0].analytics.x`.
  static Map<String, String> hintsFrom(Object? json) {
    if (json is! Map) return const {};
    final out = <String, String>{};
    for (final e in json.entries) {
      final v = e.value;
      if (e.key is! String || v is! Map) continue;
      final d = AnalyticsDefault(
        source: '${v['source'] ?? ''}',
        label: '${v['label'] ?? ''}',
      );
      // A value without the server's words has no hint.
      if (d.label.isEmpty) continue;
      out[statePathOf(e.key as String)] = d.label;
    }
    return out;
  }

  /// `services.0.analytics.x` / `services[0].analytics.x` →
  /// `services/0/analytics.x`; a header path is unchanged.
  static String statePathOf(String path) {
    final m = RegExp(r'^([^.\[]+)(?:\[(\d+)\]|\.(\d+))\.(.+)$')
        .firstMatch(path);
    if (m == null) return path;
    return '${m.group(1)}/${m.group(2) ?? m.group(3)}/${m.group(4)}';
  }
}
