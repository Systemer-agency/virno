// Harness of «Довідники → Аналітика» (`AnalyticsPage`): the tabs «Види
// аналітики» and «Правила організації», their lists and actions, the dialog
// of a rule.
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/analytics/analytics_page/analytics_page.dart';

import '../../../harness_core/harness.dart';
import '../analytics_rule_dialog/analytics_rule_dialog_harness.dart';

class AnalyticsPageHarness extends Harness {
  AnalyticsPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AnalyticsPageHarness>(
    'сторінка «Аналітика»',
    _isPage,
    AnalyticsPageHarness.new,
  );

  static bool _isPage(Widget w) => w is AnalyticsPage;

  /// The tab strip.
  AppTabBarHarness get tabs => first(AppTabBarHarness.kind);

  /// Opens the tab [t].
  Future<void> openTab(AnalyticsTab t) => tabs.select(t.label);

  /// The list of the open tab.
  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  DenseTableHarness get table => list.table;

  /// The texts of the column [column] of the open tab, top down.
  List<String> column(String column) => table.columnTexts(column);

  /// The button for action [id] on the open tab.
  ButtonHarness action(String id) => list.action(id);

  /// The keyboard on the first row with [text].
  Future<void> focusRow(String text) => list.selectRow(text);

  /// «На дату» of the rules.
  FieldHarness get date => field('asOf');

  /// The rule dialog on the screen.
  AnalyticsRuleDialogHarness get dialog =>
      screen.first(AnalyticsRuleDialogHarness.kind);

  /// F2 on the selected type of the rules: «Змінити з дати».
  Future<AnalyticsRuleDialogHarness> change() async {
    await press(LogicalKeyboardKey.f2);
    return dialog;
  }

  /// Del on the selected type of the rules: «Вимкнути з дати».
  Future<AnalyticsRuleDialogHarness> switchOff() async {
    await press(LogicalKeyboardKey.delete);
    return dialog;
  }
}
