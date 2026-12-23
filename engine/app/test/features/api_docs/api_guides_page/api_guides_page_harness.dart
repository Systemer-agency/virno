// Harness of the recipes of «Опис API» (`ApiGuidesPage`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_guides_page/api_guides_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiGuidesPageHarness extends Harness {
  ApiGuidesPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiGuidesPageHarness>(
    'рецепти API',
    _isPage,
    ApiGuidesPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiGuidesPage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// The recipes (`grid:apiDocs.guides`).
  DenseTableHarness get table => grid('apiDocs.guides');
}
