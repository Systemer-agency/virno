/// Keeps personal data out of bug reports (the call log of a report could carry
/// a real IBAN and a person's names). One rule, based on what a field means
/// (the names by which the server assigns field semantics,
/// `FieldMeta::derive_descriptive`: `iban` / `…Iban`, `rnokpp` / `…Rnokpp`,
/// `ipn`, `email`, `phone`, plus people's names), applies to everything the
/// report sends: call parameters, error messages and the object open on the
/// page.
///
/// What stays is what triage needs: the shape of a value (its length, the
/// country and bank code of an IBAN, the first and last digit of a code), never
/// the value itself.
library;

import '../../core/models/server_enums.g.dart';

/// Keys whose value is an IBAN.
bool _ibanKey(String k) => k == 'iban' || k.endsWith('Iban');

/// Keys whose value is an individual's РНОКПП (or ІПН).
bool _personCodeKey(String k) =>
    k == 'rnokpp' || k.endsWith('Rnokpp') || k == 'ipn' || k.endsWith('Ipn');

/// Keys that may hold the РНОКПП of a ФОП (10 digits) or the ЄДРПОУ of a
/// legal entity (8 digits, not personal).
bool _codeKey(String k) => k == 'edrpou' || k == 'code' || k == 'codeOf';

bool _emailKey(String k) => k == 'email' || k.endsWith('Email');

bool _phoneKey(String k) => k == 'phone' || k.endsWith('Phone');

/// Keys that always hold the name of a person.
const _personNameKeys = {
  'director',
  'directorName',
  'accountant',
  'accountantName',
  'cashier',
  'signer',
  'signerName',
  'employee',
  'person',
  'fullNamePerson',
};

/// Keys that hold a name, which is personal data if the object is an
/// individual.
const _nameKeys = {'name', 'fullName', 'shortName', 'counterparty', 'address'};

final _tenDigits = RegExp(r'^\d{10}$');

/// A reference (the id of a catalog item or a document) is kept: it is not a
/// name, and triage follows it.
final _uuid = RegExp(
  r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$',
);

/// Whether the object [m] describes a person: a ФОП, a natural person or a
/// card with a 10-digit code (РНОКПП).
bool _isPerson(Map<Object?, Object?> m) {
  // Reads the kind of a counterparty (or of an organization, which uses the
  // same codes), or the legal form written in any letter case (`fop`).
  final kind = CounterpartyKind.parse(
    '${m['kind'] ?? m['legalForm'] ?? ''}'.toUpperCase(),
  );
  final person = switch (kind) {
    CounterpartyKind.fop || CounterpartyKind.person => true,
    CounterpartyKind.legal || CounterpartyKind.nonresident || null => false,
  };
  if (person) return true;
  for (final e in m.entries) {
    final k = '${e.key}';
    final v = '${e.value ?? ''}'.trim();
    if ((_codeKey(k) || _personCodeKey(k)) && _tenDigits.hasMatch(v)) {
      return true;
    }
  }
  return false;
}

/// `UA21322313***************6001`: the country, the check digits, the bank
/// code and the last four characters stay, the rest of the account does not;
/// the length stays.
String maskIban(String iban) {
  final s = iban.replaceAll(RegExp(r'\s'), '');
  if (s.length < 14) return '*' * s.length;
  return '${s.substring(0, 10)}${'*' * (s.length - 14)}'
      '${s.substring(s.length - 4)}';
}

/// `3********6`: the first and the last digit of a code.
String maskCode(String code) {
  final s = code.trim();
  if (s.length <= 2) return '*' * s.length;
  return '${s[0]}${'*' * (s.length - 2)}${s[s.length - 1]}';
}

/// Masks a name to its initials («О. Б.»); the legal form (ФОП, ТОВ) stays.
String maskName(String name) => name
    .trim()
    .split(RegExp(r'\s+'))
    .where((w) => w.isNotEmpty)
    .map(
      (w) => const {'ФОП', 'ТОВ', 'ПП', 'АТ', 'ПрАТ'}.contains(w)
          ? w
          : '${w.characters0}.',
    )
    .join(' ');

/// `+380*******67`: the last two digits of a phone.
String maskPhone(String phone) {
  final digits = phone.replaceAll(RegExp(r'\D'), '').length;
  var seen = 0;
  return phone.replaceAllMapped(RegExp(r'\d'), (m) {
    seen++;
    return seen > digits - 2 ? m[0]! : '*';
  });
}

/// `***@***`.
String maskEmail(String email) => email.contains('@') ? '***@***' : '***';

final _ibanInText = RegExp(
  r'\b[Uu][Aa]\d{2}(?:[  ]?\d){25}\b|\bUA\d{2}(?: ?\d{4}){6} ?\d\b',
);
final _emailInText = RegExp(r'[\w.+-]+@[\w-]+(?:\.[\w-]+)+');

/// A standalone 10-digit number (a РНОКПП in a message), not part of a longer
/// number, an amount or an id.
final _codeInText = RegExp(r'(?<![\d.,\-])\d{10}(?![\d.,\-])');

/// A free text (a message of an error, a parameter without a meaning) with
/// the IBANs, e-mails and 10-digit codes masked.
String maskText(String text) => text
    .replaceAllMapped(_ibanInText, (m) => maskIban(m[0]!))
    .replaceAllMapped(_emailInText, (m) => maskEmail(m[0]!))
    .replaceAllMapped(_codeInText, (m) => maskCode(m[0]!));

/// A copy of [value] (JSON: maps, lists, strings, numbers) with the personal
/// data masked by the meaning of each field ([maskText] for the rest of the
/// strings).
Object? maskPersonalData(Object? value) => _mask(value, null, false);

Object? _mask(Object? value, String? key, bool person) {
  switch (value) {
    case final Map<Object?, Object?> m:
      final isPerson = _isPerson(m);
      return {
        for (final e in m.entries)
          '${e.key}': _mask(e.value, '${e.key}', isPerson),
      };
    case final List<Object?> l:
      return [for (final v in l) _mask(v, key, person)];
    case final String s when _uuid.hasMatch(s.trim()):
      return s;
    case final String s when key != null && s.trim().isNotEmpty:
      if (_ibanKey(key)) return maskIban(s);
      if (_personCodeKey(key)) return maskCode(s);
      if (_codeKey(key) && _tenDigits.hasMatch(s.trim())) return maskCode(s);
      if (_emailKey(key)) return maskEmail(s);
      if (_phoneKey(key)) return maskPhone(s);
      if (_personNameKeys.contains(key)) return maskName(s);
      if (person && _nameKeys.contains(key)) return maskName(s);
      return maskText(s);
    case final String s:
      return maskText(s);
    default:
      return value;
  }
}

extension on String {
  /// The first character (a whole grapheme of Cyrillic or Latin text).
  String get characters0 => isEmpty ? '' : substring(0, 1);
}
