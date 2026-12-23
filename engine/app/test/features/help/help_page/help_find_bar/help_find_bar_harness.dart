// Drives the search on the open page of the help (`HelpFindBar`, Ctrl+F): its
// field, the counter «3 з 12», the previous and the next match, and «Закрити».
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/help/help_page/help_find_bar/help_find_bar.dart';

import '../../../../harness_core/harness.dart';

class HelpFindBarHarness extends Harness {
  HelpFindBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelpFindBarHarness>(
    'пошук на сторінці довідки',
    _isBar,
    HelpFindBarHarness.new,
  );

  static bool _isBar(Widget w) => w is HelpFindBar;

  /// The search field (`help-find-field`).
  DsSearchFieldHarness get field =>
      byKey(DsSearchFieldHarness.kind, const Key('help-find-field'));

  /// What the field holds.
  String get query => field.text;

  /// The counter: «3 з 12», «Немає збігів», or nothing.
  String get counter =>
      byKey(WidgetHarness.kind, const Key('help-find-count')).text;

  /// Types [query] into the field (the search runs as the text changes).
  Future<void> type(String query) =>
      field.search(query, debounce: Duration.zero);

  ButtonHarness get previousButton =>
      byKey(ButtonHarness.kind, const Key('help-find-previous'));
  ButtonHarness get nextButton =>
      byKey(ButtonHarness.kind, const Key('help-find-next'));
  ButtonHarness get closeButton =>
      byKey(ButtonHarness.kind, const Key('help-find-close'));

  /// Whether the keyboard is in the field.
  bool get fieldHasFocus => field.hasFocus;

  /// Enter / Shift+Enter in the field.
  Future<void> enter() => keys.enter();
  Future<void> shiftEnter() => keys.shift(LogicalKeyboardKey.enter);

  /// F3 / Shift+F3.
  Future<void> f3() => keys.press(LogicalKeyboardKey.f3);
  Future<void> shiftF3() => keys.shift(LogicalKeyboardKey.f3);
}
