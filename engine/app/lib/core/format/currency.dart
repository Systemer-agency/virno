/// The database's national currency: the code the server names (`meta.model`
/// `nationalCurrency`, the predefined item of the catalog «Валюти»). A currency
/// code is the `code` of an item in that catalog, which is an open list, so the
/// client hard-codes none: the server's code is installed when the model of the
/// build is read (`MetadataState.modelOf`), and the tables, formatters and
/// models read it from here.
library;

String _national = '';

/// The code of the national currency by the server; empty until the model
/// of the build is read.
String get nationalCurrency => _national;

/// [code] of `meta.model` `nationalCurrency` becomes [nationalCurrency].
void installNationalCurrency(String code) => _national = code.trim();

/// Whether [code] is the national currency or no currency at all (empty,
/// `null`).
bool isNationalCurrency(Object? code) {
  final c = code?.toString().trim() ?? '';
  return c.isEmpty || (_national.isNotEmpty && c == _national);
}

/// [code] of a foreign currency, `null` for the national one or none.
String? foreignCurrency(String? code) =>
    code == null || isNationalCurrency(code) ? null : code;
