/// LIVR error codes → Ukrainian field messages, word for word as the server
/// writes them (`engine/crates/engine/src/platform/api/usecase/messages.rs`): a
/// field error found on the client reads exactly like the one the server would
/// return for the same value.
library;

import 'package:livr/livr.dart';

import '../models/meta.dart';
import 'livr_rules.dart';
import '../format/plural.dart';

/// How a field is named in messages.
class LivrFieldLabel {
  const LivrFieldLabel({this.label, this.row, this.kind, this.blankText});

  /// Human label (`Сума`); `null` → the message names the path.
  final String? label;

  /// Row prefix of table rows (`Товари, рядок 3`).
  final String? row;

  /// Kind of a metadata field (some texts depend on it).
  final FieldKind? kind;

  /// What the required field left blank asks for ([FieldMeta.blankText]).
  final String? blankText;
}

/// One part of a path into the data.
sealed class PathSeg {
  const PathSeg();
}

class FieldSeg extends PathSeg {
  const FieldSeg(this.name);
  final String name;
}

class IndexSeg extends PathSeg {
  const IndexSeg(this.index);
  final int index;
}

/// `[goods, 2, qty]` → `goods[2].qty`.
String pathText(List<PathSeg> path) {
  final out = StringBuffer();
  for (final seg in path) {
    switch (seg) {
      case FieldSeg(:final name):
        if (out.isNotEmpty) out.write('.');
        out.write(name);
      case IndexSeg(:final index):
        out.write('[$index]');
    }
  }
  return out.toString();
}

/// A translated error: the path of the field and its message.
class LivrFieldError {
  const LivrFieldError(this.path, this.segments, this.message);

  final String path;
  final List<PathSeg> segments;
  final String message;

  @override
  String toString() => '$path: $message';
}

/// The `(name, args)` pairs of the rules of a field.
List<(String, Object?)> ruleList(Object? rules) => switch (rules) {
  final String name => [(name, null)],
  final Map<Object?, Object?> m => [
    for (final e in m.entries) ('${e.key}', e.value),
  ],
  final List<Object?> items => [for (final i in items) ...ruleList(i)],
  _ => const [],
};

(String, Object?)? _findRule(Object? rules, List<String> names) {
  for (final r in ruleList(rules)) {
    if (names.contains(r.$1)) return r;
  }
  return null;
}

Map<Object?, Object?>? _objectSchema(Object? rules, String rule) {
  final found = _findRule(rules, [rule]);
  if (found == null) return null;
  final args = found.$2;
  if (args is Map) return args;
  if (args is List && args.isNotEmpty && args.first is Map) {
    return args.first as Map<Object?, Object?>;
  }
  return null;
}

Object? _listItemRules(Object? rules) => _findRule(rules, ['list_of'])?.$2;

String? _numberArg(Object? args, int index) {
  Object? v;
  if (args is List) {
    if (index >= args.length) return null;
    v = args[index];
  } else if (index == 0) {
    v = args;
  } else {
    return null;
  }
  return switch (v) {
    final num n => n == n.truncate() ? '${n.toInt()}' : '$n',
    final String s => s,
    _ => null,
  };
}

Object? _valueAt(Object? data, List<PathSeg> path) {
  Object? v = data;
  for (final seg in path) {
    switch (seg) {
      case FieldSeg(:final name):
        if (v is! Map) return null;
        v = v[name];
      case IndexSeg(:final index):
        if (v is! List || index >= v.length) return null;
        v = v[index];
    }
  }
  return v;
}

String _valueText(Object? v) => switch (v) {
  null => '',
  final String s => s,
  final num n => n == n.truncate() && n.abs() < 9e15 ? '${n.toInt()}' : '$n',
  _ => '$v',
};

String? _numberLimit(String rule) => kernelNumberTypes[rule]?.limitText;

/// The options object of a LIVR 2.5 rule (`{iso_date: {min: …}}`).
Map<Object?, Object?>? _options(Object? args) => switch (args) {
  final Map<Object?, Object?> m => m,
  [final Map<Object?, Object?> m, ...] => m,
  _ => null,
};

/// A bound of `iso_date` / `iso_datetime` for a message: the date as
/// written, the relative words in Ukrainian (`today` → «сьогоднішньої
/// дати»); bounds of `iso_datetime` are in UTC.
String? _dateBound(
  Object? rules,
  String rule,
  String option, {
  bool utc = false,
}) {
  final r = _findRule(rules, [rule]);
  final bound = r == null ? null : _options(r.$2)?[option];
  if (bound is! String) return null;
  final relative = switch (bound) {
    'today' => 'сьогоднішньої дати',
    'yesterday' => 'вчорашньої дати',
    'tomorrow' => 'завтрашньої дати',
    _ => null,
  };
  return switch ((relative, utc)) {
    (final String word, false) => word,
    (final String word, true) => '$word (UTC)',
    (null, true) when !bound.contains('T') => '$bound (UTC)',
    _ => bound,
  };
}

/// The bounds of `list_length`: `2`, `[1, 10]` or `{min: 1, max: 10}`.
({String? min, String? max}) _listLength(Object? rules) {
  final args = _findRule(rules, ['list_length'])?.$2;
  final options = _options(args);
  if (options != null) {
    return (
      min: _numberArg(options['min'], 0),
      max: _numberArg(options['max'], 0),
    );
  }
  if (args is List && args.length > 1) {
    return (min: _numberArg(args, 0), max: _numberArg(args, 1));
  }
  final exact = _numberArg(args, 0);
  return (min: exact, max: exact);
}

/// The problem text of a code (lowercase, after «Поле «…»: »).
String livrProblem(String code, Object? rules, Object? value, FieldKind? kind) {
  final text = _valueText(value);
  switch (code) {
    case 'FORMAT_ERROR':
      final names = [for (final r in ruleList(rules)) r.$1];
      if (names.contains('string') ||
          kind == FieldKind.string ||
          kind == FieldKind.text) {
        return 'очікується текст';
      }
      if (names.any(
        (n) => const {
          'any_object',
          'object',
          'nested_object',
          'variable_object',
        }.contains(n),
      )) {
        return 'очікується об\'єкт';
      }
      if (names.any(
        (n) => const {
          'list_of',
          'list_of_objects',
          'list_of_different_objects',
          'not_empty_list',
        }.contains(n),
      )) {
        return 'очікується список';
      }
      return 'некоректний формат значення';
    case 'NOT_INTEGER':
      return 'очікується ціле число';
    case 'NOT_POSITIVE_INTEGER':
      return 'очікується ціле додатне число';
    case 'NOT_DECIMAL' || 'NOT_NUMBER':
      return 'очікується число';
    case 'NOT_POSITIVE_DECIMAL':
      return 'очікується додатне число';
    case 'TOO_LOW':
      final r = _findRule(rules, ['min_number', 'number_between']);
      final min = r == null ? null : _numberArg(r.$2, 0);
      return min == null
          ? 'значення замале'
          : 'значення має бути не менше $min';
    case 'TOO_HIGH':
      final r = _findRule(rules, ['max_number', 'number_between']);
      final max = r == null
          ? null
          : _numberArg(r.$2, r.$1 == 'number_between' ? 1 : 0);
      return max == null
          ? 'значення завелике'
          : 'значення має бути не більше $max';
    case 'TOO_SHORT':
      final r = _findRule(rules, [
        'min_length',
        'length_between',
        'length_equal',
      ]);
      final n = r == null ? null : _numberArg(r.$2, 0);
      return n == null
          ? 'занадто короткий текст'
          : 'має бути щонайменше ${_counted(n, 'символ', 'символи', 'символів')}';
    case 'TOO_LONG':
      final r = _findRule(rules, [
        'max_length',
        'length_between',
        'length_equal',
      ]);
      final n = r == null
          ? null
          : _numberArg(r.$2, r.$1 == 'length_between' ? 1 : 0);
      return n == null
          ? 'занадто довгий текст'
          : 'має бути не більше ${_counted(n, 'символу', 'символів', 'символів')}';
    case 'WRONG_EMAIL':
      return 'некоректна адреса електронної пошти';
    case 'WRONG_URL':
      return 'некоректна веб-адреса';
    case 'WRONG_DATE':
      return 'некоректна дата (очікується РРРР-ММ-ДД)';
    case 'DATE_OUT_OF_RANGE':
      return 'дата «${text.trim()}» поза допустимим діапазоном: рік має бути '
          'від $minDateYear до $maxDateYear';
    // The length of a Ukrainian IBAN is the `like` after `iban`: both give the
    // text of the one IBAN policy, naming the value.
    case 'WRONG_FORMAT' when _findRule(rules, ['iban']) != null:
      return ibanProblemText(value is String ? value : text);
    case 'WRONG_FORMAT':
      return 'значення не відповідає формату';
    case 'FIELDS_NOT_EQUAL':
      return 'значення не збігаються';
    case 'NOT_ALLOWED_VALUE':
      final r = _findRule(rules, ['one_of', 'eq']);
      final allowed = <String>[];
      if (r != null) {
        final args = r.$2;
        if (args is List) {
          final items = args.length == 1 && args.first is List
              ? args.first as List
              : args;
          allowed.addAll(items.map(_valueText));
        } else {
          allowed.add(_valueText(args));
        }
      }
      if (allowed.isEmpty || kind == FieldKind.enum_) {
        return 'недопустиме значення «$text»';
      }
      return 'недопустиме значення «$text» (допустимі: ${allowed.join(', ')})';
    case 'WRONG_UUID':
      return kind == FieldKind.ref
          ? 'некоректне посилання'
          : 'некоректний ідентифікатор';
    case 'WRONG_IBAN':
      return ibanProblemText(value is String ? value : text);
    case 'NOT_DIGITS':
      return 'очікуються лише цифри';
    case 'TOO_MANY_DECIMALS':
      final r = _findRule(rules, ['max_decimals']);
      final n = r == null ? null : _numberArg(r.$2, 0);
      return n == null
          ? 'забагато знаків після коми'
          : 'має бути не більше ${_counted(n, 'знака', 'знаків', 'знаків')} після коми';
    case 'DATE_TOO_EARLY':
      final bound = _dateBound(rules, 'iso_date', 'min');
      return bound == null
          ? 'дата занадто рання'
          : 'дата має бути не раніше $bound';
    case 'DATE_TOO_LATE':
      final bound = _dateBound(rules, 'iso_date', 'max');
      return bound == null
          ? 'дата занадто пізня'
          : 'дата має бути не пізніше $bound';
    case 'WRONG_DATETIME':
      return 'некоректні дата й час (очікується РРРР-ММ-ДДTгг:хх зі зсувом, '
          'наприклад 2026-10-29T10:00+02:00)';
    case 'DATETIME_TOO_EARLY':
      final bound = _dateBound(rules, 'iso_datetime', 'min', utc: true);
      return bound == null
          ? 'дата й час занадто ранні'
          : 'дата й час мають бути не раніше $bound';
    case 'DATETIME_TOO_LATE':
      final bound = _dateBound(rules, 'iso_datetime', 'max', utc: true);
      return bound == null
          ? 'дата й час занадто пізні'
          : 'дата й час мають бути не пізніше $bound';
    case 'TOO_FEW_ITEMS':
      final min = _listLength(rules).min;
      return min == null
          ? 'замало елементів'
          : 'кількість елементів має бути не менше $min';
    case 'TOO_MANY_ITEMS':
      final max = _listLength(rules).max;
      return max == null
          ? 'забагато елементів'
          : 'кількість елементів має бути не більше $max';
    case 'NOT_UNIQUE_ITEMS':
      return 'елементи списку повторюються';
    case 'WRONG_AMOUNT':
      return 'некоректна сума';
    case 'WRONG_QTY':
      return 'некоректна кількість';
    case 'WRONG_PRICE':
      return 'некоректна ціна';
    case 'WRONG_RATE':
      return 'некоректний курс';
    case 'WRONG_NUMBER':
      return 'некоректне число';
    case 'NUMBER_OUT_OF_RANGE':
      final r = _findRule(rules, ['amount', 'qty', 'price', 'rate']);
      final limit = r == null ? null : _numberLimit(r.$1);
      return limit == null
          ? 'значення перевищує допустиму межу'
          : 'значення перевищує допустиму межу ±$limit';
    case 'WRONG_PERIOD':
      return 'некоректний місяць (очікується РРРР-ММ)';
    case 'WRONG_ACCOUNT':
      return 'некоректний код рахунку';
    case 'WRONG_ANALYTIC_TYPE_CODE':
      return 'некоректний код виду аналітики';
    case 'NOT_BOOLEAN':
      return kind == FieldKind.bool_
          ? 'очікується так/ні'
          : 'очікується так/ні (true або false)';
    default:
      return 'некоректне значення ($code)';
  }
}

/// «1 знак», «2 знаки», «5 знаків».
String _signs(int n) => counted(n, 'знак', 'знаки', 'знаків');

/// The number from a rule argument ([_numberArg]) with the noun agreeing with
/// it, as the server words it (`messages.rs`); a non-integer takes «many».
String _counted(String n, String one, String few, String many) {
  final v = int.tryParse(n);
  return v == null ? '$n $many' : counted(v, one, few, many);
}

/// An IBAN in groups of four characters (`UA21 3223 1300 …`).
String groupIban(String iban) {
  final s = iban.replaceAll(RegExp(r'\s'), '').toUpperCase();
  return [
    for (var i = 0; i < s.length; i += 4)
      s.substring(i, i + 4 > s.length ? s.length : i + 4),
  ].join(' ');
}

/// Why the rules of an IBAN field rejected [value], naming it (starts in
/// lowercase, to follow «Поле «IBAN»: »): the same texts as the server's
/// (`kernel::requisites::iban_problem`). The rules have already decided that
/// the value is wrong; this only says which part of ISO 13616 it breaks.
String ibanProblemText(String value) {
  final s = value.replaceAll(RegExp(r'\s'), '').toUpperCase();
  final shown = groupIban(s);
  final len = _signs(s.length);
  if (!RegExp(r'^[A-Z0-9]*$').hasMatch(s)) {
    return 'IBAN «$shown» містить недопустимі символи: лише латинські літери '
        'й цифри (UA і 27 цифр)';
  }
  if (!RegExp(r'^[A-Z]{2}[0-9]{2}').hasMatch(s)) {
    return '«$shown» не є номером IBAN: IBAN має починатися з коду країни (дві '
        'латинські літери, для України — UA) і двох контрольних цифр; '
        'український IBAN — 29 знаків, наприклад UA21 3223 1300 0002 6007 '
        '2335 6600 1';
  }
  if (s.startsWith('UA')) {
    if (s.length != 29) {
      return 'IBAN «$shown» містить $len, а IBAN українського банку — 29 '
          'знаків (UA і 27 цифр)';
    }
    if (!RegExp(r'^UA[0-9]{27}$').hasMatch(s)) {
      return 'IBAN «$shown» містить недопустимі символи: лише латинські '
          'літери й цифри (UA і 27 цифр)';
    }
  } else if (s.length < 15 || s.length > 34) {
    return 'IBAN «$shown» містить $len, а має містити від 15 до 34 символів '
        '(ISO 13616)';
  }
  return 'IBAN «$shown»: контрольна сума не збігається (ISO 13616, mod 97) — '
      'перевірте цифри';
}

String _lowercaseFirst(String s) =>
    s.isEmpty ? s : s[0].toLowerCase() + s.substring(1);

/// The LIVR code for a required value that is absent, taken from the LIVR
/// library itself (what its rule `required` gives for no value): the client
/// spells no LIVR code that is also a code of a closed list of the server
/// (`Presence.required`, enum-code-literals).
final String livrRequiredCode = () {
  final result = Validator.untyped({'value': 'required'}).validate(const {});
  final errors = result is ValidationFailure ? result.errors : null;
  return errors is Map ? '${errors['value']}' : '';
}();

/// The message of one error.
String livrMessage(
  String code,
  String path,
  LivrFieldLabel label,
  Object? rules,
  Object? value,
) {
  final required = code == livrRequiredCode || code == 'CANNOT_BE_EMPTY';
  final l = label.label;
  final text = switch ((l, required)) {
    (_, true) when label.blankText != null => label.blankText!,
    (final String l, true) => 'Не заповнено поле «$l»',
    (null, true) => 'Не заповнено параметр «$path»',
    (final String l, false) =>
      'Поле «$l»: ${livrProblem(code, rules, value, label.kind)}',
    (null, false) =>
      'Параметр «$path»: ${livrProblem(code, rules, value, label.kind)}',
  };
  final row = label.row;
  return row == null ? text : '$row: ${_lowercaseFirst(text)}';
}

/// Errors of a validation (`ValidationFailure.errors`) as field messages,
/// in the order of the schema. [label] names a field by its path.
List<LivrFieldError> translateLivrErrors(
  Object errors,
  Map<Object?, Object?> schema,
  Object? data,
  LivrFieldLabel Function(List<PathSeg> path) label,
) {
  if (errors is! Map) {
    return const [LivrFieldError('', [], 'Параметри мають бути об\'єктом')];
  }
  final flat = <(List<PathSeg>, String, Object?)>[];
  _walkObject(errors, schema, [], flat);
  return [
    for (final (path, code, rules) in flat)
      LivrFieldError(
        pathText(path),
        path,
        livrMessage(
          code,
          pathText(path),
          label(path),
          rules,
          _valueAt(data, path),
        ),
      ),
  ];
}

void _flatten(
  Object? tree,
  Object? rules,
  List<PathSeg> path,
  List<(List<PathSeg>, String, Object?)> out,
) {
  switch (tree) {
    case final String code:
      out.add((List.of(path), code, rules));
    case final Map<Object?, Object?> fields:
      _walkObject(fields, _objectSchema(rules, 'nested_object'), path, out);
    case final List<Object?> items:
      final itemObject = _objectSchema(rules, 'list_of_objects');
      final itemRules = _listItemRules(rules);
      for (var i = 0; i < items.length; i++) {
        final item = items[i];
        if (item == null) continue;
        path.add(IndexSeg(i));
        if (itemObject != null && item is Map) {
          _walkObject(item, itemObject, path, out);
        } else if (itemObject != null && item is String) {
          out.add((List.of(path), item, 'any_object'));
        } else {
          _flatten(item, itemRules, path, out);
        }
        path.removeLast();
      }
  }
}

void _walkObject(
  Map<Object?, Object?> fields,
  Map<Object?, Object?>? schema,
  List<PathSeg> path,
  List<(List<PathSeg>, String, Object?)> out,
) {
  final keys = <Object?>[
    if (schema != null)
      for (final k in schema.keys)
        if (fields.containsKey(k)) k,
  ];
  for (final k in fields.keys) {
    if (!keys.contains(k)) keys.add(k);
  }
  for (final key in keys) {
    path.add(FieldSeg('$key'));
    _flatten(fields[key], schema?[key], path, out);
    path.removeLast();
  }
}
