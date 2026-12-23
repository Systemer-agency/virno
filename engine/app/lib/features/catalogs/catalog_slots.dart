import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import 'catalog_extensions.dart';

/// What modules add to the generic card of a catalog item:
/// `catalogCard.on(type, …)` for one catalog type, `catalogCard.add(…)` for
/// every type. A module contributes from its `<x>_contributions.dart`; the card
/// reads [catalogExtensionsOf] and imports no module.
const catalogCard = Slot<CatalogExtension>('catalogs.card');

/// What the core ([coreCatalogExtensions]) and [modules] add to the card of a
/// [type] item: the core's first, then the modules' extensions for every type
/// and for [type], each in module order (`lib/modules.dart`).
CatalogExtensions catalogExtensionsOf(ActiveModules modules, String type) =>
    CatalogExtensions.merge([
      ?coreCatalogExtensions[type],
      ...modules.of(catalogCard),
      ...modules.of(catalogCard, type),
    ]);
