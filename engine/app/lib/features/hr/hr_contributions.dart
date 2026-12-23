import 'package:material_ui/material_ui.dart';

import '../../core/modules/slot.dart';
import '../catalogs/catalog_extensions.dart';
import '../catalogs/catalog_item_page/party_documents_panel.dart';
import '../catalogs/catalog_slots.dart';
import 'hr_api.dart' show HrCodes;

/// What the client module `payroll` of `hr/` adds to the slots of the
/// generic screens (`hr_module.dart`).
final hrContributions = <Contribution>[
  // Adds a tab with the employee's documents beside the card's «Проводки»: the
  // payroll, orders, advance reports and payments where the employee is a
  // party.
  catalogCard.on(
    HrCodes.employee,
    CatalogExtension(
      tabs: (ctx) => [
        CatalogSideTab(
          'Документи',
          key: const Key('employee-tab-documents'),
          PartyDocumentsPanel(
            key: ValueKey('documents:${ctx.item.id}'),
            party: ctx.item.id!,
            // An employee belongs to their own organization (`orgScoped`).
            org: ctx.org,
          ),
        ),
      ],
    ),
  ),
];
