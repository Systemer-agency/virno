import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../app_dialog/app_dialog.dart';
import '../../input_mode/input_mode.dart';
import '../../ds/ds.dart';
import '../../tab_order.dart';
import '../action_host/action_host.dart';
import '../action_menu/action_menu.dart';
import '../app_action.dart';
import '../app_commands.dart';

/// Buttons for the actions of the nearest [ActionHost] in an [ActionBar], in
/// the order of its list. The label says what the action does, and the tooltip
/// its key («Створити (Ins)»; not in touch mode, `AppCommands.withKey`).
/// [AppAction.primary] is a `FilledButton` (outlined while it is
/// [AppAction.quiet]), [AppAction.destructive] a `DangerButton`, the rest are
/// `OutlinedButton`. An unavailable action is a disabled button with the reason
/// in its tooltip, and the running one is a [BusyButton]. While an action runs,
/// the others are disabled.
///
/// An action with a [AppAction.menu] is a [SplitButton] («Провести ▾»,
/// «Записати і закрити ▾»): its main part runs it, and the arrow opens the menu
/// of the actions it names. These are only entries of that menu, never separate
/// buttons, and «⋮» does not repeat them (`ActionHostState.showsTargets`).
///
/// The button of the action `id` has the key `Key('action-<id>')` and the
/// semantics identifier `action:<id>`. In a form ordered fields first
/// (`TabOrder.fieldsFirst`, `PageFrame.fieldsFirst`) the buttons come after the
/// fields: Enter and Tab go through the fields, and the actions have their own
/// keys.
///
/// In an [ActionFold] (the title bar of a page, a line of buttons in its body)
/// a destructive action is never a button: it is in «⋮», where red is at home.
/// In a phone window (`DsBreakpoint.isCompactWindow`) only the main buttons
/// ([AppAction.primary]) stay there. The other actions go into the screen's
/// single «⋮» (its own `ActionMoreButton()`, or else the one the first such
/// `ActionButtons` adds after its main buttons) as entries with the same
/// identifier `action:<id>`. A single action to fold for width stays a button,
/// since folding it saves none. The actions come from the [ActionHost], so an
/// action a module adds to a slot folds like the built-in ones. Elsewhere (a
/// tablet, the desktop, a dialog, a card) every button stays.
class ActionButtons extends StatefulWidget {
  const ActionButtons({super.key, this.only});

  /// The ids of the actions to show, when not all of them.
  final List<String>? only;

  @override
  State<ActionButtons> createState() => _ActionButtonsState();
}

class _ActionButtonsState extends State<ActionButtons> {
  /// The focus of each button: kept while its widget changes (available,
  /// busy, available again).
  final _nodes = <String, FocusNode>{};

  /// Holds focus for a button pressed from the keyboard while its action runs:
  /// a busy (disabled) button cannot keep it, and focus would fall back to
  /// whatever had it before.
  final _holder = FocusNode(debugLabel: 'action-buttons', skipTraversal: true);

  /// The action whose button gets the focus back when the action ends.
  String? _returnTo;

  FocusNode _nodeOf(String id) =>
      _nodes.putIfAbsent(id, () => FocusNode(debugLabel: 'action-$id'));

  /// The host whose actions these buttons draw ([ActionHostState.showsTargets]).
  ActionHostState? _host;

  /// The actions of the host folded into «⋮» when this was built
  /// ([ActionHostState.folded]); followed while folding.
  Set<String> _folded = const {};

  /// Whether these buttons draw the «⋮» of the folded actions, because the
  /// screen has not put one itself.
  bool _menuHere = false;
  bool _listening = false;

  void _listen(ActionHostState? host, bool on) {
    if (on == _listening) return;
    _listening = on;
    if (on) {
      host?.targetsChanged.addListener(_onTargets);
    } else {
      host?.targetsChanged.removeListener(_onTargets);
    }
  }

  /// Another `ActionButtons` or the screen's «⋮» appeared or disappeared, so
  /// what is folded may differ now.
  void _onTargets() {
    final host = _host;
    if (!mounted || host == null) return;
    final now = host.folded;
    if (now.length != _folded.length ||
        !now.containsAll(_folded) ||
        (now.isNotEmpty && !host.hasOwnMenu) != _menuHere) {
      setState(() {});
    }
  }

  @override
  void dispose() {
    _listen(_host, false);
    _host?.dropTargets(this);
    for (final node in _nodes.values) {
      node.dispose();
    }
    _holder.dispose();
    super.dispose();
  }

  void _press(ActionHostState host, String id) {
    if (_nodes[id]?.hasPrimaryFocus ?? false) {
      _returnTo = id;
      _holder.requestFocus();
    }
    unawaited(host.run(id));
  }

  /// When the action ends, its button takes the focus back unless the action or
  /// the user has moved it elsewhere (the first wrong field of a form).
  void _giveFocusBack(ActionHostState host) {
    final id = _returnTo;
    if (id == null || host.busy) return;
    _returnTo = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_holder.hasPrimaryFocus) return;
      // Focus goes to the button itself; if the action changed the screen and
      // its button is gone (a wizard's «Далі» became «Створити»), it goes to
      // the main button of the place, or to the first one that can take focus.
      final actions = ActionHost.of(context).actions;
      final only = widget.only;
      final shown = [
        for (final a in actions)
          if (only == null || only.contains(a.id)) a,
      ];
      final order = [
        id,
        for (final a in shown)
          if (a.primary) a.id,
        for (final a in shown) a.id,
      ];
      final onScreen = {for (final a in shown) a.id};
      for (final candidate in order) {
        if (!onScreen.contains(candidate)) continue;
        final node = _nodes[candidate];
        if (node != null && node.parent != null && node.canRequestFocus) {
          node.requestFocus();
          return;
        }
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final host = ActionHost.of(context);
    final only = widget.only;
    if (!identical(_host, host)) {
      _listen(_host, false);
      _host?.dropTargets(this);
    }
    _host = host;
    // An action in the menu of another action shown here is an entry of that
    // menu, never a separate button (AppAction.menu).
    final entries = _entriesOf(host, [
      for (final a in host.actions)
        if (only == null || only.contains(a.id)) a,
    ]);
    final shown = [
      for (final a in host.actions)
        if ((only == null || only.contains(a.id)) && !entries.contains(a.id)) a,
    ];
    final bar = ActionFold.of(context);
    final phone =
        bar && DsBreakpoint.isCompactWindow(MediaQuery.sizeOf(context));
    final asked = phone
        ? {
            for (final a in shown)
              if (!a.primary && !a.destructive) a.id,
          }
        : const <String>{};
    final always = bar
        ? {
            for (final a in shown)
              if (!a.primary && a.destructive) a.id,
          }
        : const <String>{};
    host.foldsTargets(this, asked, always: always);
    final fold = phone || always.isNotEmpty;
    _listen(host, fold);
    _folded = fold ? host.folded : const {};
    _menuHere = _folded.isNotEmpty && !host.hasOwnMenu;
    final drawn = [
      for (final a in shown)
        if (!_folded.contains(a.id)) a,
    ];
    host.showsTargets(this, {
      for (final a in drawn) a.id,
      // Menu entries of the drawn buttons; the entries of a folded button go to
      // «⋮» with it.
      ..._entriesOf(host, drawn),
    });
    _giveFocusBack(host);
    return TabOrder.afterFields(
      // A separate focus group: it comes after the fields of the place (the
      // order above), with the buttons inside in order, also in the footer of a
      // card, which orders its own buttons. A dialog opened by the running
      // action stops the spinner of its button
      // (`ActionHostState.waitsForDialog`).
      FocusTraversalGroup(
        child: ValueListenableBuilder<int>(
          valueListenable: DialogHost.openCount,
          builder: (context, _, _) => Focus(
            focusNode: _holder,
            skipTraversal: true,
            child: ActionBar(
              children: [
                for (final action in drawn)
                  action.menu.isEmpty
                      ? _button(host, action)
                      : _split(host, action),
                // The «⋮» of the folded actions, when the screen has not put
                // one itself: only the first one draws it
                // (ActionHostState.menu).
                if (_menuHere) const ActionMoreButton.folded(),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// The ids of the actions of [host] in the menus of [actions], except the
  /// actions themselves (the main entry of a split button is the button's own).
  static Set<String> _entriesOf(ActionHostState host, List<AppAction> actions) {
    final ids = {for (final a in host.actions) a.id};
    return {
      for (final a in actions)
        for (final id in a.menu)
          if (id != a.id && ids.contains(id)) id,
    };
  }

  /// Called when the menu of the split button of [main] closes with the choice
  /// [id]. After the action the focus comes back to the button, as after a
  /// press of a button ([_press]), if it was on the button or in its menu, not
  /// in a field where the mouse left it.
  void _choose(ActionHostState host, AppAction main, String id) {
    final focus = FocusManager.instance.primaryFocus;
    final arrow = _nodes['${main.id}$_menuSuffix'];
    final mine =
        focus == null ||
        (_nodes[main.id]?.hasFocus ?? false) ||
        (arrow?.hasFocus ?? false) ||
        focus.context?.findAncestorWidgetOfExactType<MenuItemButton>() !=
            null ||
        focus.context?.widget is MenuItemButton;
    if (mine) {
      _returnTo = main.id;
      _holder.requestFocus();
    }
    unawaited(host.run(id));
  }

  static const _menuSuffix = '-menu';

  /// The button of an action with a [AppAction.menu]: a [SplitButton], filled
  /// for the main action of the place, whose main part runs the action and
  /// whose arrow opens the menu of the others («Провести ▾», «Записати і
  /// закрити ▾»). The label is [AppAction.buttonLabel] or the label, without
  /// the key, which the tooltip shows. The entries show their keys at the right
  /// (none in touch mode), and an unavailable one shows its reason; the main
  /// entry, when the menu names the action itself, is in bold. The main part
  /// has the key `action-<id>` and `action:<id>`, the arrow `action-<id>-menu`
  /// and `action:<id>-menu`, an entry `action-<entry>` and `action:<entry>`,
  /// and the main entry `action-<id>-entry`. While the action or one of its
  /// menu runs, the main part spins.
  Widget _split(ActionHostState host, AppAction action) {
    final byId = {for (final a in host.actions) a.id: a};
    final entries = [for (final id in action.menu) ?byId[id]];
    final touch = InputModeScope.of(context) == InputMode.touch;
    final scheme = Theme.of(context).colorScheme;
    final keyStyle = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: scheme.onSurfaceVariant);
    final busy =
        !host.waitsForDialog &&
        (host.busyId == action.id || entries.any((e) => e.id == host.busyId));
    Widget entry(AppAction a) {
      final main = a.id == action.id;
      final enabled = a.enabled && !host.busy;
      final key = a.shortcut;
      final destructive = a.destructive && enabled;
      final hint = a.hint;
      Widget label = Text(
        a.label,
        style: TextStyle(
          fontWeight: main ? DsFontWeight.strong : null,
          color: destructive ? scheme.error : null,
        ),
      );
      if (enabled && hint != null && hint.isNotEmpty) {
        label = Tooltip(message: hint, child: label);
      }
      return withSemanticsId(
        main ? null : 'action:${a.id}',
        MenuItemButton(
          key: Key(main ? 'action-${a.id}-entry' : 'action-${a.id}'),
          leadingIcon: a.icon == null ? null : Icon(a.icon),
          trailingIcon: touch || key == null
              ? null
              : Text(AppCommands.hint(key), style: keyStyle),
          onPressed: enabled ? () => _choose(host, action, a.id) : null,
          child: menuEntryLabel(
            label,
            reason: enabled ? null : a.disabledReason,
            touch: touch,
            reasonStyle: keyStyle,
          ),
        ),
      );
    }

    final enabled = action.enabled && !host.busy;
    final tip = _tooltip(
      action,
      namesLabel: (action.buttonLabel ?? action.label) != action.label,
    );
    return SplitButton(
      filled: action.filled,
      mainKey: Key('action-${action.id}'),
      menuKey: Key('action-${action.id}$_menuSuffix'),
      mainSemanticsId: 'action:${action.id}',
      menuSemanticsId: 'action:${action.id}$_menuSuffix',
      focusNode: _nodeOf(action.id),
      menuFocusNode: _nodeOf('${action.id}$_menuSuffix'),
      icon: action.icon,
      label: Text(action.buttonLabel ?? action.label),
      busy: busy,
      tooltip: tip == null || tip.isEmpty ? null : tip,
      // What else the menu offers; the keys are in the menu itself.
      menuTooltip:
          'Ще: ${[for (final e in entries)
            if (e.id != action.id) e.label].join(', ')}',
      onPressed: enabled ? () => _press(host, action.id) : null,
      menuEnabled: !host.busy && entries.any((e) => e.enabled),
      menuChildren: [for (final a in entries) entry(a)],
    );
  }

  Widget _button(ActionHostState host, AppAction action) {
    final key = Key('action-${action.id}');
    final label = Text(action.label);
    final icon = action.icon;
    final node = _nodeOf(action.id);
    final VoidCallback? onPressed = action.enabled && !host.busy
        ? () => _press(host, action.id)
        : null;
    Widget button;
    if (host.busyId == action.id && !host.waitsForDialog) {
      button = BusyButton(
        key: key,
        busy: true,
        onPressed: onPressed,
        // Never drawn: a busy button shows its spinner in place of the
        // icon.
        icon: icon ?? DsIcons.hourglass,
        label: label,
        kind: action.filled ? DsButtonKind.filled : DsButtonKind.outlined,
        focusNode: node,
      );
    } else if (action.destructive) {
      button = action.primary
          ? DangerButton(
              key: key,
              onPressed: onPressed,
              label: label,
              icon: icon,
              focusNode: node,
            )
          : DangerButton.outlined(
              key: key,
              onPressed: onPressed,
              label: label,
              icon: icon,
              focusNode: node,
            );
    } else if (action.filled) {
      button = icon == null
          ? FilledButton(
              key: key,
              onPressed: onPressed,
              focusNode: node,
              child: label,
            )
          : FilledButton.icon(
              key: key,
              onPressed: onPressed,
              focusNode: node,
              icon: Icon(icon),
              label: label,
            );
    } else {
      button = icon == null
          ? OutlinedButton(
              key: key,
              onPressed: onPressed,
              focusNode: node,
              child: label,
            )
          : OutlinedButton.icon(
              key: key,
              onPressed: onPressed,
              focusNode: node,
              icon: Icon(icon),
              label: label,
            );
    }
    final tip = _tooltip(action);
    if (tip != null && tip.isNotEmpty) {
      button = Tooltip(message: tip, child: button);
    }
    return Semantics(identifier: 'action:${action.id}', child: button);
  }

  /// The tooltip of the button of [action]. An unavailable action shows the
  /// reason. Otherwise it shows the hint and the key: a button names what it
  /// does and its tooltip says which key does the same («Записати (Ctrl+S)»).
  /// A button that shows a shorter label ([namesLabel]: «Провести і закрити
  /// (Ctrl+Enter)» of «Провести ▾») names the whole one there. A hint that
  /// names the key already says everything: «Записати зміни документа
  /// (Ctrl+S)», not «Записати (Ctrl+S). Записати зміни документа (Ctrl+S)», so
  /// that a tooltip says a thing only once.
  String? _tooltip(AppAction action, {bool namesLabel = false}) {
    if (!action.enabled) return action.disabledReason;
    final hint = action.hint;
    final withKey = AppCommands.labelOf(context, action);
    // In touch mode no key is shown, so there is nothing to add to the label.
    final keyTip = withKey == action.label && !namesLabel ? null : withKey;
    final keys = keyTip?.substring(action.label.length).trim();
    final hintHasKey =
        keys != null && keys.isNotEmpty && (hint?.contains(keys) ?? false);
    return keyTip == null || hintHasKey
        ? hint
        : hint == null || hint.isEmpty
        ? keyTip
        : '$keyTip. $hint';
  }
}

/// A place that keeps one line of buttons in a phone window: the title bar of a
/// page (`PageFrame` puts its actions in one) and any line of buttons in the
/// body of a page that wants the same, such as the buttons under the list of
/// databases on the login screen (`bases_manager.dart`). An [ActionButtons]
/// inside it leaves its actions that are not main buttons to «⋮» there (the
/// screen's own `ActionMoreButton()`, or the one the first such `ActionButtons`
/// adds). Elsewhere (the footer of a card, a dialog, a form) every button
/// stays.
class ActionFold extends InheritedWidget {
  const ActionFold({super.key, required super.child});

  /// Whether [context] is inside an [ActionFold].
  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ActionFold>() != null;

  @override
  bool updateShouldNotify(ActionFold oldWidget) => false;
}
