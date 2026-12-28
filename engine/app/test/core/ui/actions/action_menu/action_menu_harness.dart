import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/action_menu/action_menu.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

/// An open menu of actions (`showActionMenu`): the menu of a row, of «⋮».
/// It lives in the overlay, as the menu does.
class ActionMenuHarness extends Harness {
  ActionMenuHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionMenuHarness>(
    'меню дій',
    _isActionMenu,
    ActionMenuHarness.new,
  );

  static bool _isActionMenu(Widget w) =>
      w is ArrowMenu && w.key == actionMenuKey;

  static const _prefix = 'action-menu-';

  List<PopupMenuItem<String>> get _items => [
    for (final e in descendantsOf(element))
      if (e.widget case final PopupMenuItem<String> item
          when keyName(item.key)?.startsWith(_prefix) ?? false)
        item,
  ];

  /// The ids of the actions in the menu, in order.
  List<String> get ids => [
    for (final i in _items) keyName(i.key)!.substring(_prefix.length),
  ];

  PopupMenuItem<String> _item(String id) {
    for (final i in _items) {
      if (keyName(i.key) == '$_prefix$id') return i;
    }
    throw HarnessFailure(
      '$description: немає дії «$id». Є: ${shortList(ids)}.',
    );
  }

  WidgetHarness _entry(String id) {
    _item(id);
    return child(
      WidgetHarness.kind,
      inside(find.byKey(Key('$_prefix$id'))),
      'пункт «$id»',
    );
  }

  /// The texts of the entry [id]: the label with its key, then the reason
  /// of an unavailable action.
  List<String> textsOf(String id) => _entry(id).texts;

  /// The label of the entry [id] («Відкрити (F2)»; with a finger, «Відкрити»).
  String labelOf(String id) => textsOf(id).first;

  /// Why the action [id] cannot run, `null` when it can.
  String? reasonOf(String id) {
    final t = textsOf(id);
    return t.length > 1 ? t[1] : null;
  }

  /// Whether the action [id] can be chosen.
  bool canRun(String id) => _item(id).enabled;

  /// Whether the action [id] is written in red, as a destructive one is.
  bool isDanger(String id) {
    final label = labelOf(id);
    final error = Theme.of(element).colorScheme.error;
    return descendantsOf(_entry(id).element).any(
      (e) => switch (e.widget) {
        final Text t => t.data == label && t.style?.color == error,
        _ => false,
      },
    );
  }

  /// Chooses the action [id] with the mouse.
  Future<void> choose(String id) => _entry(id).click();

  /// Chooses the action [id] and returns before any frame: keys may be typed
  /// into a dialog it opens.
  Future<void> chooseWithoutSettle(String id) =>
      _entry(id).clickWithoutSettle();

  /// Chooses the action [id] with a finger.
  Future<void> touchEntry(String id) => _entry(id).touch();

  // ---- the screen's own entries (`ActionMenuEntry`) -------------------

  List<PopupMenuItem<String>> get _extras => [
    for (final e in descendantsOf(element))
      if (e.widget case final PopupMenuItem<String> item
          when !(keyName(item.key)?.startsWith(_prefix) ?? true))
        item,
  ];

  /// The ids of the screen's own entries (`Key(id)`), in order, after the
  /// actions.
  List<String> get extraIds => [for (final i in _extras) keyName(i.key)!];

  WidgetHarness _extra(String id) {
    if (!extraIds.contains(id)) {
      throw HarnessFailure(
        '$description: немає пункту «$id». Є: ${shortList(extraIds)}.',
      );
    }
    return child(WidgetHarness.kind, inside(find.byKey(Key(id))), '«$id»');
  }

  /// The texts of the screen's own entry [id]: its label, then the reason it is
  /// unavailable.
  List<String> extraTextsOf(String id) => _extra(id).texts;

  /// Whether the screen's own entry [id] can be chosen.
  bool canChooseExtra(String id) =>
      _extras.firstWhere((i) => keyName(i.key) == id).enabled;

  /// Chooses the screen's own entry [id] with the mouse.
  Future<void> chooseExtra(String id) => _extra(id).click();

  /// Chooses the screen's own entry [id] with a finger.
  Future<void> touchExtra(String id) => _extra(id).touch();

  /// Chooses the screen's own entry [id] from the keyboard, as a user without a
  /// mouse does: ↓ to the first entry and on through the entries that can be
  /// chosen, then Enter.
  Future<void> chooseExtraByKeys(String id) async {
    final all = [
      for (final e in descendantsOf(element))
        if (e.widget case final PopupMenuItem<String> item) item,
    ];
    final at = all.indexWhere((i) => keyName(i.key) == id);
    if (at < 0) {
      throw HarnessFailure(
        '$description: немає пункту «$id». Є: ${shortList(extraIds)}.',
      );
    }
    final steps = all.take(at + 1).where((i) => i.enabled).length;
    for (var i = 0; i < steps; i++) {
      await press(LogicalKeyboardKey.arrowDown);
    }
    await press(LogicalKeyboardKey.enter);
  }

  /// How many lines divide the entries.
  int get dividers =>
      descendantsOf(element).where((e) => e.widget is PopupMenuDivider).length;
}

/// `ActionMoreButton`: «⋮» with the actions no button draws.
class ActionMoreButtonHarness extends Harness {
  ActionMoreButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionMoreButtonHarness>(
    'кнопка «Інші дії»',
    _isMore,
    ActionMoreButtonHarness.new,
  );

  static bool _isMore(Widget w) => w is ActionMoreButton;

  ToolbarIconButtonHarness get _button =>
      byKey(ToolbarIconButtonHarness.kind, const Key('more-actions'));

  /// Whether «⋮» is drawn (some action has no button).
  bool get isShown => _button.exists;

  /// Opens the menu with the mouse.
  Future<ActionMenuHarness> open() async {
    await _button.click();
    return screen.first(ActionMenuHarness.kind);
  }

  /// Opens the menu with a finger.
  Future<ActionMenuHarness> touchOpen() async {
    await _button.touch();
    return screen.first(ActionMenuHarness.kind);
  }

  /// Opens the menu of a cascade (`ActionMoreButton(cascading: true)`, a
  /// menu of a desktop form) with the mouse.
  Future<MenuHarness> openCascade() async {
    await _button.click();
    return MenuHarness(tester);
  }

  /// Opens the menu of a cascade with a finger.
  Future<MenuHarness> touchOpenCascade() async {
    await _button.touch();
    return MenuHarness(tester);
  }
}

extension ActionMenuLookup on Harness {
  /// The open menu of actions.
  ActionMenuHarness get actionMenu => screen.first(ActionMenuHarness.kind);

  /// «⋮» of the actions without a button.
  ActionMoreButtonHarness get moreActions =>
      first(ActionMoreButtonHarness.kind);
}
