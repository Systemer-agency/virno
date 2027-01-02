import '../../core/modules/slot.dart';
import '../../core/ui/ds/ds.dart';
import '../documents/document_slots.dart';

/// What the client module `cash` of `bank/` adds to the slots of the
/// generic screens (`bank_module.dart`).
final bankContributions = <Contribution>[
  documentPicture.on('cash.bank_receipt', GlassIcons.docBankIn),
  documentPicture.on('cash.bank_payment', GlassIcons.docBankOut),
  for (final type in const [
    'cash.receipt',
    'cash.expense',
    'cash.advance_report',
  ])
    documentPicture.on(type, GlassIcons.docCash),
  for (final type in const ['cash.currency_purchase', 'cash.currency_sale'])
    documentPicture.on(type, GlassIcons.currency),
];
