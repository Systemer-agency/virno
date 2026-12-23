import '../json.dart';

/// A condition on the values of a form (the server's `Condition`): the single
/// language of `FieldMeta.visibleWhen`, `requiredWhen`, `readOnlyWhen` and
/// `ChoiceParamMeta.when`. Exactly one form is set: `{field, in: [...]}`,
/// `{field, notIn: [...]}`, `{and: [...]}` or `{or: [...]}`; anything else
/// never holds.
///
/// The server has the final say (`fieldStates` of the instance); the client
/// evaluates a condition only to react before the answer arrives.
class Condition {
  const Condition({
    this.field,
    this.anyOf,
    this.notIn,
    this.and = const [],
    this.or = const [],
  });

  /// [field] has one of [values].
  const Condition.fieldIn(String this.field, List<String> values)
    : anyOf = values,
      notIn = null,
      and = const [],
      or = const [];

  /// [field] has none of [values].
  const Condition.fieldNotIn(String this.field, List<String> values)
    : anyOf = null,
      notIn = values,
      and = const [],
      or = const [];

  /// Every condition holds.
  const Condition.all(List<Condition> conditions)
    : field = null,
      anyOf = null,
      notIn = null,
      and = conditions,
      or = const [];

  /// At least one condition holds.
  const Condition.any(List<Condition> conditions)
    : field = null,
      anyOf = null,
      notIn = null,
      and = const [],
      or = conditions;

  factory Condition.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return Condition(
      field: r.optString('field'),
      anyOf: r.has('in') ? r.stringList('in') : null,
      notIn: r.has('notIn') ? r.stringList('notIn') : null,
      and: [for (final c in r.mapList('and')) Condition.fromJson(c)],
      or: [for (final c in r.mapList('or')) Condition.fromJson(c)],
    );
  }

  /// The condition under [key] of a metadata object, `null` when absent.
  static Condition? optFrom(JsonReader r, String key) =>
      switch (r.optMap(key)) {
        final JsonMap m => Condition.fromJson(m),
        null => null,
      };

  /// Field the condition reads (`in` / `notIn`).
  final String? field;

  /// `in`: the value of [field] is one of these.
  final List<String>? anyOf;

  /// `notIn`: the exact negation of `in`.
  final List<String>? notIn;
  final List<Condition> and;
  final List<Condition> or;

  /// Whether the condition holds; [get] returns the value of a form field. A
  /// malformed condition (no form or several) is false, as on the server.
  bool holds(Object? Function(String field) get) {
    final f = field;
    final any = anyOf;
    final none = notIn;
    if (f != null && and.isEmpty && or.isEmpty) {
      if (any != null && none == null) {
        final text = conditionText(get(f));
        return text != null && any.contains(text);
      }
      if (none != null && any == null) {
        final text = conditionText(get(f));
        return text == null || !none.contains(text);
      }
      return false;
    }
    if (f != null || any != null || none != null) return false;
    if (and.isNotEmpty && or.isEmpty) return and.every((c) => c.holds(get));
    if (or.isNotEmpty && and.isEmpty) return or.any((c) => c.holds(get));
    return false;
  }

  /// [holds] over the values of a form: a field is read from the table [row] if
  /// the table has it ([rowFields], or the keys of the row if not given),
  /// otherwise from the header / card [values], following the server's scope
  /// rule.
  bool holdsIn(JsonMap values, {JsonMap? row, Set<String>? rowFields}) => holds(
    (name) {
      if (row != null && (rowFields?.contains(name) ?? row.containsKey(name))) {
        return row[name];
      }
      return values[name];
    },
  );

  /// Every field the condition reads, nested conditions included.
  Iterable<String> get fields sync* {
    if (field case final f?) yield f;
    for (final c in and) {
      yield* c.fields;
    }
    for (final c in or) {
      yield* c.fields;
    }
  }

  JsonMap toJson() => {
    'field': ?field,
    'in': ?anyOf,
    'notIn': ?notIn,
    if (and.isNotEmpty) 'and': [for (final c in and) c.toJson()],
    if (or.isNotEmpty) 'or': [for (final c in or) c.toJson()],
  };

  /// The string a condition compares (LIVR 2.5 `required_if` / `when`, like the
  /// server's `condition_text`): `""` for an empty value (absent, `null`, a
  /// blank string, an empty list), strings unchanged, `true` / `false`, numbers
  /// without a trailing `.0`; `null` for an object or a non-empty list, which
  /// is in no list.
  static String? conditionText(Object? value) => switch (value) {
    null => '',
    final String s => s.trim().isEmpty ? '' : s,
    final bool b => b ? 'true' : 'false',
    final int i => i.toString(),
    final double d =>
      d.isFinite && d == d.truncateToDouble() && d.abs() < 1e15
          ? d.toInt().toString()
          : d.toString(),
    final List<Object?> l => l.isEmpty ? '' : null,
    _ => null,
  };
}
