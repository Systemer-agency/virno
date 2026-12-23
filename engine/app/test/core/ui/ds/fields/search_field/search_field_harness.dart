import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsSearchField`: the search of journals, catalogs, pickers.
class DsSearchFieldHarness extends Harness with DecoratedField {
  DsSearchFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsSearchFieldHarness>(
    'поле пошуку',
    _isSearch,
    DsSearchFieldHarness.new,
  );

  static bool _isSearch(Widget w) => w is DsSearchField;

  @override
  String get text => fieldEditableUnder(element)?.controller.text ?? '';

  /// The whole query is selected: the next letter replaces it.
  bool get allSelected {
    final c = fieldEditableUnder(element)?.controller;
    if (c == null) return false;
    final s = c.selection;
    return s.start == 0 && s.end == c.text.length;
  }

  String? get label => widgetAs<DsSearchField>().label;
  String? get hint => widgetAs<DsSearchField>().hint;

  /// Types [query] and lets a debounced search run.
  Future<void> search(
    String query, {
    Duration debounce = const Duration(milliseconds: 600),
  }) async {
    await tester.enterText(fieldEditableFinder(this), query);
    await tester.pump(debounce);
    await settle();
  }

  /// Types [query] as a fast typist does, with no pauses, so the debounced
  /// search has not run when the next key arrives.
  Future<void> typeWithoutPause(String query) async {
    await tester.enterText(fieldEditableFinder(this), query);
    await tester.pump();
  }

  /// The «Очистити» button of the field.
  Future<void> clear() => button('Очистити').tap();
}

/// Drives `DsFindScope`: Ctrl+F anywhere inside it moves the keyboard to the
/// search.
class DsFindScopeHarness extends Harness {
  DsFindScopeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFindScopeHarness>(
    'пошук за Ctrl+F',
    _isScope,
    DsFindScopeHarness.new,
  );

  static bool _isScope(Widget w) => w is DsFindScope;

  /// Ctrl+F.
  Future<void> find() => keys.ctrl(LogicalKeyboardKey.keyF);
}
