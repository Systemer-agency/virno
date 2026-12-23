/// Digit-only codes (РНОКПП, ЄДРПОУ, ІПН, the code of a tax office, КОАТУУ…):
/// letters cannot be typed, and a pasted «3456 7890» or «34-56-78-90» keeps
/// only its digits. This applies in every field editor and table cell, not just
/// in one form, so that a field such as «РНОКПП керівника» in the wizard cannot
/// accept letters with only a warning.
///
/// The model marks such a field either with a digits-only `pattern` (`^\d{4}$`,
/// `^(\d{8}|\d{10})$`) or with the `semantic` (or the `check` that implies one)
/// of a code that is all digits for every holder: ЄДРПОУ, РНОКПП, ІПН. A
/// counterparty's «ЄДРПОУ / РНОКПП» does not qualify by itself, because a
/// nonresident keeps its foreign tax number there, letters included; the
/// organization's field is digits-only through its pattern. The longest value
/// the pattern allows is the maximum number of digits; a longer paste is
/// rejected as a whole rather than cut into a different code.
library;

import 'package:flutter/services.dart';

import '../models/meta.dart';

/// A digits-only code of at most [maxLength] digits (`null` means any number).
class DigitCode {
  const DigitCode(this.maxLength);

  final int? maxLength;

  static final _nonDigit = RegExp(r'\D');

  /// The digit code of [meta], or `null` for a field with another kind of text.
  static DigitCode? of(FieldMeta meta) {
    if (meta.kind != FieldKind.string) return null;
    final bySemantic = switch (meta.semantic ?? meta.check?.semantic) {
      FieldSemantic.edrpou => 8,
      FieldSemantic.rnokpp => 10,
      FieldSemantic.ipn => 12,
      FieldSemantic.edrpouOrRnokpp ||
      FieldSemantic.email ||
      FieldSemantic.phone ||
      FieldSemantic.url ||
      FieldSemantic.iban ||
      FieldSemantic.year ||
      FieldSemantic.code ||
      FieldSemantic.percent ||
      FieldSemantic.currencyCode ||
      FieldSemantic.time ||
      FieldSemantic.address ||
      FieldSemantic.personName ||
      null => null,
    };
    final pattern = meta.constraints.pattern;
    final byPattern = pattern == null ? null : patternDigits(pattern);
    if (bySemantic == null && byPattern == null) return null;
    final limits = [?bySemantic, ?byPattern?.max, ?meta.constraints.maxLength];
    return DigitCode(
      limits.isEmpty ? null : limits.reduce((a, b) => a < b ? a : b),
    );
  }

  /// The digits of [text].
  static String digitsOf(String text) => text.replaceAll(_nonDigit, '');

  /// Whether one more [ch] typed into [text] (with [selected] characters
  /// replaced) is let in.
  bool accepts(String text, String ch, {int selected = 0}) =>
      ch.isNotEmpty &&
      digitsOf(ch) == ch &&
      (maxLength == null || text.length - selected + ch.length <= maxLength!);

  /// The input filter of an editor.
  TextInputFormatter get formatter => _DigitCodeFormatter(this);

  /// Whether [pattern] (JavaScript syntax, as in LIVR `like`) allows only
  /// digits. Returns `(max: the most digits)`, with `max` `null` for no limit,
  /// or `null` if it allows anything else or this parser cannot read it.
  static ({int? max})? patternDigits(String pattern) {
    var p = pattern;
    if (p.startsWith('^')) p = p.substring(1);
    if (p.endsWith(r'$')) p = p.substring(0, p.length - 1);
    if (p.isEmpty) return null;
    final parser = _Parser(p);
    final max = parser.alternatives();
    if (max == null || !parser.done) return null;
    return (max: max.isInfinite ? null : max.toInt());
  }
}

/// Keeps only digits, at most [code.maxLength] of them; the caret stays after
/// the same digit.
class _DigitCodeFormatter extends TextInputFormatter {
  _DigitCodeFormatter(this.code);

  final DigitCode code;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final digits = DigitCode.digitsOf(newValue.text);
    final max = code.maxLength;
    if (max != null && digits.length > max) return oldValue;
    if (digits == newValue.text) return newValue;
    final end = newValue.selection.isValid
        ? newValue.selection.end.clamp(0, newValue.text.length)
        : newValue.text.length;
    final caret = DigitCode.digitsOf(newValue.text.substring(0, end)).length;
    return TextEditingValue(
      text: digits,
      selection: TextSelection.collapsed(offset: caret),
    );
  }
}

/// Parses a digit pattern: `\d` or `[0-9]` with `{n}`, `{n,m}`, `{n,}`, `+`,
/// `*`, `?`, groups and `|`. Each method returns the maximum number of
/// characters of what it read (`double.infinity` for no limit), or `null` for
/// anything else.
class _Parser {
  _Parser(this.p);

  final String p;
  int i = 0;

  bool get done => i == p.length;

  double? alternatives() {
    var best = sequence();
    if (best == null) return null;
    while (i < p.length && p[i] == '|') {
      i++;
      final next = sequence();
      if (next == null) return null;
      if (next > best!) best = next;
    }
    return best;
  }

  double? sequence() {
    var sum = 0.0;
    while (i < p.length && p[i] != '|' && p[i] != ')') {
      final atom = this.atom();
      if (atom == null) return null;
      final times = quantifier();
      if (times == null) return null;
      sum += atom * times;
    }
    return sum;
  }

  double? atom() {
    if (p.startsWith(r'\d', i)) {
      i += 2;
      return 1;
    }
    if (p.startsWith('[0-9]', i)) {
      i += 5;
      return 1;
    }
    if (p[i] == '(') {
      i++;
      if (p.startsWith('?:', i)) i += 2;
      final inner = alternatives();
      if (inner == null || i >= p.length || p[i] != ')') return null;
      i++;
      return inner;
    }
    return null;
  }

  /// The most repeats of the atom before it.
  double? quantifier() {
    if (i >= p.length) return 1;
    switch (p[i]) {
      case '+' || '*':
        i++;
        return double.infinity;
      case '?':
        i++;
        return 1;
      case '{':
        final close = p.indexOf('}', i);
        if (close < 0) return null;
        final body = p.substring(i + 1, close);
        i = close + 1;
        final parts = body.split(',');
        final low = int.tryParse(parts.first);
        if (low == null || parts.length > 2) return null;
        if (parts.length == 1) return low.toDouble();
        if (parts[1].isEmpty) return double.infinity;
        return int.tryParse(parts[1])?.toDouble();
    }
    return 1;
  }
}
