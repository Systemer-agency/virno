// Harness of a module of «Опис API» (`ApiModulePage`): its methods with
// their marks and the filter by effect, its namespaces, the types of its
// model and its recipes.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_module_page/api_module_page.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';

class ApiModulePageHarness extends Harness {
  ApiModulePageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiModulePageHarness>(
    'модуль API',
    _isPage,
    ApiModulePageHarness.new,
  );

  static bool _isPage(Widget w) => w is ApiModulePage;

  ApiDocsFrameHarness get frame => first(ApiDocsFrameHarness.kind);

  /// «Методи», «Простори», the kinds of the model, «Рецепти».
  SectionTabsHarness get tabs => first(SectionTabsHarness.kind);

  /// The methods (`grid:apiDocs.methods`).
  DenseTableHarness get methods => grid('apiDocs.methods');

  /// The names of the methods shown, top to bottom.
  List<String> get methodNames => methods.columnTexts('Метод');

  /// «Показати»: which methods the list shows, by their effect.
  DsDropdownHarness get effectFilter =>
      byKey(DsDropdownHarness.kind, const Key('api-methods-effect'));

  /// The row of the method [name] (it must be on the screen: the list
  /// builds only the rows it shows).
  DenseRowHarness methodRow(String name) {
    final at = methodNames.indexOf(name);
    if (at < 0) {
      throw HarnessFailure(
        '$description: методу «$name» у списку немає. '
        'Є: ${shortList(methodNames)}',
      );
    }
    return methods.row(at);
  }

  /// The marks of the method [name] («бета», «незворотний»).
  List<String> marksOf(String name) => [
    for (final p in methodRow(name).all(StatusPillHarness.kind)) p.label,
  ];

  /// The effect of the method [name] as the list shows it.
  String effectOf(String name) => methodRow(name).cell('Ефект').text;

  /// The kind of the method [name] and, for a query, its speed («запит,
  /// швидко»).
  String kindOf(String name) => methodRow(name).cell('Вид').text;

  /// «Модуль великий…»: the methods come namespace by namespace.
  NoticeBannerHarness get byNamespaceBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-module-by-namespace'));

  /// The namespaces of the module (`grid:apiDocs.namespaces`).
  DenseTableHarness get namespaces => grid('apiDocs.namespaces');

  /// The types of kind [kind] in the model (`documents`, `catalogs`, `reports`,
  /// `regforms`, `registers`).
  DenseTableHarness model(String kind) => grid('apiDocs.module.$kind');

  /// The recipes of the module (`grid:apiDocs.moduleGuides`).
  DenseTableHarness get guides => grid('apiDocs.moduleGuides');

  /// Ctrl+C copies the name of the method under the cursor.
  Future<void> copyName() => keys.ctrl(LogicalKeyboardKey.keyC);

  /// «Вам недоступно: …»: the user does not see the module.
  NoticeBannerHarness get unavailableBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-module-unavailable'));

  /// «Вам доступно N з M…»: some methods are not available to the user.
  NoticeBannerHarness get refusedBanner =>
      byKey(NoticeBannerHarness.kind, const Key('api-module-refused'));

  /// Whether a tooltip on the marks of the method [name] says [text] (the
  /// reason the method is not available).
  bool marksSay(String name, String text) =>
      methodRow(name).cell('Позначки').hasTooltip(text);
}
