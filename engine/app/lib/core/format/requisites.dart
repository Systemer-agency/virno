/// Check digits of Ukrainian identification codes, ЄДРПОУ and РНОКПП. The IBAN
/// is not here: it is checked by the single IBAN policy of the LIVR rules
/// (`core/validation/iban.dart`).
///
/// A wrong check digit is a **warning**, never an error: the methods come from
/// secondary sources (Держстат for ЄДРПОУ, ДПС for РНОКПП) and must not block
/// the accountant. The server repeats the same checks
/// (`org.requisites.validate`); these copies give immediate feedback in the
/// wizard.
library;

bool _digits(String s) => s.isNotEmpty && RegExp(r'^\d+$').hasMatch(s);

/// Expected 8th digit of an ЄДРПОУ code, or `null` when [code] is not
/// 8 digits. Weights 1…7 below 30 000 000 and above 60 000 000, otherwise
/// 7,1,…,6; remainder 10 → weights + 2; 10 again → 0.
int? edrpouCheckDigit(String code) {
  if (code.length != 8 || !_digits(code)) return null;
  final d = [for (final c in code.codeUnits) c - 48];
  final value = int.parse(code);
  final base = (value < 30000000 || value > 60000000)
      ? const [1, 2, 3, 4, 5, 6, 7]
      : const [7, 1, 2, 3, 4, 5, 6];
  int rem(List<int> w) {
    var sum = 0;
    for (var i = 0; i < 7; i++) {
      sum += d[i] * w[i];
    }
    return sum % 11;
  }

  var r = rem(base);
  if (r == 10) {
    r = rem([for (final w in base) w + 2]);
    if (r == 10) r = 0;
  }
  return r;
}

/// Expected 10th digit of an РНОКПП, or `null` when [code] is not 10
/// digits: weights −1,5,7,9,4,6,10,5,7; Euclidean remainder (the sum may
/// be negative), then mod 10.
int? rnokppCheckDigit(String code) {
  if (code.length != 10 || !_digits(code)) return null;
  const w = [-1, 5, 7, 9, 4, 6, 10, 5, 7];
  var sum = 0;
  for (var i = 0; i < 9; i++) {
    sum += (code.codeUnitAt(i) - 48) * w[i];
  }
  final r = ((sum % 11) + 11) % 11;
  return r % 10;
}

/// Warning for an ЄДРПОУ code, `null` when it looks right.
String? edrpouWarning(String input) {
  final code = input.trim();
  if (code.isEmpty) return null;
  if (code.length != 8 || !_digits(code)) {
    return 'Код ЄДРПОУ має містити 8 цифр';
  }
  final expected = edrpouCheckDigit(code);
  if (expected != code.codeUnitAt(7) - 48) {
    return 'Контрольний розряд не збігається — перевірте код';
  }
  return null;
}

/// Warning for an РНОКПП, `null` when it looks right.
String? rnokppWarning(String input) {
  final code = input.trim();
  if (code.isEmpty) return null;
  if (code.length != 10 || !_digits(code)) {
    return 'РНОКПП має містити 10 цифр';
  }
  if (rnokppCheckDigit(code) != code.codeUnitAt(9) - 48) {
    return 'Контрольний розряд не збігається — перевірте код';
  }
  return null;
}
