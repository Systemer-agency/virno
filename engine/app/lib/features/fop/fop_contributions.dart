import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/models/sections.dart';
import '../../core/modules/slot.dart';
import '../dashboard/dashboard_slots.dart';
import '../setup/setup_slots.dart';
import 'fop_api.dart';
import 'fop_dashboard_card.dart';
import 'fop_setup/fop_setup.dart';

/// What the client module `fop` of `fop/` adds to the slots of the
/// generic screens (`fop_module.dart`).
final fopContributions = <Contribution>[
  // Adds the single tax parts of `draft.modules.fop` and the «Дохід з початку
  // року» tab of the «Нове підприємство» balances.
  for (final part in fopSetupParts) setupPart.add(part),
  // The limit and the nearest payments of a payer of the
  // single tax, over the key balances of the dashboard.
  dashboardPanel.add(
    DashboardPanel(
      place: DashboardPlace.underOverview,
      applies: (profile) => profile.isFop || profile.paysSingleTax,
      // The single tax panel that the card leads to.
      shows: const [
        (kind: MenuItemKind.processor, code: 'fop.panelScreen'),
        (kind: MenuItemKind.processor, code: 'fop.singleTaxPanelScreen'),
      ],
      build: (ctx) => FopDashboardCard(org: ctx.org, period: ctx.period),
      refresh: _refresh,
    ),
  ),
];

/// Refreshes the single tax status and calendar for every organization and
/// date.
void _refresh(WidgetRef ref, DashboardPanelContext ctx) => ref
  ..invalidate(fopStatusProvider)
  ..invalidate(fopCalendarProvider);
