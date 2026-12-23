import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core/modules/slot.dart';
import '../../core/ui/ds/ds.dart';
import '../closing/closing_slots.dart';
import 'profit_tax_regime_dialog/profit_tax_regime_dialog.dart';

/// What the client module `closing` of `profit_tax/` adds to the slots of
/// the generic screens (`profit_tax_module.dart`).
final profitTaxContributions = <Contribution>[
  closingPage.add(
    ClosingExtension(
      // «Журнал закриття»: the first report in a month's menu.
      reports: const [
        ClosingReport('closing.journal', 'Журнал закриття', order: 10),
      ],
      // «Податок на прибуток: режим <рік>» for a payer of the profit tax
      // (ПКУ пп. 134.1.1, п. 137.4, 137.5, п. 140.4.4).
      monthActions: _regimeButton,
    ),
  ),
];

List<Widget> _regimeButton(ClosingMonthContext ctx) => [
  if (ctx.profile.paysProfitTax)
    keyedAction(
      TextButton.icon(
        key: const Key('profit-tax-regime'),
        onPressed: () => unawaited(
          showProfitTaxRegimeDialog(
            ctx.context,
            org: ctx.org,
            year: ctx.period.year,
          ),
        ),
        icon: const Icon(Icons.account_balance_outlined),
        label: Text('Податок на прибуток: режим ${ctx.period.year}'),
      ),
    ),
];
