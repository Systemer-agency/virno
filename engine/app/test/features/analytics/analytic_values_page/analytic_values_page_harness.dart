// Harness of the list of the values of a type of analytics
// (`AnalyticValuesPage`): the catalog list of the program with the type
// fixed — its title, rows and actions.
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/analytics/analytic_values_page/analytic_values_page.dart';

import '../../../harness_core/harness.dart';

class AnalyticValuesPageHarness extends Harness {
  AnalyticValuesPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AnalyticValuesPageHarness>(
    'значення виду аналітики',
    _isPage,
    AnalyticValuesPageHarness.new,
  );

  static bool _isPage(Widget w) => w is AnalyticValuesPage;

  /// The page title.
  String get title => first(PageFrameHarness.kind).title;

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// The names of the values, top down.
  List<String> get names => table.columnTexts('Назва');

  /// The empty state of an unknown type.
  String get emptyMessage => first(EmptyStateHarness.kind).message;

  /// Ins: a new value of the type.
  Future<void> create() => press(LogicalKeyboardKey.insert);

  /// Enter on the value [name]: its card.
  Future<void> open(String name) => table.rowWithText(name).open();
}
