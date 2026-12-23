// Harness of the «Опис API» search opened by its address (`ApiSearchPage`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_search_page/api_search_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiSearchPageHarness extends Harness {
  ApiSearchPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiSearchPageHarness>(
    'пошук API',
    _isPage,
    ApiSearchPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiSearchPage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// What can be searched for (no query yet).
  EmptyStateHarness get hint => first(EmptyStateHarness.kind);
}
