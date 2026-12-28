import 'package:flutter/widgets.dart';

import '../../models/actions.dart';

/// One user command of a screen: a button of its toolbar and its key.
///
/// The list of actions is built in `build` from the current state (the selected
/// row, the state of the document), like widgets. An `ActionHost` above the
/// screen provides the keys and the busy state, `ActionButtons` draws the
/// buttons and `runAction` runs one.
class AppAction {
  const AppAction({
    required this.id,
    required this.label,
    required this.run,
    this.icon,
    this.shortcut,
    this.enabled = true,
    this.disabledReason,
    this.hint,
    this.primary = false,
    this.quiet = false,
    this.destructive = false,
    this.confirm,
    this.menu = const [],
    this.buttonLabel,
  });

  /// Built from the model: the label (`meta.label`), whether the command is
  /// destructive and its question come from the type's `actions`; whether it
  /// can run now, and why not, comes from the instance's [available] (without
  /// it the action is available). The screen provides the key: the same command
  /// has different keys in a form and in a list. [confirm] is the screen's own
  /// question used instead of the type's, when it depends on the state of the
  /// object (marking a draft for deletion cancels no posting).
  factory AppAction.fromCommand(
    CommandMeta meta, {
    AvailableActions? available,
    String? confirm,
    SingleActivator? shortcut,
    IconData? icon,
    bool primary = false,
    required Future<String?> Function() run,
  }) => AppAction(
    id: meta.id,
    label: meta.label,
    run: run,
    icon: icon,
    shortcut: shortcut,
    enabled: available?.isEnabled(meta.id) ?? true,
    disabledReason: available?.reasonOf(meta.id),
    hint: meta.hint,
    primary: primary,
    destructive: meta.destructive,
    confirm: confirm ?? meta.confirm,
  );

  /// Stable id: the button's key `action-<id>`, its semantics
  /// `action:<id>`.
  final String id;

  /// «Створити» without the key: the tooltip of the button adds «(Ins)».
  final String label;

  /// Does the work; returns the text of a snack bar or `null`.
  final Future<String?> Function() run;

  final IconData? icon;

  /// The key of the action (`AppCommands.create`, `AppCommands.save`, or
  /// a screen's own `SingleActivator`).
  final SingleActivator? shortcut;

  /// Whether the action can run now.
  final bool enabled;

  /// Why it cannot run (Ukrainian): the tooltip of the disabled button.
  final String? disabledReason;

  /// What the action does (Ukrainian, `CommandMeta.hint`): the tooltip of
  /// the available button.
  final String? hint;

  /// The main action of the place: a `FilledButton`; the rest are
  /// `OutlinedButton`.
  final bool primary;

  /// A main action that is not the next step now: «Провести» of a posted
  /// document with no changes, the import beside the step of the period. It
  /// keeps its place and keys (a phone keeps it a button) and is not filled, so
  /// that the one filled button of a screen always says what to do.
  final bool quiet;

  /// Whether the button of the action is filled.
  bool get filled => primary && !quiet;

  /// Whether it removes or cancels something (drawn as a `DangerButton`). Such
  /// an action asks first: with [confirm] using the question of the core,
  /// otherwise in its own `run` (a dialog where the database name is typed).
  final bool destructive;

  /// The ids of the host's other actions in the «▾» menu of this action's
  /// button. The button is then a `SplitButton`: its main part runs this action
  /// and the arrow opens the menu of [menu] («Провести ▾» of a document with
  /// «Записати» in its menu, «Записати і закрити ▾» of a card). An action named
  /// here is an entry of that menu, never a separate button, and «⋮» does not
  /// repeat it. This action's own id may be listed too: its entry is then the
  /// main one, in bold, like the default form in «Друк ▾», for a button whose
  /// label is shorter than what it does ([buttonLabel]). The key of such a
  /// button is shown in its tooltip, never in its label.
  final List<String> menu;

  /// The label of the button when it is shorter than [label]: «Провести» for
  /// «Провести і закрити». The main part of «Провести ▾» runs the variant
  /// chosen by the setting «Після проведення лишатися в документі», and its
  /// menu names both; the tooltip says [label] with the key.
  final String? buttonLabel;

  /// The question asked before the action runs (it names the object: «Вимкнути
  /// користувача «…»?»); if set, the action asks it.
  final String? confirm;
}
