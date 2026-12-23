import 'package:material_ui/material_ui.dart';

import '../../core/modules/slot.dart';
import '../catalogs/catalog_extensions.dart';
import '../catalogs/catalog_slots.dart';
import '../sections/section_slots.dart';
import '../setup/setup_logic.dart';
import '../setup/setup_slots.dart';
import 'asset_panels.dart';
import 'assets_routes.dart';

/// The document «Введення залишків необоротних активів» of the module.
const assetOpeningType = 'assets.opening';

/// What the client module `assets` of `assets/` adds to the slots of the
/// generic screens (`assets_module.dart`).
final assetsContributions = <Contribution>[
  // Adds the panels of a fixed asset on the right of its card.
  catalogCard.on(
    fixedAssetCatalog,
    CatalogExtension(side: (ctx) => AssetPanels(assetId: ctx.item.id!)),
  ),
  // What `org.create` reports for the document of the opening balances of
  // the fixed assets it posts.
  setupPart.add(
    const SetupPart(
      SetupStep.summary,
      created: {assetOpeningType: 'Введення залишків ОЗ (проведено)'},
    ),
  ),
  // Adds «Розрахунок за активами», the depreciation of every asset for a month.
  // The page opens from the page of «ОЗ і НМА» (for the working period) and
  // from next to the diagnostics of the `assets.depreciation` step of «Закриття
  // періоду» (for its month).
  processorScreen.on(
    'assets.depreciation.preview',
    const ProcessorScreen(
      route: AssetsRoutes.depreciation,
      button: ProcessorButton(
        id: 'depreciation-preview-open',
        label: 'Розрахунок за активами',
        icon: Icons.calculate_outlined,
      ),
    ),
  ),
];
