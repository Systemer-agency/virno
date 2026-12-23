/// The client's single IBAN policy: the LIVR rules of a field with the semantic
/// `IBAN`, the same the server builds for every such field
/// (`engine/src/platform/api/usecase/meta_schema.rs`) and publishes in the
/// schemas of the catalogs (`meta.catalogTypes[].livr`): spaces removed, upper
/// case, the LIVR 2.5 rule `iban` (ISO 13616, mod 97) and the length of a
/// Ukrainian IBAN. The client has no separate IBAN check: the rules decide, and
/// the texts name the value ([ibanProblemText]).
library;

import 'package:livr/livr.dart';

import '../json.dart';
import '../models/meta.dart';
import 'livr_messages.dart';
import 'livr_rules.dart';

/// A Ukrainian IBAN has 29 characters, `UA` and 27 digits; for another country
/// it is whatever the rule `iban` accepts (the server's `UA_IBAN`).
const uaIbanPattern = r'^(?:UA[0-9]{27}|[A-TV-Z][A-Z].*|U[B-Z].*)$';

/// The rules of an IBAN field when the server publishes none (an older
/// server, a field outside a catalog).
const ibanFieldRules = <Object>[
  'trim',
  'string',
  {'remove': '  '},
  'to_uc',
  'iban',
  {'like': uaIbanPattern},
];

/// The rules of `data.<field>` in the item schema [livrItem] of a catalog
/// (`{"data": {"nested_object": {…}}}`), `null` when it has none.
Object? catalogFieldRules(JsonMap? livrItem, String field) {
  final data = livrItem?['data'];
  if (data is! Map) return null;
  final nested = data['nested_object'];
  return nested is Map ? nested[field] : null;
}

final _validators = <Object, Validator<Map<String, Object?>>?>{};

/// The message for a wrong IBAN according to the IBAN rules (the [rules] of the
/// field, from the published schema if there is one): «IBAN «UA21 …»:
/// контрольна сума не збігається…»; `null` for a valid or empty value.
String? ibanError(String value, {Object? rules}) {
  if (value.trim().isEmpty) return null;
  final r = rules ?? ibanFieldRules;
  final key = r is List ? r.join('|') : '$r';
  final validator = _validators.putIfAbsent(
    key,
    () => apiValidator({'iban': r}),
  );
  if (validator == null) return null;
  final result = validator.validate({'iban': value});
  if (result is! ValidationFailure) return null;
  final errors = result.errors;
  final code = errors is Map ? '${errors['iban']}' : 'WRONG_IBAN';
  final problem = livrProblem(code, r, value, FieldKind.string);
  return problem.isEmpty
      ? problem
      : problem[0].toUpperCase() + problem.substring(1);
}
