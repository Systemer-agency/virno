/// The custom LIVR rules of the API for dart-livr: the same rules the
/// server registers (`engine/crates/engine/src/platform/api/usecase/rules.rs`),
/// so a form is checked on the client by the very schemas the server publishes
/// in `meta.documentTypes[].livr` and `meta.catalogTypes[].livr`.
///
/// Like the server rules, every rule skips empty values (`null`, `""`) and a
/// valid value becomes its canonical string (`"1 200,5"` → `"1200.50"` for
/// `amount`). The number rules follow the kernel parser
/// (`engine/crates/kernel/src/number.rs`): spaces, no-break spaces, apostrophes
/// and underscores between digits are dropped, a comma is a decimal point, the
/// value is rounded half away from zero to the scale of its type and must stay
/// within the type's limit.
///
/// These rules are the project's own: no LIVR version defines the kernel
/// types. The LIVR 2.5 rules the schemas use (`uuid`, `boolean`,
/// `required_if`, `when`, `iso_date {min, max}` …) are built into the `livr`
/// package (from livr 0.2 on), as into the server's `livr` crate.
///
/// The client must never be stricter than the server: a value the engine
/// accepts passes here too. Edge cases the client cannot decide exactly are
/// let through for the server to judge.
library;

import 'package:livr/livr.dart';
import 'package:livr/util.dart';

import '../format/decimal.dart';

/// A fixed-scale kernel number type.
class KernelNumberType {
  const KernelNumberType(
    this.rule,
    this.scale,
    this.maxUnits,
    this.wrong, {
    int? minShown,
  }) : minShown = minShown ?? scale;

  /// Rule name (`amount`).
  final String rule;

  /// Digits after the decimal point.
  final int scale;

  /// Digits always shown; zeros beyond them are dropped from the text form
  /// (`MIN_SHOWN` of the kernel type).
  final int minShown;

  /// Largest absolute value (`Amount::MAX_UNITS` …).
  final int maxUnits;

  /// Error code of a value that is not a number.
  final String wrong;

  /// The limit as the kernel prints it (`10 000 000 000 000`).
  String get limitText {
    final digits = '$maxUnits';
    final out = StringBuffer();
    for (var i = 0; i < digits.length; i++) {
      if (i > 0 && (digits.length - i) % 3 == 0) out.write(' ');
      out.write(digits[i]);
    }
    return out.toString();
  }
}

/// `Amount`, `Qty`, `Price`, `Rate` of the kernel
/// (`engine/crates/kernel/src/number.rs`).
const kernelNumberTypes = <String, KernelNumberType>{
  'amount': KernelNumberType('amount', 2, 10000000000000, 'WRONG_AMOUNT'),
  'qty': KernelNumberType('qty', 3, 1000000000, 'WRONG_QTY'),
  'price': KernelNumberType('price', 4, 1000000000000, 'WRONG_PRICE'),
  'rate': KernelNumberType('rate', 8, 1000000, 'WRONG_RATE', minShown: 4),
};

/// Earliest and latest year of a date the engine accepts (`kernel::MIN_YEAR`,
/// `kernel::MAX_YEAR`).
const minDateYear = 1900;
const maxDateYear = 2200;

final _plainNumber = RegExp(r'^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$');

/// Text of a number value: a string, or a JSON number.
String? _numberText(Object? value) => switch (value) {
  final String s => s,
  final num n when n.isFinite => livrToString(n),
  _ => null,
};

/// Parses a decimal the way the kernel does (separators dropped, comma or
/// dot, optional exponent). `null` when the text is not a number.
Decimal? parseKernelDecimal(String text) {
  final normalized = StringBuffer();
  for (final rune in text.trim().runes) {
    switch (rune) {
      case 0x20 || 0xA0 || 0x202F || 0x27 || 0x5F:
        continue;
      case 0x2C:
        normalized.write('.');
      default:
        normalized.writeCharCode(rune);
    }
  }
  return _parsePlain(normalized.toString());
}

/// A decimal like `engine::usecase::rules::parse_decimal` (`number` fields):
/// all whitespace dropped, comma or dot.
Decimal? parseLooseDecimal(String text) {
  final normalized = StringBuffer();
  for (final rune in text.trim().runes) {
    if (_isWhitespace(rune)) continue;
    normalized.writeCharCode(rune == 0x2C ? 0x2E : rune);
  }
  return _parsePlain(normalized.toString());
}

bool _isWhitespace(int rune) =>
    rune == 0x20 ||
    (rune >= 0x09 && rune <= 0x0D) ||
    rune == 0x85 ||
    rune == 0xA0 ||
    rune == 0x1680 ||
    (rune >= 0x2000 && rune <= 0x200A) ||
    rune == 0x2028 ||
    rune == 0x2029 ||
    rune == 0x202F ||
    rune == 0x205F ||
    rune == 0x3000;

Decimal? _parsePlain(String s) {
  final m = _plainNumber.firstMatch(s);
  if (m == null) return null;
  final exp = m.group(2);
  final mantissa = exp == null ? s : s.substring(0, s.length - exp.length);
  final base = Decimal.tryParse(
    mantissa.endsWith('.')
        ? mantissa.substring(0, mantissa.length - 1)
        : mantissa,
  );
  if (base == null) return null;
  if (exp == null) return base;
  final e = int.tryParse(exp.substring(1));
  // An exponent beyond any kernel limit: the server decides (out of range).
  if (e == null || e.abs() > 64) return null;
  return base.movePoint(e);
}

/// Checks a value of a fixed-scale number type: the canonical text, or an
/// error code (`WRONG_AMOUNT`, `NUMBER_OUT_OF_RANGE`).
({String? value, String? error}) checkKernelNumber(
  KernelNumberType type,
  Object? value,
) {
  final text = _numberText(value);
  if (text == null) return (value: null, error: type.wrong);
  final normalized = text
      .trim()
      .replaceAll(RegExp('[   \'_]'), '')
      .replaceAll(',', '.');
  if (normalized.isEmpty) return (value: null, error: type.wrong);
  final d = parseKernelDecimal(text);
  if (d == null) {
    // A plain number that does not fit: the kernel says «out of range».
    return _plainNumber.hasMatch(normalized)
        ? (value: null, error: 'NUMBER_OUT_OF_RANGE')
        : (value: null, error: type.wrong);
  }
  final rounded = d.rescale(type.scale);
  if (rounded.abs() > Decimal.fromInt(type.maxUnits)) {
    return (value: null, error: 'NUMBER_OUT_OF_RANGE');
  }
  final canonical = rounded.isZero
      ? Decimal.zero.toStringAsFixed(type.minShown)
      : rounded.trimToMinScale(type.minShown).toString();
  return (value: canonical, error: null);
}

RuleResult _canonical(Object? value, String text) =>
    value == text ? RuleResult.valid : RuleResult.value(text);

RuleResult _kernelNumber(KernelNumberType type, Object? value) {
  if (isNoValue(value)) return RuleResult.valid;
  final r = checkKernelNumber(type, value);
  if (r.error != null) return RuleResult.error(r.error!);
  return _canonical(value, r.value!);
}

RuleBuilder _numberRule(KernelNumberType type) =>
    (args, context) =>
        (value, allValues) => _kernelNumber(type, value);

LivrRule _number(List<Object?> args, RuleContext context) => (value, all) {
  if (isNoValue(value)) return RuleResult.valid;
  final text = _numberText(value);
  final d = text == null ? null : parseLooseDecimal(text);
  return d == null
      ? RuleResult.error('WRONG_NUMBER')
      : _canonical(value, d.toString());
};

final _dateShape = RegExp(r'^([+-]?\d{1,6})-(\d{1,2})-(\d{1,2})$');

/// Checks a `YYYY-MM-DD` date like `kernel::parse_date`: the canonical
/// text, or `WRONG_DATE` / `DATE_OUT_OF_RANGE`.
({String? value, String? error}) checkDate(String input) {
  final m = _dateShape.firstMatch(input.trim());
  if (m == null) return (value: null, error: 'WRONG_DATE');
  final y = int.parse(m.group(1)!);
  final mo = int.parse(m.group(2)!);
  final d = int.parse(m.group(3)!);
  if (mo < 1 || mo > 12 || d < 1 || d > _daysIn(y, mo)) {
    return (value: null, error: 'WRONG_DATE');
  }
  if (y < minDateYear || y > maxDateYear) {
    return (value: null, error: 'DATE_OUT_OF_RANGE');
  }
  String two(int v) => v.toString().padLeft(2, '0');
  return (
    value: '${y.toString().padLeft(4, '0')}-${two(mo)}-${two(d)}',
    error: null,
  );
}

int _daysIn(int year, int month) {
  const days = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  if (month == 2) {
    final leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    return leap ? 29 : 28;
  }
  return days[month - 1];
}

LivrRule _date(List<Object?> args, RuleContext context) => (value, all) {
  if (isNoValue(value)) return RuleResult.valid;
  if (value is! String) return RuleResult.error('WRONG_DATE');
  final r = checkDate(value);
  return r.error != null
      ? RuleResult.error(r.error!)
      : _canonical(value, r.value!);
};

final _period = RegExp(r'^(\d{4})-(\d{2})$');

LivrRule _periodRule(List<Object?> args, RuleContext context) => (value, all) {
  if (isNoValue(value)) return RuleResult.valid;
  if (value is! String) return RuleResult.error('WRONG_PERIOD');
  final s = value.trim();
  final m = _period.firstMatch(s);
  if (m == null) return RuleResult.error('WRONG_PERIOD');
  final month = int.parse(m.group(2)!);
  if (month < 1 || month > 12) return RuleResult.error('WRONG_PERIOD');
  return _canonical(value, s);
};

final _account = RegExp(r'^\d{2,6}$');

LivrRule _accountRule(List<Object?> args, RuleContext context) => (value, all) {
  if (isNoValue(value)) return RuleResult.valid;
  final text = _numberText(value)?.trim();
  if (text == null || !_account.hasMatch(text)) {
    return RuleResult.error('WRONG_ACCOUNT');
  }
  return _canonical(value, text);
};

final _snake = RegExp(r'^[a-z][a-z0-9_]*$');
final _userType = RegExp(r'^user\.t[1-9][0-9]*$');

bool _isSnake(String s) =>
    _snake.hasMatch(s) && !s.endsWith('_') && !s.contains('__');

/// The grammar of analytic type codes (the twin of `AnalyticTypeCode::parse`):
/// the core's `cost_object`, a module's `<module>.<code>` (not `core.`), or a
/// user's `user.t<number>`.
bool isAnalyticTypeCode(String code) {
  final dot = code.indexOf('.');
  if (dot < 0) return _isSnake(code);
  final space = code.substring(0, dot);
  final rest = code.substring(dot + 1);
  if (space == 'user') return _userType.hasMatch(code);
  if (space == 'core') return false;
  return _isSnake(space) && _isSnake(rest);
}

LivrRule _analyticTypeCodeRule(List<Object?> args, RuleContext context) =>
    (value, all) {
      if (isNoValue(value)) return RuleResult.valid;
      if (value is! String) return RuleResult.error('WRONG_ANALYTIC_TYPE_CODE');
      final s = value.trim();
      if (!isAnalyticTypeCode(s)) {
        return RuleResult.error('WRONG_ANALYTIC_TYPE_CODE');
      }
      return _canonical(value, s);
    };

/// `object` (`rpc_kit::OBJECT`): an object field whose type the server
/// describes in the JSON Schema of the field; checked here as `any_object`,
/// that is, an object or no value.
LivrRule _objectRule(List<Object?> args, RuleContext context) =>
    (value, all) => isNoValue(value) || value is Map
    ? RuleResult.valid
    : RuleResult.error('FORMAT_ERROR');

/// `analytics`: the «Аналітика» block, an object that maps type codes to the
/// ids of their values; a blank value is dropped (the twin of the server's
/// rule, `platform/api/usecase/rules.rs`).
LivrRule _analyticsRule(List<Object?> args, RuleContext context) =>
    (value, all) {
      if (isNoValue(value)) return RuleResult.valid;
      if (value is! Map) return RuleResult.error('WRONG_ANALYTICS');
      final out = <String, Object?>{};
      for (final entry in value.entries) {
        final code = entry.key;
        if (code is! String || !isAnalyticTypeCode(code.trim())) {
          return RuleResult.error('WRONG_ANALYTICS');
        }
        final v = entry.value;
        if (v == null || (v is String && v.trim().isEmpty)) continue;
        if (v is! String || !_uuidPattern.hasMatch(v.trim())) {
          return RuleResult.error('WRONG_ANALYTICS');
        }
        out[code.trim()] = v.trim().toLowerCase();
      }
      final same =
          value.length == out.length &&
          out.entries.every((e) => value[e.key] == e.value);
      return same ? RuleResult.valid : RuleResult.value(out);
    };

final RegExp _uuidPattern = RegExp(
  r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$',
);

/// Custom rules by name for `Validator.untyped(schema, rules: …)`: the kernel
/// types of the API. The LIVR 2.5 rules come with the package.
final Map<String, RuleBuilder> apiLivrRules = {
  for (final t in kernelNumberTypes.values) t.rule: _numberRule(t),
  'number': _number,
  'date': _date,
  'period': _periodRule,
  'account': _accountRule,
  'analytic_type_code': _analyticTypeCodeRule,
  'object': _objectRule,
  'analytics': _analyticsRule,
};

/// A validator of a schema published by the server, with the custom rules;
/// `null` if the schema does not compile on the client (an unknown rule of a
/// newer server), in which case only the server checks the data.
Validator<Map<String, Object?>>? apiValidator(Map<Object?, Object?> schema) {
  try {
    return Validator.untyped(schema, rules: apiLivrRules);
  } on LivrSchemaException {
    return null;
  }
}
