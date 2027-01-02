import '../../core/modules/slot.dart';
import '../../core/providers.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/ds/ds.dart';
import '../documents/document_extensions.dart';
import '../documents/document_slots.dart';
import 'debt_offset_suggest/debt_offset_suggest.dart';

/// What the client module `trade` of `trade/` adds to the slots of the
/// generic screens (`trade_module.dart`).
final tradeContributions = <Contribution>[
  documentPicture.on('trade.customer_invoice', GlassIcons.docInvoice),
  documentPicture.on('trade.sales_invoice', GlassIcons.docSale),
  documentPicture.on('trade.transport_note', GlassIcons.docSale),
  documentPicture.on('trade.purchase_receipt', GlassIcons.docGoodsIn),
  // «Підібрати суму заліку» of «Взаємозалік заборгованостей»: the mutual
  // debts with the counterparty and the largest possible offset.
  documentForm.on(
    debtOffsetType,
    DocumentExtension(
      actions: (ctx) => [
        AppAction(
          id: 'suggestOffset',
          label: 'Підібрати суму заліку',
          icon: DsIcons.compare,
          enabled: !ctx.readOnly,
          run: () async {
            await suggestDebtOffset(
              ctx.context,
              rpc: ctx.ref.read(rpcProvider),
              editor: ctx.editor,
            );
            return null;
          },
        ),
      ],
    ),
  ),
];
