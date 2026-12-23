// Harness of a recipe of «Опис API» (`ApiGuidePage`): its steps, the step
// under the cursor and what the recipe is about.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_docs_parts.dart';
import 'package:oblik/features/api_docs/api_guide_page/api_guide_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiGuidePageHarness extends Harness {
  ApiGuidePageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiGuidePageHarness>(
    'рецепт API',
    _isPage,
    ApiGuidePageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiGuidePage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// «Кроки», «Про рецепт».
  SectionTabsHarness get tabs => first(SectionTabsHarness.kind);

  /// The steps (`grid:apiDocs.guideSteps`).
  DenseTableHarness get steps => grid('apiDocs.guideSteps');

  /// The params of the step under the cursor, as JSON.
  String get params => first(_codeBlock).widgetAs<ApiCodeBlock>().text;

  static final _codeBlock = HarnessKind<WidgetHarness>(
    'машинний текст',
    (w) => w is ApiCodeBlock,
    WidgetHarness.new,
  );

  /// The card [title] of the step or of «Про рецепт».
  TitledCardHarness card(String title) => where(
    TitledCardHarness.kind,
    (c) => c.title == title,
    what: 'з назвою «$title»',
  );

  bool hasCard(String title) =>
      all(TitledCardHarness.kind).any((c) => c.title == title);

  /// Ctrl+C copies the params of the step under the cursor.
  Future<void> copyParams() => keys.ctrl(LogicalKeyboardKey.keyC);

  /// «Вам недоступно: Крок …».
  NoticeBannerHarness get unavailableBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-guide-unavailable'));
}
