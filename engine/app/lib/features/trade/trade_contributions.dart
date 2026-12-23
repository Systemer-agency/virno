import 'package:material_ui/material_ui.dart';

import '../../core/modules/slot.dart';
import '../../core/providers.dart';
import '../../core/ui/actions/app_action.dart';
import '../documents/document_extensions.dart';
import '../documents/document_slots.dart';
import 'debt_offset_suggest/debt_offset_suggest.dart';

/// What the client module `trade` of `trade/` adds to the slots of the
/// generic screens (`trade_module.dart`).
final tradeContributions = <Contribution>[
  // «Підібрати суму заліку» of «Взаємозалік заборгованостей»: the mutual
  // debts with the counterparty and the largest possible offset.
  documentForm.on(
    debtOffsetType,
    DocumentExtension(
      actions: (ctx) => [
        AppAction(
          id: 'suggestOffset',
          label: 'Підібрати суму заліку',
          icon: Icons.compare_arrows,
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
