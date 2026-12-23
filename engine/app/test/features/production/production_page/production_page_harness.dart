// Harness of the production section (`ProductionPage`): the tabs of
// costing, planned cost, cost articles and division settings.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/production/production_page/production_page.dart';

import '../../../harness_core/harness.dart';

class ProductionPageHarness extends Harness {
  ProductionPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ProductionPageHarness>(
    'виробництво',
    _isPage,
    ProductionPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ProductionPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  // ---- cost articles ------------------------------------------------------

  /// The list [field] (`cost`, `behavior`, `element`) of the article
  /// [code] (`article-<field>-<code>`).
  DsInlineDropdownHarness articleChoice(String field, String code) =>
      byKey(DsInlineDropdownHarness.kind, Key('article-$field-$code'));

  /// Opens the list [field] of the article [code] and clicks [label].
  Future<void> chooseArticle(String field, String code, String label) =>
      articleChoice(field, code).choose(label);

  ButtonHarness get articlesSaveButton =>
      button(const Key('action-saveArticles'));

  // ---- divisions ----------------------------------------------------------

  DenseTableHarness get divisions =>
      byKey(DenseTableHarness.kind, const Key('divisions-table'));

  // ---- planned cost -------------------------------------------------------

  DsDropdownHarness get plannedProduct =>
      byKey(DsDropdownHarness.kind, const Key('planned-product'));

  WidgetHarness get plannedMissing =>
      byKey(WidgetHarness.kind, const Key('planned-missing'));

  ButtonHarness get plannedCreateButton =>
      button(const Key('action-createPlanned'));

  /// «Змінити налаштування» of the divisions (a new «Налаштування виробничого підрозділу»).
  ButtonHarness get divisionSetupButton =>
      byKey(ButtonHarness.kind, const Key('division-setup-new'));
}

/// The choice of a variant in a `DsInlineDropdown` (a `DropdownButton`):
/// the open list lives in the overlay, as the menu items of its route.
extension DsInlineDropdownChoice on DsInlineDropdownHarness {
  /// Opens the list and clicks the variant [label] (the last match with that
  /// text, because the open list covers the button).
  Future<void> choose(String label) async {
    await tap();
    final items = find.byWidgetPredicate(
      (w) => w is DropdownMenuItem,
      description: 'варіант списку',
    );
    final option = find.descendant(of: items, matching: find.text(label));
    if (option.evaluate().isEmpty) {
      throw HarnessFailure('$description: немає варіанта «$label».');
    }
    await tester.tap(option.last);
    await settle();
  }
}
