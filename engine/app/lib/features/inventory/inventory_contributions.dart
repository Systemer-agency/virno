import 'package:material_ui/material_ui.dart';

import '../../core/modules/slot.dart';
import '../sections/section_slots.dart';
import 'inventory_routes.dart';

/// What the client module `inventory` of `inventory/` adds to the slots of the
/// generic screens (`inventory_module.dart`).
final inventoryContributions = <Contribution>[
  // «Перевірити собівартість», the costing check, is a page opened from the
  // «Склад» page and from «Закриття періоду» (the whole-year processor of the
  // step `inventory.costing_check`).
  processorScreen.on(
    'inventory.costing.check',
    const ProcessorScreen(
      route: InventoryRoutes.costingCheck,
      button: ProcessorButton(
        id: 'costingCheck',
        label: 'Перевірити собівартість',
        icon: Icons.fact_check_outlined,
      ),
    ),
  ),
  // The full recalculation is offered by the same page, after the check.
  processorScreen.on(
    'inventory.costing.recalculate',
    const ProcessorScreen(route: InventoryRoutes.costingCheck),
  ),
];
