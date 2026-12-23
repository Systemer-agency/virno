// Harness of the overview of «Опис API» (`ApiOverviewPage`): what the
// system is, the modules and namespaces, the errors, the first recipes and
// «Зберегти openrpc.json».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_overview_page/api_overview_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiOverviewPageHarness extends Harness {
  ApiOverviewPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiOverviewPageHarness>(
    'огляд API',
    _isPage,
    ApiOverviewPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiOverviewPage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// «Про систему», «Модулі й простори», «Помилки», «Рецепти».
  SectionTabsHarness get tabs => first(SectionTabsHarness.kind);

  /// «Зберегти openrpc.json (Ctrl+S)».
  ButtonHarness get saveButton =>
      first(ActionButtonsHarness.kind).action('saveOpenRpc');

  /// Ctrl+S.
  Future<void> save() => keys.save();

  /// The cards of «Про систему».
  TitledCardHarness card(String title) => where(
    TitledCardHarness.kind,
    (c) => c.title == title,
    what: 'з назвою «$title»',
  );

  /// The value of the line [label] of the first card («Виклики»).
  String fact(String label) => first(KeyValueListHarness.kind).value(label);

  /// The modules and the namespaces (`grid:apiDocs.places`).
  DenseTableHarness get places => grid('apiDocs.places');

  /// What to do on each error (`grid:apiDocs.errors`).
  DenseTableHarness get errors => grid('apiDocs.errors');

  /// The first recipes (`grid:apiDocs.overviewGuides`).
  DenseTableHarness get guides => grid('apiDocs.overviewGuides');

  /// «Усі рецепти» of the tab «Рецепти».
  ButtonHarness get allGuidesButton => button(const Key('action-allGuides'));
}
