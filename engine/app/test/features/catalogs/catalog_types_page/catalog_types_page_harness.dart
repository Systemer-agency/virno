// Harness of the list of catalog types (`CatalogTypesPage`, «Довідники»).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/catalogs/catalog_types_page/catalog_types_page.dart';

import '../../../harness_core/harness.dart';

class CatalogTypesPageHarness extends Harness {
  CatalogTypesPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogTypesPageHarness>(
    'список довідників',
    _isPage,
    CatalogTypesPageHarness.new,
  );

  static bool _isPage(Widget w) => w is CatalogTypesPage;

  /// The table of the catalog types.
  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// The search field of the list.
  DsSearchFieldHarness get searchField => first(DsSearchFieldHarness.kind);

  /// Types [query] into the search of the list.
  Future<void> search(String query) => searchField.search(query);
}
