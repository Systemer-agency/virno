import 'dart:async';
import 'dart:ui' show Tristate;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/pages_focus_scope/pages_focus_scope.dart';

import '../../../harness_core/core.dart';

/// The focus scope around the page navigator (`PagesFocusScope`): whether the
/// pages have the keyboard, whether they are currently kept from taking it by
/// themselves, and what the semantics say about a focusable widget on a page.
class PagesFocusScopeHarness extends Harness {
  PagesFocusScopeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PagesFocusScopeHarness>(
    'область сторінок',
    _isScope,
    PagesFocusScopeHarness.new,
  );

  static bool _isScope(Widget w) => w is PagesFocusScope;

  /// The node of the scope (its `FocusScope`).
  PagesFocusScopeNode get _node {
    PagesFocusScopeNode? found;
    void visit(Element e) {
      if (found != null) return;
      final w = e.widget;
      if (w is FocusScope && w.focusNode is PagesFocusScopeNode) {
        found = w.focusNode as PagesFocusScopeNode;
        return;
      }
      e.visitChildElements(visit);
    }

    visit(element);
    final node = found;
    if (node == null) {
      throw HarnessFailure('$description: немає вузла фокуса області.');
    }
    return node;
  }

  /// Whether the primary focus is in a page (or the navigator).
  bool get pagesHaveFocus => _node.hasFocus;

  /// Whether no page node takes the focus by itself for now, because a page
  /// arrived while the keyboard was in a text field outside the pages.
  bool get keeping => _node.keeping;

  /// Makes the scope of the page containing the widget [key] request the focus,
  /// as the navigator and the web engine do for a page, without any key press
  /// or click.
  void pageTakesFocus(Key key) =>
      FocusScope.of(tester.element(inside(find.byKey(key)))).requestFocus();

  /// While [act] runs, the page containing the widget [key] takes the focus
  /// every time a node outside the pages gets it, either [afterFrame] or
  /// immediately in a microtask, as the browser does when the input of a newly
  /// focused field gives the focus of the view to the page. Returns the number
  /// of times; [most] ends it, or an endless tug of war would hang the test
  /// too.
  Future<int> pageTakesFocusEachTime(
    Key key,
    Future<void> Function() act, {
    bool afterFrame = false,
    int most = 1000,
  }) async {
    final scope = FocusScope.of(tester.element(inside(find.byKey(key))));
    var taken = 0;
    var over = false;
    void take() {
      if (over || _node.hasFocus || taken >= most) return;
      taken++;
      scope.requestFocus();
    }

    void look() {
      if (_node.hasFocus) return;
      if (afterFrame) {
        tester.binding.addPostFrameCallback((_) => take());
      } else {
        scheduleMicrotask(take);
      }
    }

    FocusManager.instance.addListener(look);
    try {
      await act();
    } finally {
      over = true;
      FocusManager.instance.removeListener(look);
    }
    return taken;
  }

  /// Whether the semantics of the widget with [key] in the pages say it can
  /// take the focus (`focusable`: a screen reader may put its cursor on
  /// it, the web engine gives its element a `tabindex`).
  bool focusableInSemantics(Key key) {
    final node = tester.getSemantics(inside(find.byKey(key)).first);
    // focusable: the flag «focused» is set, true or false
    return node.getSemanticsData().flagsCollection.isFocused != Tristate.none;
  }
}
