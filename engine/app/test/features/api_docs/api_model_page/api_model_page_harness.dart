// Harness of the model of «Опис API» (`ApiModelPage`): the types of every
// module by kind.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_model_page/api_model_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiModelPageHarness extends Harness {
  ApiModelPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiModelPageHarness>(
    'модель даних API',
    _isPage,
    ApiModelPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiModelPage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// «Документи», «Довідники», «Звіти», «Регламентовані форми», «Регістри».
  SectionTabsHarness get tabs => first(SectionTabsHarness.kind);

  /// The list of [kind] (`documents`, `catalogs`, `reports`, `regforms`,
  /// `registers`).
  ListBuilderHarness list(String kind) => where(
    ListBuilderHarness.kind,
    (l) => l.sortId == 'apiDocs.model.$kind',
    what: 'виду «$kind»',
  );
}
