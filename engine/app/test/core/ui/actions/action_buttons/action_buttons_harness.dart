import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/action_buttons/action_buttons.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

/// Drives `ActionButtons`: the action buttons of an `ActionHost`, found by the
/// id of the action (`Key('action-<id>')`).
class ActionButtonsHarness extends Harness {
  ActionButtonsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionButtonsHarness>(
    'кнопки дій',
    _isActionButtons,
    ActionButtonsHarness.new,
  );

  static bool _isActionButtons(Widget w) => w is ActionButtons;

  /// The button of the action [id].
  ButtonHarness action(String id) => button(Key('action-$id'));

  /// The labels of the buttons, in order.
  List<String> get labels => buttonLabels;

  /// The label of the action [id] with its key («Створити (Ins)»).
  String labelOf(String id) => action(id).label;

  /// Whether the action [id] can be pressed now.
  bool canRun(String id) => action(id).isEnabled;

  /// Why the action [id] is unavailable (the tooltip of its button).
  String? reasonOf(String id) {
    final around = inside(
      find.ancestor(
        of: find.byKey(Key('action-$id')),
        matching: find.byType(Tooltip),
      ),
    ).evaluate();
    return around.isEmpty ? null : (around.last.widget as Tooltip).message;
  }

  /// Whether the action [id] is running (a spinner in its button).
  bool isBusy(String id) => action(id).isBusy;

  /// Whether the button of [id] is a `DangerButton`.
  bool isDanger(String id) =>
      byKey(DangerButtonHarness.kind, Key('action-$id')).exists;

  /// Whether the button of [id] carries the semantics id `action:<id>`.
  bool hasSemanticsId(String id) => inside(
    find.byWidgetPredicate(
      (w) => w is Semantics && w.properties.identifier == 'action:$id',
    ),
  ).evaluate().isNotEmpty;

  /// The look of the button of [id] (filled for the primary action).
  ButtonLook lookOf(String id) => action(id).look;

  /// Presses the button of the action [id].
  Future<void> run(String id) => action(id).tap();

  /// The split button of the action [id], an action with a menu («Провести ▾»):
  /// its main part is `action-<id>` and its arrow `action-<id>-menu`.
  SplitButtonHarness split(String id) => child(
    SplitButtonHarness.kind,
    find.ancestor(
      of: find.byKey(Key('action-$id')),
      matching: find.byType(SplitButton),
    ),
    'кнопка з меню «$id»',
  );

  /// Opens the menu of the split button of [id] (on the screen:
  /// [MenuHarness]; its entries `action-<entry>`, the main one
  /// `action-<id>-entry`).
  Future<MenuHarness> openMenu(String id) => split(id).openMenu();
}

/// `ActionFold`: a place that keeps one line of buttons on a phone (the
/// title bar of a page); its `ActionButtons` and «⋮» inside.
class ActionFoldHarness extends Harness {
  ActionFoldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionFoldHarness>(
    'ряд дій, що складається',
    _isFold,
    ActionFoldHarness.new,
  );

  static bool _isFold(Widget w) => w is ActionFold;

  /// The ids of the action buttons drawn here, in order.
  List<String> get actionIds => [
    for (final e in descendantsOf(element))
      if (keyName(e.widget.key) case final name?
          when name.startsWith('action-') && e.widget is ButtonStyleButton)
        name.substring('action-'.length),
  ];

  /// The labels (or the tooltips) of the buttons drawn here, in order.
  List<String> get labels => buttonLabels;

  /// How many «⋮» are drawn here.
  int get menus => count(
    HarnessKind<WidgetHarness>(
      '«⋮»',
      (w) => w.key == const Key('more-actions'),
      WidgetHarness.new,
    ),
  );
}
