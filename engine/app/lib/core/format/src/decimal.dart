/// Exact decimals for money and quantities.
///
/// Money must never pass through `double`. The server transmits decimals as
/// strings (`"1234.50"`); the client keeps them as an unscaled [BigInt] plus a
/// scale, which is enough for reading, comparing and writing them.
///
/// The library has two entry points (`no-client-accounting`): `../decimal.dart`
/// exports the value, comparisons and writing, for the whole client;
/// `../decimal_arithmetic.dart` exports the binary `+ - *`
/// ([DecimalArithmetic]) and the raw minor units ([DecimalUnits]), only for
/// `lib/core/format/` and its tests
/// (`test/architecture/ no_client_accounting_test.dart`). So a sum, a
/// difference or a product of amounts outside formatting does not compile: such
/// numbers come from the server.
library;

class Decimal implements Comparable<Decimal> {
  Decimal._(this._units, this.scale) : assert(scale >= 0);

  /// Unscaled integer value: `12.34` is `units = 1234, scale = 2`.
  final BigInt _units;

  /// Number of digits after the decimal point.
  final int scale;

  static final Decimal zero = Decimal._(BigInt.zero, 0);

  factory Decimal.fromInt(int value) => Decimal._(BigInt.from(value), 0);

  static final RegExp _pattern = RegExp(r'^([+-])?(\d*)(?:[.,](\d*))?$');

  /// Parses `"1234.50"`, `"-0,5"`, `"1 234,50"` (spaces and no-break spaces
  /// are treated as group separators). Throws [FormatException] otherwise.
  static Decimal parse(String input) {
    final result = tryParse(input);
    if (result == null) {
      throw FormatException('Некоректне число: «$input»');
    }
    return result;
  }

  static Decimal? tryParse(String input) {
    final cleaned = input
        .trim()
        .replaceAll(' ', '')
        .replaceAll(' ', '')
        .replaceAll(' ', '')
        .replaceAll(' ', '');
    if (cleaned.isEmpty) return null;
    final m = _pattern.firstMatch(cleaned);
    if (m == null) return null;
    final intPart = m.group(2) ?? '';
    final fracPart = m.group(3) ?? '';
    if (intPart.isEmpty && fracPart.isEmpty) return null;
    final digits = '${intPart.isEmpty ? '0' : intPart}$fracPart';
    var u = BigInt.parse(digits);
    if (m.group(1) == '-') u = -u;
    return Decimal._(u, fracPart.length);
  }

  bool get isZero => _units == BigInt.zero;
  bool get isNegative => _units.isNegative;
  int get sign => _units.sign;

  static BigInt _pow10(int n) => BigInt.from(10).pow(n);

  /// Returns the same value with exactly [newScale] fraction digits, rounding
  /// half away from zero (the convention used by the backend kernel).
  Decimal rescale(int newScale) {
    if (newScale < 0) {
      throw ArgumentError.value(newScale, 'newScale', 'має бути ≥ 0');
    }
    if (newScale == scale) return this;
    if (newScale > scale) {
      return Decimal._(_units * _pow10(newScale - scale), newScale);
    }
    final divisor = _pow10(scale - newScale);
    final abs = _units.abs();
    var q = abs ~/ divisor;
    final r = abs.remainder(divisor);
    if (r * BigInt.two >= divisor) q += BigInt.one;
    return Decimal._(_units.isNegative ? -q : q, newScale);
  }

  /// Drops trailing zeros, but keeps at least [minScale] digits after the
  /// point: `41.25000000` with 4 is `41.2500`, `0.00175760` with 4 is
  /// `0.0017576`.
  Decimal trimToMinScale(int minScale) {
    final n = normalize();
    return n.scale < minScale ? n.rescale(minScale) : n;
  }

  /// Removes trailing fraction zeros: `12.500` → `12.5`, `3.00` → `3`.
  Decimal normalize() {
    var u = _units;
    var s = scale;
    final ten = BigInt.from(10);
    while (s > 0 && u.remainder(ten) == BigInt.zero) {
      u = u ~/ ten;
      s--;
    }
    return Decimal._(u, s);
  }

  static (BigInt, BigInt, int) _aligned(Decimal a, Decimal b) {
    final s = a.scale > b.scale ? a.scale : b.scale;
    return (a.rescale(s)._units, b.rescale(s)._units, s);
  }

  Decimal operator -() => Decimal._(-_units, scale);

  /// Moves the decimal point of the same digits by [places] (positive means to
  /// the right): `1.50` by `2` is `150.00`, `62.50` by `-2` is `0.6250`; the
  /// scale grows only when the point moves left. This changes the unit a value
  /// is written in (percent and fraction, the exponent of `1e3`); it never
  /// combines two values.
  Decimal movePoint(int places) => places >= 0
      ? Decimal._(_units * _pow10(places), scale)
      : Decimal._(_units, scale - places);

  Decimal abs() => isNegative ? -this : this;

  @override
  int compareTo(Decimal other) {
    final (a, b, _) = _aligned(this, other);
    return a.compareTo(b);
  }

  bool operator <(Decimal other) => compareTo(other) < 0;
  bool operator <=(Decimal other) => compareTo(other) <= 0;
  bool operator >(Decimal other) => compareTo(other) > 0;
  bool operator >=(Decimal other) => compareTo(other) >= 0;

  @override
  bool operator ==(Object other) => other is Decimal && compareTo(other) == 0;

  @override
  int get hashCode {
    final n = normalize();
    return Object.hash(n._units, n.scale);
  }

  /// Integer and fraction digit strings of the absolute value.
  (String, String) _digits() {
    final abs = _units.abs().toString().padLeft(scale + 1, '0');
    final cut = abs.length - scale;
    return (abs.substring(0, cut), abs.substring(cut));
  }

  /// Canonical wire form: `-1234.50` (dot separator, no grouping, keeps the
  /// current scale).
  @override
  String toString() {
    final (i, f) = _digits();
    final sign = isNegative ? '-' : '';
    return f.isEmpty ? '$sign$i' : '$sign$i.$f';
  }

  /// Wire form with exactly [fractionDigits] digits.
  String toStringAsFixed(int fractionDigits) =>
      rescale(fractionDigits).toString();

  /// Display form: groups of three separated by [groupSeparator], decimal
  /// comma by default (Ukrainian convention).
  String format({
    int? fractionDigits,
    String groupSeparator = ' ',
    String decimalSeparator = ',',
  }) {
    final v = fractionDigits == null ? this : rescale(fractionDigits);
    final (i, f) = v._digits();
    final buf = StringBuffer();
    if (v.isNegative) buf.write('-');
    final firstGroup = i.length % 3 == 0 ? 3 : i.length % 3;
    buf.write(i.substring(0, firstGroup));
    for (var p = firstGroup; p < i.length; p += 3) {
      buf
        ..write(groupSeparator)
        ..write(i.substring(p, p + 3));
    }
    if (f.isNotEmpty) {
      buf
        ..write(decimalSeparator)
        ..write(f);
    }
    return buf.toString();
  }
}

/// Binary decimal arithmetic, only for `lib/core/format/` (through
/// `../decimal_arithmetic.dart`): for writing the server's number (a share as
/// percent), never for an amount the server did not give.
extension DecimalArithmetic on Decimal {
  Decimal operator +(Decimal other) {
    final (a, b, s) = Decimal._aligned(this, other);
    return Decimal._(a + b, s);
  }

  Decimal operator -(Decimal other) {
    final (a, b, s) = Decimal._aligned(this, other);
    return Decimal._(a - b, s);
  }

  Decimal operator *(Decimal other) =>
      Decimal._(_units * other._units, scale + other.scale);
}

/// The raw minor units, only for `lib/core/format/` (through
/// `../decimal_arithmetic.dart`): `BigInt` arithmetic on them would be
/// arithmetic of amounts under another name.
extension DecimalUnits on Decimal {
  /// Unscaled integer value: `12.34` is `units = 1234, scale = 2`.
  BigInt get units => _units;

  /// Builds a value from minor units, e.g. kopecks: `fromMinorUnits(1050, 2)`
  /// is `10.50`.
  static Decimal fromMinorUnits(BigInt units, int scale) {
    if (scale < 0) throw ArgumentError.value(scale, 'scale', 'має бути ≥ 0');
    return Decimal._(units, scale);
  }
}
