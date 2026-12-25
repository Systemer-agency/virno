import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../../diagnostics/ui_events.dart';
import '../../ds/ds.dart';
import '../../input_mode/input_mode.dart';
import '../../page_frame/compact_window.dart';
import '../../typed_ahead.dart' show TypedWhileLoading;
import '../action_host/action_host.dart';
import '../back_menu_anchor/back_menu_anchor.dart';
import '../app_action.dart';
import '../app_commands.dart';

/// The menu of the actions of [host] at [position] (global): the menu of a row
/// (right mouse button, long press) and of «⋮» ([ActionMoreButton]). [only]
/// lists the ids to show, in the order of the host; without it, every action of
/// the host. [extra] holds the screen's own entries after the actions
/// ([ActionMenuEntry]: «Ввести на підставі», the help, the entries a module
/// adds).
///
/// An entry is the label of the action with its key, as on its button
/// (`AppCommands.labelOf`: no key in touch mode), red for a destructive one. An
/// unavailable action is a disabled entry with its reason under the label,
/// since touch has no tooltip to read it from. The chosen action runs through
/// the host ([ActionHostState.run]: its question, its busy state). The keyboard
/// moves through the entries ([ArrowMenu]).
///
/// The entry of the action `id` has the semantics identifier `<idPrefix><id>`:
/// `action:<id>` in «⋮», where the entry is the action's only target on the
/// screen; `action:row-menu.<id>` in the menu of a row, which may appear beside
/// the button of the same action. An entry of [extra] has `Key(id)` and
/// `action:<id>`.
Future<void> showActionMenu(
  BuildContext context, {
  required ActionHostState host,
  required Offset position,
  Iterable<String>? only,
  String idPrefix = 'action:row-menu.',
  List<ActionMenuEntry> extra = const [],
}) async {
  final ids = only?.toSet();
  final actions = [
    for (final a in host.actions)
      if (ids == null || ids.contains(a.id)) a,
  ];
  if (actions.isEmpty && extra.isEmpty) return;
  final overlay = Overlay.of(context).context.findRenderObject() as RenderBox?;
  if (overlay == null) return;
  final at = overlay.globalToLocal(position);
  final icons =
      actions.any((a) => a.icon != null) || extra.any((e) => e.icon != null);
  final chosen = await showMenu<String>(
    context: context,
    position: RelativeRect.fromRect(at & Size.zero, Offset.zero & overlay.size),
    items: [
      ArrowMenu<String>(
        key: actionMenuKey,
        entries: [
          for (final a in actions)
            _ActionEntry(
              action: a,
              enabled: a.enabled && !host.busy,
              semanticsId: '$idPrefix${a.id}',
              icons: icons,
            ),
          ..._extraEntries(extra, icons: icons, after: actions.isNotEmpty),
        ],
      ),
    ],
  );
  if (chosen == null || !host.mounted) return;
  if (_extraOf(chosen, extra) case final entry?) {
    if (!context.mounted) return;
    return _choose(context, entry, position);
  }
  await host.run(chosen);
}

/// A menu of [entries] only at [position] (global), with no action host behind
/// it: the menu of a text, opened by a right click or long press on the title
/// of a page (`PageFrame`). The entries are like those of [showActionMenu]'s
/// `extra` (`Key(id)` and `action:<id>`); a chosen one acts or opens its own
/// menu in the same place.
Future<void> showEntryMenu(
  BuildContext context, {
  required Offset position,
  required List<ActionMenuEntry> entries,
}) async {
  if (entries.isEmpty) return;
  final overlay = Overlay.of(context).context.findRenderObject() as RenderBox?;
  if (overlay == null) return;
  final at = overlay.globalToLocal(position);
  final chosen = await showMenu<String>(
    context: context,
    position: RelativeRect.fromRect(at & Size.zero, Offset.zero & overlay.size),
    items: [
      ArrowMenu<String>(
        key: actionMenuKey,
        entries: _extraEntries(
          entries,
          icons: entries.any((e) => e.icon != null),
          after: false,
        ),
      ),
    ],
  );
  if (chosen == null || !context.mounted) return;
  if (_extraOf(chosen, entries) case final entry?) {
    return _choose(context, entry, position);
  }
}

/// An entry of «⋮» that is not an action of the host: «Ввести на підставі», the
/// help, a tab of a panel, an entry a module adds to a slot
/// (`DocumentExtension.menu`). With [onPressed] `null` it is shown but
/// unavailable, with [disabledReason] under the label. [children] is a submenu
/// that opens when the entry is chosen (the kinds of «Ввести на підставі»).
/// [dividerBefore] draws a line above it. [hint] is the tooltip of an entry
/// that can be chosen, read by hovering with the mouse (why a kind of «Ввести
/// на підставі» cannot be entered; choosing it says that too). [shortcut] is
/// the key that does the same. The menu adds it after the label when it draws
/// the entry, the way an action names its own («Довідка про документ (F1)»): a
/// menu opened by the first touch after mouse use is drawn before the window
/// switches to finger input, so a label that already held the key would keep
/// it. [keys] are the same for several keys, for mouse users (a finger does not
/// see them): a smaller line under the label, in the colour of a reason, so
/// that a long label with its keys does not wrap in the middle of its brackets
/// in a popup at most 280 px wide («Копіювати таблицю» with «Ctrl+A,
/// Ctrl+Shift+C» under it). In a cascade, which has no such limit, the keys
/// follow the label, as in «Зберегти PDF». The entry has `Key(id)` and the
/// semantics identifier `action:<id>`, like the entries of the menus of forms.
class ActionMenuEntry {
  const ActionMenuEntry({
    required this.id,
    required this.label,
    this.icon,
    this.onPressed,
    this.disabledReason,
    this.hint,
    this.shortcut,
    this.keys,
    this.children = const [],
    this.dividerBefore = false,
  });

  final String id;
  final String label;
  final IconData? icon;
  final VoidCallback? onPressed;
  final String? disabledReason;
  final String? hint;
  final SingleActivator? shortcut;
  final String? keys;
  final List<ActionMenuEntry> children;
  final bool dividerBefore;

  /// Whether it can be chosen: it acts, or it opens its own menu.
  bool get enabled => onPressed != null || children.isNotEmpty;
}

/// The value of the chosen entry [e] of the extra entries: no id of an
/// action starts with it.
String _extraValue(ActionMenuEntry e) => '\u0000${e.id}';

ActionMenuEntry? _extraOf(String value, List<ActionMenuEntry> extra) {
  for (final e in extra) {
    if (_extraValue(e) == value) return e;
  }
  return null;
}

List<PopupMenuEntry<String>> _extraEntries(
  List<ActionMenuEntry> extra, {
  required bool icons,
  required bool after,
}) => [
  for (final (i, e) in extra.indexed) ...[
    if (e.dividerBefore && (after || i > 0)) const PopupMenuDivider(),
    _ExtraEntry(entry: e, icons: icons),
  ],
];

/// Runs the chosen [entry], or opens its own menu where the first one was.
Future<void> _choose(
  BuildContext context,
  ActionMenuEntry entry,
  Offset position,
) async {
  if (entry.children.isEmpty) {
    final run = entry.onPressed;
    if (run == null) return;
    // The entry may open a dialog a moment later («Змінити номер» saves first),
    // so input typed immediately waits a few frames for it, as after a key that
    // may open a page («Набір одразу після відкриття діалогу»).
    TypedWhileLoading.opening();
    UiEvents.instance.command('menu:${entry.id}');
    run();
    return;
  }
  final overlay = Overlay.of(context).context.findRenderObject() as RenderBox?;
  if (overlay == null) return;
  final at = overlay.globalToLocal(position);
  final children = entry.children;
  final chosen = await showMenu<String>(
    context: context,
    position: RelativeRect.fromRect(at & Size.zero, Offset.zero & overlay.size),
    items: [
      ArrowMenu<String>(
        key: Key('${entry.id}-menu'),
        entries: _extraEntries(
          children,
          icons: children.any((e) => e.icon != null),
          after: false,
        ),
      ),
    ],
  );
  if (chosen == null || !context.mounted) return;
  if (_extraOf(chosen, children) case final next?) {
    return _choose(context, next, position);
  }
}

/// The key of an open menu of actions ([showActionMenu]); its entry of the
/// action `id` has the key `action-menu-<id>`.
const actionMenuKey = Key('action-menu');

/// One action in a menu of actions.
class _ActionEntry extends PopupMenuEntry<String> {
  const _ActionEntry({
    required this.action,
    required this.enabled,
    required this.semanticsId,
    this.icons = false,
  });

  final AppAction action;
  final bool enabled;
  final String semanticsId;

  /// The menu has icons, so the entry keeps their column (its own icon or a
  /// blank).
  final bool icons;

  String? get _reason => enabled ? null : action.disabledReason;

  /// As dense as the other menus of the grids (the sort menu): the sizes stay
  /// those of the desktop, and a reason adds its two lines.
  @override
  double get height => _reason == null || _reason!.isEmpty
      ? DsSize.control + DsSpace.xs
      : DsSize.control + DsSpace.xs + 2 * DsLineHeight.body;

  @override
  bool represents(String? value) => value == action.id;

  @override
  State<_ActionEntry> createState() => _ActionEntryState();
}

class _ActionEntryState extends State<_ActionEntry> {
  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final text = Theme.of(context).textTheme;
    final reason = widget._reason;
    final destructive = widget.action.destructive && widget.enabled;
    return withSemanticsId(
      widget.semanticsId,
      PopupMenuItem<String>(
        key: Key('action-menu-${widget.action.id}'),
        value: widget.action.id,
        enabled: widget.enabled,
        height: widget.height,
        child: _EntryBody(
          icon: widget.action.icon,
          icons: widget.icons,
          label: Text(
            AppCommands.labelOf(context, widget.action),
            style: destructive ? TextStyle(color: scheme.error) : null,
          ),
          reason: reason,
          reasonStyle: text.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
        ),
      ),
    );
  }
}

/// A screen's own entry of «⋮» ([ActionMenuEntry]).
class _ExtraEntry extends PopupMenuEntry<String> {
  const _ExtraEntry({required this.entry, required this.icons});

  final ActionMenuEntry entry;
  final bool icons;

  String? get _reason => entry.enabled ? null : entry.disabledReason;

  bool get _keys => entry.keys?.isNotEmpty ?? false;

  @override
  double get height =>
      DsSize.control +
      DsSpace.xs +
      (_reason == null || _reason!.isEmpty ? 0 : 2 * DsLineHeight.body) +
      (_keys ? DsLineHeight.body : 0);

  @override
  bool represents(String? value) => value == _extraValue(entry);

  @override
  State<_ExtraEntry> createState() => _ExtraEntryState();
}

class _ExtraEntryState extends State<_ExtraEntry> {
  @override
  Widget build(BuildContext context) {
    final e = widget.entry;
    final scheme = Theme.of(context).colorScheme;
    return withSemanticsId(
      'action:${e.id}',
      PopupMenuItem<String>(
        key: Key(e.id),
        value: _extraValue(e),
        enabled: e.enabled,
        height: widget.height,
        child: _EntryBody(
          icon: e.icon,
          icons: widget.icons,
          label: _extraLabel(context, e),
          keys: e.keys,
          reason: widget._reason,
          reasonStyle: Theme.of(context).textTheme.bodySmall
              ?.copyWith(color: scheme.onSurfaceVariant),
          more: e.children.isNotEmpty,
        ),
      ),
    );
  }
}

/// The label of [e] with its key ([ActionMenuEntry.shortcut]) and the
/// tooltip of its [ActionMenuEntry.hint], if it can be chosen and has one.
Widget _extraLabel(BuildContext context, ActionMenuEntry e) {
  final label = Text(AppCommands.withKey(context, e.label, e.shortcut));
  final hint = e.hint;
  if (!e.enabled || hint == null || hint.isEmpty) return label;
  // A hint is a paragraph; the theme wraps tooltips (DsSize.tooltipMaxWidth),
  // so it stays on screen next to a menu at the right edge of the window.
  return Tooltip(message: hint, child: label);
}

/// The label of an entry with its [keys] and the reason under it, the icon in
/// its column when the menu has icons, and «›» when it opens its own menu.
class _EntryBody extends StatelessWidget {
  const _EntryBody({
    required this.icon,
    required this.icons,
    required this.label,
    required this.reason,
    required this.reasonStyle,
    this.keys,
    this.more = false,
  });

  final IconData? icon;
  final bool icons;
  final Widget label;
  final String? keys;
  final String? reason;
  final TextStyle? reasonStyle;
  final bool more;

  @override
  Widget build(BuildContext context) {
    final reason = this.reason;
    // A finger has no keys.
    final keys = InputModeScope.of(context) == InputMode.touch
        ? null
        : this.keys;
    final text = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        label,
        if (keys != null && keys.isNotEmpty)
          Text(keys, maxLines: 1, style: reasonStyle),
        if (reason != null && reason.isNotEmpty)
          Text(
            reason,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: reasonStyle,
          ),
      ],
    );
    if (!icons && !more) return text;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (icons) ...[
          SizedBox(
            width: DsSize.dropdownIcon,
            child: icon == null ? null : Icon(icon, size: DsSize.dropdownIcon),
          ),
          const SizedBox(width: DsSpace.md),
        ],
        Flexible(child: text),
        if (more) ...[
          const SizedBox(width: DsSpace.md),
          const Icon(DsIcons.chevronRight, size: DsSize.dropdownIcon),
        ],
      ],
    );
  }
}

/// A screen's «⋮»: the one menu of its actions.
///
/// - The actions of the nearest [ActionHost] that no button or entry of another
///   menu draws (`ActionButtons(only: …)` leaves some out; an `ActionTarget`
///   names a screen's own buttons), in the order of the host. So every action
///   of the screen, including those with only a key («Відкрити» F2,
///   «Скопіювати» F9, «Позначити на вилучення» Del of a journal), has a target
///   a finger reaches.
/// - In a phone window also the buttons the title bar folds (`ActionButtons` in
///   an `ActionFold`): no button draws them then, so they are here, with the
///   same identifier `action:<id>`.
/// - Then [extra], the screen's own entries (`ActionMenuEntry`): the menu of a
///   form adds its «Ввести на підставі», help and panels here with one call,
///   `ActionMoreButton(extra: [...])`, instead of having its own menu beside
///   this one.
///
/// Nothing is drawn when there is nothing to show. A screen has one «⋮»: the
/// one it puts itself; an `ActionButtons` adds one for what it folds only when
/// the screen has none ([ActionMoreButton.folded]).
///
/// The button has the key `more-actions` (`action:more-actions`), its entries
/// `action:<id>`.
///
/// [cascading] makes it the menu of a desktop form (`MenuAnchor`, the «⋮» of a
/// document form): an entry with [ActionMenuEntry.children] opens its menu
/// beside it (on hover, click, touch or →), as menus of forms do. Without it,
/// and in a phone window (no room for a submenu beside the menu there, and a
/// finger could not open one), it is a popup ([showActionMenu]), where such an
/// entry opens its menu in its own place.
class ActionMoreButton extends StatefulWidget {
  const ActionMoreButton({
    super.key,
    this.extra = const [],
    this.cascading = false,
  }) : _own = true;

  /// The «⋮» an `ActionButtons` in an `ActionFold` adds for the actions it
  /// folds on a phone, when the screen has not put one itself; of several such,
  /// the first one draws. A screen uses [ActionMoreButton.new].
  const ActionMoreButton.folded({super.key})
    : extra = const [],
      cascading = false,
      _own = false;

  /// The screen's own entries after the actions.
  final List<ActionMenuEntry> extra;

  /// The menu is a cascade of a desktop menu, not a popup.
  final bool cascading;

  final bool _own;

  @override
  State<ActionMoreButton> createState() => _ActionMoreButtonState();
}

class _ActionMoreButtonState extends State<ActionMoreButton> {
  ActionHostState? _host;

  /// The ids of the actions drawn in the menu now.
  Set<String> _ids = const {};

  /// Whether this «⋮» is the one that draws for the host.
  bool _draws = false;

  @override
  void dispose() {
    _host?.targetsChanged.removeListener(_recheck);
    _host?.dropTargets(this);
    super.dispose();
  }

  /// What this «⋮» shows now: nothing unless it is the host's menu. The
  /// screen's own one shows the actions no button draws (the folded ones among
  /// them); the one from [ActionMoreButton.folded] shows the folded ones.
  (bool, Set<String>) _view(ActionHostState host) {
    if (!identical(host.menu, this)) return (false, const {});
    if (widget._own) {
      return (true, {for (final a in host.withoutTarget(except: this)) a.id});
    }
    final folded = host.folded;
    return (
      true,
      {
        for (final a in host.actions)
          if (folded.contains(a.id)) a.id,
      },
    );
  }

  /// A button or another «⋮» appeared or disappeared (including those built
  /// after this one in the same frame), so the menu follows them.
  void _recheck() {
    if (!mounted) return;
    final host = _host;
    if (host == null) return;
    final (draws, ids) = _view(host);
    if (draws != _draws || !_sameIds(ids, _ids)) setState(() {});
  }

  static bool _sameIds(Set<String> a, Set<String> b) =>
      a.length == b.length && a.containsAll(b);

  @override
  Widget build(BuildContext context) {
    final host = ActionHost.of(context);
    if (!identical(_host, host)) {
      _host?.targetsChanged.removeListener(_recheck);
      _host?.dropTargets(this);
      host.targetsChanged.addListener(_recheck);
    }
    _host = host;
    host.showsMenu(this, own: widget._own);
    final (draws, ids) = _view(host);
    _draws = draws;
    _ids = ids;
    host.showsTargets(this, ids);
    if (!draws || (ids.isEmpty && widget.extra.isEmpty)) {
      return const SizedBox.shrink();
    }
    if (widget.cascading && !CompactWindow.of(context)) {
      return _CascadeMenu(host: host, ids: ids, extra: widget.extra);
    }
    return ToolbarIconButton(
      key: const Key('more-actions'),
      tooltip: 'Інші дії',
      icon: DsIcons.moreVertical,
      onPressed: host.busy ? null : () => unawaited(_open(host)),
    );
  }

  Future<void> _open(ActionHostState host) async {
    final box = context.findRenderObject() as RenderBox?;
    if (box == null) return;
    // What is folded now: the buttons built after this one in the frame it was
    // drawn in are known by now, even before its next build.
    final (_, ids) = _view(host);
    await showActionMenu(
      context,
      host: host,
      position: box.localToGlobal(box.size.bottomLeft(Offset.zero)),
      only: ids,
      idPrefix: 'action:',
      extra: widget.extra,
    );
  }
}

/// The menu of [ActionMoreButton.cascading]: the actions [ids] of [host] in
/// its order, then [extra]; an entry with children is a submenu.
class _CascadeMenu extends StatelessWidget {
  const _CascadeMenu({
    required this.host,
    required this.ids,
    required this.extra,
  });

  final ActionHostState host;
  final Set<String> ids;
  final List<ActionMenuEntry> extra;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final reasonStyle = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: scheme.onSurfaceVariant);
    final touch = InputModeScope.of(context) == InputMode.touch;
    final actions = [
      for (final a in host.actions)
        if (ids.contains(a.id)) a,
    ];
    Widget action(AppAction a) {
      final enabled = a.enabled && !host.busy;
      final destructive = a.destructive && enabled;
      return withSemanticsId(
        'action:${a.id}',
        MenuItemButton(
          key: Key('action-menu-${a.id}'),
          leadingIcon: a.icon == null ? null : Icon(a.icon),
          onPressed: enabled ? () => unawaited(host.run(a.id)) : null,
          child: menuEntryLabel(
            Text(
              AppCommands.labelOf(context, a),
              style: destructive ? TextStyle(color: scheme.error) : null,
            ),
            reason: enabled ? null : a.disabledReason,
            touch: touch,
            reasonStyle: reasonStyle,
          ),
        ),
      );
    }

    return BackMenuAnchor(
      menuChildren: [
        for (final a in actions) action(a),
        ..._cascadeEntries(
          context,
          extra,
          after: actions.isNotEmpty,
          touch: touch,
          reasonStyle: reasonStyle,
        ),
      ],
      builder: (context, controller, _) => ToolbarIconButton(
        key: const Key('more-actions'),
        tooltip: 'Інші дії',
        icon: DsIcons.moreVertical,
        onPressed: host.busy
            ? null
            : () => controller.isOpen ? controller.close() : controller.open(),
      ),
    );
  }
}

/// The label of a cascade entry with the [reason] it is unavailable: under the
/// label for touch (it has no tooltip to read), in the tooltip for the mouse,
/// as in the menus of a desktop form. Also used for the entries of the menu of
/// a split button of `ActionButtons`.
Widget menuEntryLabel(
  Widget label, {
  required String? reason,
  required bool touch,
  required TextStyle? reasonStyle,
}) {
  if (reason == null || reason.isEmpty) return label;
  if (!touch) return Tooltip(message: reason, child: label);
  return _EntryBody(
    icon: null,
    icons: false,
    label: label,
    reason: reason,
    reasonStyle: reasonStyle,
  );
}

List<Widget> _cascadeEntries(
  BuildContext context,
  List<ActionMenuEntry> entries, {
  required bool after,
  required bool touch,
  required TextStyle? reasonStyle,
}) => [
  for (final (i, e) in entries.indexed) ...[
    if (e.dividerBefore && (after || i > 0)) const Divider(),
    if (e.children.isEmpty)
      withSemanticsId(
        'action:${e.id}',
        MenuItemButton(
          key: Key(e.id),
          leadingIcon: e.icon == null ? null : Icon(e.icon),
          trailingIcon: touch || e.keys == null || e.keys!.isEmpty
              ? null
              : Text(e.keys!, style: reasonStyle),
          onPressed: switch (e.onPressed) {
            final run? => () {
              UiEvents.instance.command('menu:${e.id}');
              run();
            },
            null => null,
          },
          child: menuEntryLabel(
            _extraLabel(context, e),
            reason: e.enabled ? null : e.disabledReason,
            touch: touch,
            reasonStyle: reasonStyle,
          ),
        ),
      )
    else
      _CascadeSubmenu(entry: e, touch: touch, reasonStyle: reasonStyle),
  ],
];

/// A cascade entry with its own menu.
class _CascadeSubmenu extends StatefulWidget {
  const _CascadeSubmenu({
    required this.entry,
    required this.touch,
    required this.reasonStyle,
  });

  final ActionMenuEntry entry;
  final bool touch;
  final TextStyle? reasonStyle;

  @override
  State<_CascadeSubmenu> createState() => _CascadeSubmenuState();
}

class _CascadeSubmenuState extends State<_CascadeSubmenu> {
  /// A submenu opens on hovering; a click on it would then toggle it shut
  /// (Flutter's `SubmenuButton`), and whoever clicked the entry would see its
  /// menu vanish. A press that starts on the open submenu reopens it.
  final _menu = MenuController();
  bool _pressedOpen = false;

  @override
  Widget build(BuildContext context) {
    final e = widget.entry;
    return Listener(
      onPointerDown: (_) => _pressedOpen = _menu.isOpen,
      // The press is handled before the next frame.
      onPointerUp: (_) => WidgetsBinding.instance.addPostFrameCallback(
        (_) => _pressedOpen = false,
      ),
      onPointerCancel: (_) => _pressedOpen = false,
      child: withSemanticsId(
        'action:${e.id}',
        SubmenuButton(
          key: Key(e.id),
          controller: _menu,
          onClose: () {
            if (!_pressedOpen) return;
            _pressedOpen = false;
            scheduleMicrotask(() {
              if (mounted) _menu.open();
            });
          },
          leadingIcon: e.icon == null ? null : Icon(e.icon),
          menuChildren: _cascadeEntries(
            context,
            e.children,
            after: false,
            touch: widget.touch,
            reasonStyle: widget.reasonStyle,
          ),
          child: _extraLabel(context, e),
        ),
      ),
    );
  }
}
