// Harness of a schema of «Опис API» (`ApiSchemaPage`): the tree of the
// fields, the purpose of a body, what the type is and what is related.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_schema_page/api_schema_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiSchemaPageHarness extends Harness {
  ApiSchemaPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiSchemaPageHarness>(
    'схема API',
    _isPage,
    ApiSchemaPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiSchemaPage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// The fields (`grid:apiDocs.schema`).
  SchemaTreeHarness get tree =>
      byId(SchemaTreeHarness.kind, 'grid:apiDocs.schema');

  /// «Для запису / Для проведення», «Елемент / Група».
  AppSegmentedHarness get purpose =>
      byKey(AppSegmentedHarness.kind, const Key('api-schema-purpose'));

  bool get hasPurpose => has(AppSegmentedHarness.kind);

  /// What the type is: «Проводиться», «Друковані форми», «Норма»…
  Map<String, String> get facts => has(KeyValueListHarness.kind)
      ? first(KeyValueListHarness.kind).values
      : const {};

  /// The banner of an error case: its code, its name and what to do next.
  NoticeBannerHarness get errorBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-schema-error'));

  /// Whether there are tabs «Поля» and «Методи і зв'язки», which appear only
  /// when the schema has relations.
  bool get hasTabs => has(SectionTabsHarness.kind);
  SectionTabsHarness get tabs => first(SectionTabsHarness.kind);

  /// The methods and the types related to the schema
  /// (`grid:apiDocs.schemaRelated`).
  DenseTableHarness get related => grid('apiDocs.schemaRelated');

  /// The page could not be loaded.
  ErrorPanelHarness get loadError => first(ErrorPanelHarness.kind);

  /// «Вам недоступно: «Провести»» with the reasons.
  NoticeBannerHarness get unavailableBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-schema-unavailable'));
}
