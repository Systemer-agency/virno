import '../../core/format/formatters.dart';
import '../../core/models/models.dart';
import '../../core/ui/column_policy.dart';

/// One item of the totals line under a document form. [text] is its value
/// formatted for display.
typedef DocumentTotal = ({String key, String label, String text});

/// Prices of trade documents include VAT (`header.vatMode`).
bool _pricesIncludeVat(Document doc) =>
    PriceVatMode.parse(doc.header['vatMode']) == PriceVatMode.included;

/// Whether the organization of a trade document is not a VAT payer (the hidden
/// header field `orgVatPayer`, which the server fills on recalculation). Such
/// an organization charges no VAT (ПКУ ст. 180, 183), so its form shows neither
/// the VAT columns nor the VAT amounts of the totals line. The server's totals
/// stay as they are.
bool orgIsNotVatPayer(Document doc) {
  final v = doc.header['orgVatPayer'];
  return v == false || v == 'false';
}

/// Label of the total [key] of [doc]. Server labels take priority: first those
/// of `meta.documentTypes[].totals` ([DocumentTypeMeta.totalLabels]); then,
/// after the labels that depend on the state of the document (prices with VAT,
/// an organization that is not a VAT payer), the label the type declares for
/// every total it fills ([DocumentTypeMeta.totalLabelList]: what a shared key
/// means in this type, such as «Курсова різниця» of a currency purchase). A key
/// the server does not label takes the name of the same-named column in a table
/// of the document's model; failing both, it is shown as is.
String totalLabel(String key, {Document? doc, DocumentTypeMeta? meta}) {
  final fromMeta = meta?.totalLabels[key];
  if (fromMeta != null && fromMeta.isNotEmpty) return fromMeta;
  if (doc != null) {
    if (orgIsNotVatPayer(doc)) {
      if (key == 'amount') return 'Сума';
      if (key == 'total') return 'Усього';
    }
    if (_pricesIncludeVat(doc)) {
      // `amount` is qty × price, which already contains the VAT.
      if (key == 'amount') return 'Сума з ПДВ';
      if (key == 'vat') return 'У т. ч. ПДВ';
    }
  }
  final declared = _declared(key, meta)?.label;
  if (declared != null && declared.isNotEmpty) return declared;
  return _columnLabel(key, meta) ?? key;
}

/// The label the type declares for its total [key], or `null`.
TotalLabelMeta? _declared(String key, DocumentTypeMeta? meta) {
  for (final t in meta?.totalLabelList ?? const <TotalLabelMeta>[]) {
    if (t.key == key) return t;
  }
  return null;
}

/// The label of the column [key] in a table of [meta], or `null`.
String? _columnLabel(String key, DocumentTypeMeta? meta) {
  for (final t in meta?.tables ?? const <TableMeta>[]) {
    for (final f in t.fields) {
      if (f.name == key && f.label.isNotEmpty) return f.label;
    }
  }
  return null;
}

/// Totals of [doc] in the server's order with user-facing labels, leaving out
/// values that only repeat another one (e.g. `amount` = `total` when the prices
/// include VAT). An organization that is not a VAT payer sees no VAT amounts
/// ([orgIsNotVatPayer]): neither «ПДВ» nor «Сума без ПДВ».
List<DocumentTotal> documentTotals(Document doc, {DocumentTypeMeta? meta}) {
  final totals = doc.totals;
  final noVat = orgIsNotVatPayer(doc);
  bool same(String a, String b) =>
      totals[a] != null && _sameNumber(totals[a]!, totals[b]);
  bool repeated(String key) {
    if (noVat) {
      if (key == 'vat') return true;
      if (key == 'amount') return same('amount', 'total');
    }
    // A value the type declares as a repeat of another one
    // ([TotalLabelMeta.duplicates]: the total of a payroll accrual is its
    // accrued amount) is shown once while the two are equal.
    final dup = _declared(key, meta)?.duplicates;
    if (dup != null) {
      return !totals.containsKey('vat') && same(dup, key);
    }
    return key == 'amount' && _pricesIncludeVat(doc) && same('amount', 'total');
  }

  final currency = documentCurrency(doc);
  // A draft shows the cost estimated by its fill; a posted document shows the
  // cost from its entries.
  String label(String key) {
    final text = totalLabel(key, doc: doc, meta: meta);
    final estimate = !doc.isPosted && (meta?.isCostTotal(key) ?? false);
    return estimate ? '$text ($estimatedMark)' : text;
  }

  return [
    for (final e in totals.entries)
      if (!repeated(e.key))
        (
          key: e.key,
          label: label(e.key),
          text: switch (_declared(e.key, meta)?.kind) {
            // The type declares that this value is not an amount (the worked
            // days).
            final kind? => Fmt.byKind(kind, e.value),
            null when e.key == 'qty' => Fmt.qty(e.value),
            null when currency != null && _inCurrency.contains(e.key) =>
              Fmt.amountIn(e.value, currency),
            null => Fmt.amount(e.value),
          },
        ),
  ];
}

/// The mark on a value a draft only estimates: the cost of its fill, which
/// posting books at the cost of the stock.
const estimatedMark = 'орієнтовно';

/// Totals that are in the document currency; the others (`amountUah`, `vatUah`,
/// `totalUah`, the debt and the advance) are hryvnias.
const _inCurrency = {'amount', 'vat', 'total'};

/// The foreign currency of a document (`USD`), `null` for hryvnias. A trade
/// document states the currency of its contract itself (`foreignCurrency`,
/// `currencyCode`); any other document, such as a money document from a
/// currency account or cash desk, has it in [Document.currency], which the
/// server sets by the same rule as for the journal and the print.
String? documentCurrency(Document doc) {
  if (doc.header.containsKey('foreignCurrency')) {
    final foreign = doc.header['foreignCurrency'];
    if (foreign != true && foreign != 'true') return null;
    final code = doc.header['currencyCode']?.toString() ?? '';
    return ColumnPolicy.isNational(code) ? null : code;
  }
  return doc.currency;
}

bool _sameNumber(String a, String? b) {
  if (b == null) return false;
  final x = num.tryParse(a);
  final y = num.tryParse(b);
  return x != null && y != null ? x == y : a == b;
}
