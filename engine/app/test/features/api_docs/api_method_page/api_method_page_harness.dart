// Harness of a method of «Опис API» (`ApiMethodPage`): what it does, the
// trees of its params and result, its errors, its examples and what is
// related to it.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_docs_parts.dart';
import 'package:oblik/features/api_docs/api_method_page/api_method_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiMethodPageHarness extends Harness {
  ApiMethodPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiMethodPageHarness>(
    'метод API',
    _isPage,
    ApiMethodPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiMethodPage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// «Опис», «Параметри», «Результат», «Помилки», «Приклади», «Пов'язані».
  SectionTabsHarness get tabs => first(SectionTabsHarness.kind);

  /// The method's kind, query speed, effect and marks («команда», «записує
  /// проводки», «бета»).
  List<String> get marks => [
    for (final p in first(_marks).all(StatusPillHarness.kind)) p.label,
  ];

  static final _marks = HarnessKind<WidgetHarness>(
    'позначки методу',
    (w) => w is ApiMethodMarks,
    WidgetHarness.new,
  );

  /// «Дію не скасувати: перед викликом агент питає людину…».
  NoticeBannerHarness get irreversibleBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-method-irreversible'));

  NoticeBannerHarness get confirmBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-method-confirm'));

  /// The value of the [label] line in «Відомості».
  String fact(String label) => first(KeyValueListHarness.kind).value(label);

  /// The params (`grid:apiDocs.params`).
  SchemaTreeHarness get params =>
      byId(SchemaTreeHarness.kind, 'grid:apiDocs.params');

  /// The result (`grid:apiDocs.result`).
  SchemaTreeHarness get result =>
      byId(SchemaTreeHarness.kind, 'grid:apiDocs.result');

  /// The errors (`grid:apiDocs.methodErrors`).
  DenseTableHarness get errors => grid('apiDocs.methodErrors');

  /// The examples (`grid:apiDocs.examples`).
  DenseTableHarness get examples => grid('apiDocs.examples');

  /// «Приклади … завантажено окремим запитом»: the answer of the method
  /// left them out of its budget (`status:api-method-examples-separate`).
  NoticeBannerHarness get separateExamples => byKey(
    NoticeBannerHarness.kind,
    const Key('api-method-examples-separate'),
  );

  /// The JSON-RPC request of the example under the cursor.
  String get request => _code('api-example-copy-request');

  /// The response of the example under the cursor.
  String get answer => _code('api-example-copy-answer');

  String _code(String copyKey) => where(
    _codeBlock,
    (b) => b.widgetAs<ApiCodeBlock>().copyKey == Key(copyKey),
    what: 'з кнопкою «$copyKey»',
  ).widgetAs<ApiCodeBlock>().text;

  static final _codeBlock = HarnessKind<WidgetHarness>(
    'машинний текст',
    (w) => w is ApiCodeBlock,
    WidgetHarness.new,
  );

  /// Ctrl+C copies the request of the example under the cursor.
  Future<void> copyRequest() => keys.ctrl(LogicalKeyboardKey.keyC);

  /// Ctrl+Shift+C copies its response.
  Future<void> copyAnswer() => keys.ctrlShift(LogicalKeyboardKey.keyC);

  /// What is related to the method (`grid:apiDocs.methodRelated`).
  DenseTableHarness get related => grid('apiDocs.methodRelated');

  /// The page could not be loaded.
  ErrorPanelHarness get loadError => first(ErrorPanelHarness.kind);

  /// «Вам недоступно: …»: the user may not call the method.
  NoticeBannerHarness get unavailableBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-method-unavailable'));

  bool get isUnavailable =>
      keyed(const Key('api-method-unavailable')).evaluate().isNotEmpty;
}
