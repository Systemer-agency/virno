import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives the snack bar on screen (`showSnack`, `showErrorSnack`): a `SnackBar`
/// at the bottom, or on a phone the strip at the top of the window ([Snack] in
/// a `MaterialBanner`), with the same methods for both.
class SnackHarness extends Harness {
  SnackHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SnackHarness>(
    'снекбар',
    _isSnack,
    SnackHarness.new,
  );

  static bool _isSnack(Widget w) =>
      w is SnackBar || (w is MaterialBanner && w.content is Snack);

  /// The strip at the top of a phone, `null` for a snack bar.
  MaterialBanner? get _banner =>
      widgetAs<Widget>() is MaterialBanner ? widgetAs<MaterialBanner>() : null;

  SnackBar get _snack => widgetAs<SnackBar>();

  Widget get _content => _banner?.content ?? _snack.content;

  /// Whether it is the strip at the top of the window (a phone), not a
  /// snack bar at the bottom.
  bool get isOnTop => _banner != null;

  /// Where the strip of a phone is drawn, without the free place at its
  /// start (that of «☰»).
  Rect get stripRect => tester.getRect(inside(find.byType(Material)).first);

  /// The message (the text of its content).
  String get message {
    final content = find.byWidget(_content).evaluate();
    if (content.isEmpty) return '';
    final action = isOnTop ? null : actionLabel;
    return [
      for (final t in textsUnder(content.first))
        if (t != action) t,
    ].join(' ');
  }

  /// What the snack bar says in the semantics tree: the labels of its nodes,
  /// one per line. The value of a text field is not included (the browser shows
  /// a read-only one as empty).
  String get spoken {
    final lines = <String>[];
    void visit(SemanticsNode node) {
      final label = node.getSemanticsData().label;
      if (label.isNotEmpty) lines.add(label);
      node.visitChildren((child) {
        visit(child);
        return true;
      });
    }

    visit(tester.getSemantics(find.byWidget(_content)));
    return lines.join('\n');
  }

  Color? get backgroundColor =>
      _banner?.backgroundColor ?? _snack.backgroundColor;
  Duration get duration =>
      isOnTop ? (_content as Snack).duration : _snack.duration;

  /// The label of its action, if any.
  String? get actionLabel {
    if (isOnTop) return (_content as Snack).actionLabel;
    final action = inside(find.byType(SnackBarAction)).evaluate();
    return action.isEmpty
        ? null
        : (action.first.widget as SnackBarAction).label;
  }

  /// Clicks the action of the snack bar.
  Future<void> tapAction() async {
    final action = isOnTop
        ? inside(find.byKey(Snack.actionKey))
        : inside(find.byType(SnackBarAction));
    if (action.evaluate().isEmpty) {
      throw HarnessFailure('$description: у снекбара немає дії.');
    }
    await tester.tap(action.first);
    await settle();
  }

  /// «×», which closes the message immediately.
  ButtonHarness get closeButton => byKey(ButtonHarness.kind, Snack.closeKey);
}

/// Esc of the snack bars at the root of the app ([SnackEscape]).
class SnackEscapeHarness extends Harness {
  SnackEscapeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SnackEscapeHarness>(
    'Esc снекбара',
    _isEscape,
    SnackEscapeHarness.new,
  );

  static bool _isEscape(Widget w) => w is SnackEscape;

  /// Presses Esc where the focus is; whether some widget took the key.
  Future<bool> escape() async {
    final taken = await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle();
    return taken;
  }
}

/// Snack bars on the screen.
extension SnackLookup on Harness {
  /// The snack bar shown now (the last one).
  SnackHarness get snack => last(SnackHarness.kind);

  /// The messages of the snack bars in the tree.
  List<String> get snackMessages => [
    for (final s in all(SnackHarness.kind)) s.message,
  ];
}
