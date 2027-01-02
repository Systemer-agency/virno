import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../app_dialog/app_dialog.dart';
import '../../ds/ds.dart';
import '../../typed_ahead.dart' show TypedWhileLoading;
import '../app_action.dart';
import '../app_commands.dart';
import '../run_action.dart';

/// Holds the actions of a screen: their keys (over [child]) and the busy state
/// (while one action runs, no other starts, by a key or a button).
///
/// The key named on a button acts from any focus of its host: the table, a
/// button, a text field. A key a text field types or edits with (Del,
/// Backspace, Enter, Space, the arrows, Home / End, a letter) does not fire
/// while the focus is in one (an `EditableText`): there Del deletes a character
/// instead of marking a row for deletion. Ins and the function keys F1…F12
/// (with Shift too) do fire, since a text field takes neither. So «Створити
/// (Ins)» acts from the date or the search over a list as from its table, and
/// «Пояснення (F8)» of «Реєстр ПН» from its «Дата в ЄРПН». A field that takes
/// such a key itself (F4 of a reference field, Ins of the list under it,
/// Shift+F1 of an explained number) is deeper than the host and handles it
/// first. Keys with Ctrl / Alt work everywhere. The key of an unavailable
/// action does nothing and is not consumed, so the widgets above get it.
///
/// Two actions of one host never share a key (`AppCommands.conflicts`): one of
/// them would never run by it. A debug build stops on such a host.
///
/// A screen whose actions follow the answers of the server (a form: what can be
/// done with the document is `availableActions` of its last answer) gives
/// [pending]. The key of an action unavailable **now**, pressed while such an
/// answer is on its way, waits for it and acts according to the refreshed
/// actions, so it is neither lost nor rejected with the reason from before the
/// edit.
class ActionHost extends StatefulWidget {
  const ActionHost({
    super.key,
    required this.actions,
    required this.child,
    this.pending,
  });

  /// The actions of the screen, built in `build` from the current state.
  final List<AppAction> actions;
  final Widget child;

  /// The refresh in flight of the state the [actions] are built from
  /// (`doc.recalculate` after an edit), or `null` if there is none.
  final Future<void>? Function()? pending;

  /// The nearest host; the caller rebuilds when its actions or its busy
  /// state change.
  static ActionHostState of(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<_ActionScope>();
    assert(scope != null, 'no ActionHost above $context');
    return scope!.state;
  }

  /// The nearest host above [context], or `null`. It is read in a handler (no
  /// dependency): a field moving on with Enter asks whether the answer to its
  /// edit is on its way ([ActionHostState.pending]).
  static ActionHostState? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<_ActionScope>()?.state;

  /// Whether a host above [context] has an action with the key of [event]
  /// (enabled or not). If so, the screen has given that key its own meaning,
  /// and a widget under it with a default for the same key (Ctrl+C of a table,
  /// `core/ui/table_selection/`) leaves the key to the screen: «Опис API»
  /// copies the name of a method with Ctrl+C, not the cell.
  static bool takesKey(BuildContext context, KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    var taken = false;
    context.visitAncestorElements((element) {
      final scope = element.widget;
      if (scope is _ActionScope &&
          scope.actions.any(
            (a) =>
                a.shortcut != null &&
                ActionHostState._accepts(a.shortcut!, event, keyboard),
          )) {
        taken = true;
        return false;
      }
      return true;
    });
    return taken;
  }

  @override
  State<ActionHost> createState() => ActionHostState();
}

class ActionHostState extends State<ActionHost> {
  String? _busyId;

  /// The id of the action running now.
  String? get busyId => _busyId;

  /// Whether an action is running.
  bool get busy => _busyId != null;

  /// The action waiting for the answer to the last edit before it runs
  /// ([run]): a second press meanwhile does not run it twice.
  String? _waiting;

  /// The refresh in flight of the screen's state ([ActionHost.pending]:
  /// `doc.recalculate` after an edit of a document form), or `null` if there is
  /// none. The Enter of a field waits for it before moving on (`enterNext`).
  Future<void>? get pending => widget.pending?.call();

  /// Dialogs open when the running action started its work.
  int _dialogsAtStart = 0;

  /// Whether the running action is waiting for a dialog it opened itself (a
  /// form of a new element, a question): its button stays disabled but does not
  /// spin behind the dialog.
  bool get waitsForDialog =>
      busy && DialogHost.openCount.value > _dialogsAtStart;

  /// The actions of the host, in their order.
  List<AppAction> get actions => _now ?? widget.actions;

  /// The current actions, for when the state they are built from changed before
  /// the next build.
  List<AppAction>? _now;

  // ---- visible targets ---------------------------------------------------

  /// Which widgets draw which actions (`ActionButtons`, an `ActionTarget`
  /// around a screen's own button, an `ActionMoreButton` «⋮»), keyed by the
  /// state that draws them.
  final _targets = <Object, Set<String>>{};

  /// The actions that a place keeping one line of buttons on a phone
  /// (`ActionFold`) leaves to «⋮», keyed by the `ActionButtons` that would
  /// otherwise draw them.
  final _folds = <Object, Set<String>>{};

  /// The actions each owner leaves to «⋮» even if they are the only one.
  final _always = <Object, Set<String>>{};

  /// The «⋮» menus of this host, in the order they appeared: `true` is one the
  /// screen put itself (`ActionMoreButton()`), `false` one that an
  /// `ActionButtons` adds for what it folds.
  final _menus = <Object, bool>{};

  /// Ticks after a frame in which what draws which actions changed: the
  /// buttons and the menus that follow one another listen to it.
  final _layout = ValueNotifier<int>(0);
  bool _layoutScheduled = false;

  /// Changes when what draws which actions has changed (after the frame
  /// of the change): a button that folds, a «⋮» rebuild then.
  Listenable get targetsChanged => _layout;

  void _changed() {
    if (_layoutScheduled) return;
    _layoutScheduled = true;
    final binding = WidgetsBinding.instance;
    binding.addPostFrameCallback((_) {
      _layoutScheduled = false;
      if (mounted) _layout.value++;
    });
    binding.ensureVisualUpdate();
  }

  static bool _same(Set<String>? a, Set<String> b) =>
      a != null && a.length == b.length && a.containsAll(b);

  /// [owner] now draws the actions [ids] (a button or a menu entry for each).
  /// Called from `build`, so it changes no state that is drawn; a change is
  /// reported to [targetsChanged] after the frame.
  void showsTargets(Object owner, Set<String> ids) {
    if (_same(_targets[owner], ids)) return;
    _targets[owner] = ids;
    _changed();
  }

  /// [owner] (an `ActionButtons` in an `ActionFold`) leaves the actions [ids]
  /// to «⋮» to save width, and [always] whatever the width; empty sets mean it
  /// folds nothing.
  void foldsTargets(
    Object owner,
    Set<String> ids, {
    Set<String> always = const {},
  }) {
    final had = _folds[owner];
    final fixed = _always[owner];
    if (ids.isEmpty && always.isEmpty) {
      if (had == null && fixed == null) return;
      _folds.remove(owner);
      _always.remove(owner);
      _changed();
      return;
    }
    if (_same(had, ids) && _same(fixed, always)) return;
    _folds[owner] = ids;
    _always[owner] = always;
    _changed();
  }

  /// [owner] is a «⋮» of this host: with [own] the screen put it itself,
  /// otherwise an `ActionButtons` adds it for what it folds.
  void showsMenu(Object owner, {required bool own}) {
    if (_menus[owner] == own) return;
    _menus[owner] = own;
    _changed();
  }

  /// [owner] is gone.
  void dropTargets(Object owner) {
    final had = _targets.remove(owner) != null;
    final folded = _folds.remove(owner) != null;
    _always.remove(owner);
    final menu = _menus.remove(owner) != null;
    if (had || folded || menu) _changed();
  }

  /// The actions that no button or menu entry draws, not counting what [except]
  /// draws, in their order: what an `ActionMoreButton` shows. With a key
  /// ([AppAction.shortcut]) and no «⋮» on the screen, such a command can be
  /// reached only from the keyboard
  /// (test/architecture/action_targets_test.dart).
  List<AppAction> withoutTarget({Object? except}) {
    final drawn = <String>{
      for (final e in _targets.entries)
        if (!identical(e.key, except)) ...e.value,
    };
    return [
      for (final a in actions)
        if (!drawn.contains(a.id)) a,
    ];
  }

  /// The «⋮» that draws the menu of this host: the first one the screen put
  /// itself, else the first one an `ActionButtons` added; `null` if there is
  /// none. The others draw nothing, so the screen has one menu of actions.
  Object? get menu {
    Object? added;
    for (final MapEntry(key: owner, value: own) in _menus.entries) {
      if (own) return owner;
      added ??= owner;
    }
    return added;
  }

  /// Whether the screen put its own «⋮» (`ActionMoreButton()`), where the
  /// folded actions go.
  bool get hasOwnMenu => _menus.values.any((own) => own);

  /// The actions the buttons of an `ActionFold` leave to «⋮». Those folded to
  /// save width (a phone) stay buttons if there would be only one: a single
  /// action in a menu saves none. Those folded always (a destructive action of
  /// a bar) are in the menu even alone.
  Set<String> get folded {
    final asked = <String>{for (final ids in _folds.values) ...ids};
    final always = <String>{for (final ids in _always.values) ...ids};
    if (always.isEmpty && asked.length < 2) return const {};
    return {...asked, ...always};
  }

  /// Call this when the state the actions are built from has changed (the
  /// cursor of a list moved) and the screen will rebuild them with the next
  /// frame: the keys and [run] see [actions] at once, so Del in the same frame
  /// as ↓ marks the row under the cursor, not the one above.
  void update(List<AppAction> actions) => _now = actions;

  @override
  void dispose() {
    _layout.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(ActionHost oldWidget) {
    super.didUpdateWidget(oldWidget);
    _now = null;
  }

  /// Runs the action [id] ([runAction]) unless another one is running or it
  /// is unavailable: the double click of a row, a button.
  Future<void> run(String id) async {
    if (_started || _waiting != null) return;
    // The answer to the last edit is on its way (`doc.recalculate`: it applies
    // the links between choices, which clears the contract of a buyer changed
    // just now, and says what can be done with the document). The action acts
    // on the document of that answer, not on the state before it, both from its
    // key (Ctrl+S, Ctrl+Enter, Alt+Enter) and from its button. Otherwise,
    // changing the buyer and pressing Ctrl+S at once would keep the previous
    // buyer's contract.
    if (widget.pending?.call() case final refresh?) {
      _waiting = id;
      try {
        await _afterRefresh(refresh, id, waited: true);
      } finally {
        _waiting = null;
      }
      return;
    }
    AppAction? action;
    for (final a in actions) {
      if (a.id == id) action = a;
    }
    if (action == null || !action.enabled) return;
    final a = action;
    _started = true;
    // Input typed immediately waits for the dialog the action may open after an
    // answer of the server.
    final done = Completer<void>();
    TypedWhileLoading.openingWhile(done.future);
    try {
      // The host is busy while the work runs; the question before it is a
      // separate modal dialog.
      await runAction(
        context,
        AppAction(
          id: a.id,
          label: a.label,
          icon: a.icon,
          shortcut: a.shortcut,
          enabled: a.enabled,
          disabledReason: a.disabledReason,
          hint: a.hint,
          primary: a.primary,
          quiet: a.quiet,
          destructive: a.destructive,
          confirm: a.confirm,
          menu: a.menu,
          buttonLabel: a.buttonLabel,
          run: () async {
            if (mounted) {
              setState(() {
                _busyId = a.id;
                _dialogsAtStart = DialogHost.openCount.value;
              });
            }
            return a.run();
          },
        ),
      );
    } finally {
      done.complete();
      _started = false;
      if (mounted && _busyId != null) setState(() => _busyId = null);
    }
  }

  /// An action is between its start and its end (its question included).
  bool _started = false;

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    for (final action in actions) {
      final key = action.shortcut;
      if (key == null || !_accepts(key, event, keyboard)) continue;
      if (_isPlain(key) && !_actsFromField(key) && _focusInTextField()) {
        return KeyEventResult.ignored;
      }
      // A plain Enter on a button reached by Tab presses that button, not the
      // action of the screen; otherwise, after Tab to «Скинути…» of the
      // databases, Enter would log in instead.
      if (_isPlainEnter(key) && _focusOnButton()) {
        return KeyEventResult.ignored;
      }
      if (!action.enabled) {
        // What decides whether the action can run is on its way: the key
        // waits for it (Alt+F right after Enter in «За
        // місяць» was refused with «Заповніть поля: За місяць»).
        if (widget.pending?.call() case final refresh?) {
          if (event is KeyDownEvent && !_started) {
            unawaited(_afterRefresh(refresh, action.id));
          }
          return KeyEventResult.handled;
        }
        // The key of an unavailable action says why, as the tooltip of its
        // button does; without a reason the key is passed on.
        final reason = action.disabledReason;
        if (reason == null || reason.isEmpty) continue;
        if (event is KeyDownEvent && !_started) {
          showSnack(context, reason, tone: StatusTone.warning, replace: true);
        }
        return KeyEventResult.handled;
      }
      // A held key does not repeat the action; another action runs.
      if (event is KeyRepeatEvent || _started) return KeyEventResult.handled;
      unawaited(run(action.id));
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  /// The key of the action [id] was pressed while [refresh] (the state its
  /// availability follows) was on its way. Once it arrives and the screen has
  /// rebuilt its actions, the action runs or says why it cannot.
  Future<void> _afterRefresh(
    Future<void> refresh,
    String id, {
    bool waited = false,
  }) async {
    try {
      await refresh;
    } on Object {
      // The screen shows the error of its refresh itself.
    }
    if (!mounted) return;
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted) return;
    final action = actions.where((a) => a.id == id).firstOrNull;
    if (action == null) return;
    if (action.enabled) {
      if (waited) _waiting = null;
      await run(id);
      return;
    }
    final reason = action.disabledReason;
    if (reason != null && reason.isNotEmpty) {
      showSnack(context, reason, tone: StatusTone.warning, replace: true);
    }
  }

  /// [key] accepts [event]; the Enter of the numeric keypad is Enter too.
  static bool _accepts(
    SingleActivator key,
    KeyEvent event,
    HardwareKeyboard keyboard,
  ) {
    if (key.accepts(event, keyboard)) return true;
    if (key.trigger != LogicalKeyboardKey.enter) return false;
    return SingleActivator(
      LogicalKeyboardKey.numpadEnter,
      control: key.control,
      alt: key.alt,
      shift: key.shift,
      meta: key.meta,
    ).accepts(event, keyboard);
  }

  /// A list key (Ins, F2, F9, Del, Shift+…): no Ctrl, Alt or Meta.
  static bool _isPlain(SingleActivator key) =>
      !key.control && !key.alt && !key.meta;

  /// Ins and the function keys: no text field types or edits with them, so
  /// they act from a field too.
  static bool _actsFromField(SingleActivator key) =>
      (key.trigger == LogicalKeyboardKey.insert && !key.shift) ||
      AppCommands.isFunctionKey(key.trigger);

  static bool _isPlainEnter(SingleActivator key) =>
      key.trigger == LogicalKeyboardKey.enter &&
      !key.control &&
      !key.alt &&
      !key.meta &&
      !key.shift;

  /// Whether the focus is on a button inside this host (its own Enter presses
  /// it).
  bool _focusOnButton() {
    final focused = FocusManager.instance.primaryFocus?.context;
    if (focused == null || !mounted) return false;
    final host = context;
    var button = false;
    focused.visitAncestorElements((e) {
      if (identical(e, host)) return false;
      final w = e.widget;
      // Buttons only: a row of a list may be an InkWell, its Enter is the
      // action of the screen («Відкрити (Enter)»).
      if (w is ButtonStyleButton || w is IconButton) {
        button = true;
        return false;
      }
      return true;
    });
    return button;
  }

  static bool _focusInTextField() {
    final focused = FocusManager.instance.primaryFocus?.context;
    if (focused == null) return false;
    return focused.widget is EditableText ||
        focused.findAncestorWidgetOfExactType<EditableText>() != null;
  }

  @override
  Widget build(BuildContext context) {
    assert(() {
      final clash = AppCommands.conflicts(widget.actions);
      if (clash.isNotEmpty) {
        throw FlutterError(
          'ActionHost: actions share a key — ${clash.join('; ')}. One of '
          'them would never run by it (AppCommands.conflicts).',
        );
      }
      return true;
    }());
    return _build(context);
  }

  Widget _build(BuildContext context) => _ActionScope(
    state: this,
    actions: widget.actions,
    busyId: _busyId,
    child: Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: _onKey,
      child: widget.child,
    ),
  );
}

class _ActionScope extends InheritedWidget {
  const _ActionScope({
    required this.state,
    required this.actions,
    required this.busyId,
    required super.child,
  });

  final ActionHostState state;
  final List<AppAction> actions;
  final String? busyId;

  @override
  bool updateShouldNotify(_ActionScope old) =>
      busyId != old.busyId || !identical(actions, old.actions);
}

/// A text that names a key of the host around [context] («Спершу запишіть
/// документ (Ctrl+S)» in a part of a form, the tooltip of a button whose key
/// the page binds), written as [AppCommands.withKey] does. The key belongs to
/// the host, so the text must be under it (a key named on the screen acts
/// there): a debug build stops when no `ActionHost` action and no
/// `CallbackShortcuts` binding above [context] takes [key]. For a key the file
/// binds itself, use [AppCommands.withKey]
/// (test/architecture/key_labels_bound_test.dart).
String withHostKey(BuildContext context, String label, SingleActivator key) {
  assert(() {
    if (_takenAbove(context, key)) return true;
    // A text that only names the key (a strip over a form, a button beside the
    // grid that takes it): a host anywhere on its page binds it; the host is
    // looked up after the frame, when the page is built.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!context.mounted || _takenOnPage(context, key)) return;
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: FlutterError(
            'withHostKey: «$label» names ${AppCommands.hint(key)}, but no '
            'ActionHost action and no CallbackShortcuts of its page takes the '
            'key.',
          ),
          library: 'action_host',
        ),
      );
    });
    return true;
  }());
  return AppCommands.withKey(context, label, key);
}

bool _binds(Widget w, SingleActivator key) {
  bool same(ShortcutActivator a) =>
      a is SingleActivator &&
      a.trigger == key.trigger &&
      a.control == key.control &&
      a.alt == key.alt &&
      a.shift == key.shift &&
      a.meta == key.meta;
  return (w is _ActionScope &&
          w.actions.any((a) => a.shortcut != null && same(a.shortcut!))) ||
      (w is CallbackShortcuts && w.bindings.keys.any(same));
}

/// Whether an `ActionHost` action or a `CallbackShortcuts` binding above
/// [context] takes [key] (the same trigger and modifiers).
bool _takenAbove(BuildContext context, SingleActivator key) {
  var taken = false;
  context.visitAncestorElements((element) {
    taken = _binds(element.widget, key);
    return !taken;
  });
  return taken;
}

/// Whether a host anywhere on the page of [context] (among the pages of its
/// navigator) takes [key]. Not to be called while the tree builds.
bool _takenOnPage(BuildContext context, SingleActivator key) {
  Element? top;
  context.visitAncestorElements((element) {
    if (element.widget is Navigator) return false;
    top = element;
    return true;
  });
  var taken = false;
  void visit(Element e) {
    if (taken) return;
    if (_binds(e.widget, key)) {
      taken = true;
      return;
    }
    e.visitChildElements(visit);
  }

  top?.visitChildElements(visit);
  return taken;
}
