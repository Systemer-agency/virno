import '../../core/format/search_text.dart';

import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The company name the user typed when creating its database («Назва компанії»
/// of the first start). The «Нова організація» wizard starts with it, so what
/// was answered once is not asked again. Kept only in memory, for the one
/// wizard that opens right after.
class SetupStart extends Notifier<String?> {
  @override
  String? build() => null;

  /// The database of [company] has been created; its wizard opens next.
  void offer(String company) => state = company.trim();

  /// The name for a new draft, returned only once.
  String? take() {
    final company = state;
    state = null;
    return company == null || company.isEmpty ? null : company;
  }
}

final setupStartProvider = NotifierProvider<SetupStart, String?>(
  SetupStart.new,
);

/// The short form of an organization type that a name begins with, its full
/// wording and the code of the type in the wizard (`legalForms`).
const _forms = [
  ('ТОВ', 'Товариство з обмеженою відповідальністю', 'llc'),
  ('ПП', 'Приватне підприємство', 'pe'),
  ('ПрАТ', 'Приватне акціонерне товариство', 'jsc'),
  ('АТ', 'Акціонерне товариство', 'jsc'),
  ('ФОП', 'Фізична особа — підприємець', 'fop'),
];

/// What a company name tells about the company: «ТОВ «Сонях»» is a limited
/// liability company with the full name «Товариство з обмеженою
/// відповідальністю «Сонях»». A name without a known form serves as both the
/// full and the short name, and the type stays the wizard's default.
({String shortName, String fullName, String? legalForm}) companyOfName(
  String name,
) {
  final short = name.trim();
  for (final (form, words, code) in _forms) {
    if (short.length > form.length &&
        searchStartsWith(short, form) &&
        RegExp(r'[\s«"“]').hasMatch(short[form.length])) {
      final rest = short.substring(form.length).trim();
      return (shortName: short, fullName: '$words $rest', legalForm: code);
    }
  }
  return (shortName: short, fullName: short, legalForm: null);
}
