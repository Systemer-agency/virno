import '../../core/modules/slot.dart';
import '../catalogs/catalog_extensions.dart';
import '../catalogs/catalog_item_page/counterparty_contracts_panel.dart';
import '../catalogs/catalog_slots.dart';
import '../documents/document_extensions.dart';
import '../documents/document_slots.dart';
import 'finance_terms/finance_terms.dart';
import 'lease_currency_note.dart';

/// What the client module `finance` of `finance/` adds to the slots of the
/// generic screens (`finance_module.dart`).
final financeContributions = <Contribution>[
  // Shows the currency of the recognition's lease contract above its form.
  documentForm.on(
    leaseRecognitionDoc,
    DocumentExtension(
      banner: (ctx) {
        final contract = ctx.doc.header['contract'];
        return LeaseCurrencyNote(
          contractId: contract is String ? contract : null,
        );
      },
    ),
  ),
  // A financial contract (`finKind` chosen), saved or not: the schedule is
  // calculated from the terms in the card.
  catalogCard.on(
    contractCatalog,
    CatalogExtension(
      wrap: (ctx, fields) => FinanceTerms(ctx: ctx, fields: fields),
    ),
  ),
];
