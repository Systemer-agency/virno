import '../../core/json.dart';

/// What to print: a saved document, a catalog item or a report with its
/// parameters.
sealed class PrintTarget {
  const PrintTarget({this.form, this.language});

  /// Print form code; `null` prints the default form.
  final String? form;

  /// Language of a multilingual form (`UK`, `EN`, `UK_EN`); `null` means the
  /// form's default (from the contract or the counterparty).
  final String? language;
}

/// A saved document (`print.document`).
final class DocumentPrint extends PrintTarget {
  const DocumentPrint(this.docId, {super.form, super.language});

  final String docId;
}

/// An item of a catalog (`print.catalogItem`):
/// the forms of `print.form.list {catalogType}`.
final class CatalogPrint extends PrintTarget {
  const CatalogPrint(this.type, this.id, {super.form});

  final String type;
  final String id;
}

/// A report run with [params] (`print.report`).
final class ReportPrint extends PrintTarget {
  /// Display-only keys of the parameter form (`org$`, `account$`) are not
  /// sent to the server.
  ReportPrint(this.code, JsonMap params, {super.form, super.language})
    : params = {
        for (final e in params.entries)
          if (!e.key.endsWith(r'$')) e.key: e.value,
      };

  final String code;
  final JsonMap params;
}
