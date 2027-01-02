// The shell's slots: a side panel at the right edge of the window
// (`shell.dock`), an action on the top bar (`shell.topBarAction`), a strip
// above the top bar (`shell.banner`), a thing that floats over the page
// (`shell.corner`) and a step to run before the user leaves the session from
// the menu (`shell.leave`). Any client module may add to them;
// with nothing added, the shell draws nothing for them and they take no space.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import 'shell_keys.dart';

/// A module's side panel at the right edge of the window, over its full height
/// (`ShellDockArea`): its name [label] in the header, the key that opens it
/// [activator] and its content ([build]). The user resizes it by dragging its
/// edge or with the keys; the width and whether it is open are saved between
/// launches, like the form dividers (`ui.prefs`, `split.shell.dock.<id>`). A
/// panel that opens by itself ([start]) keeps them in the browser instead.
///
/// Only one dock is open at a time: opening another closes it.
final class ShellDock {
  const ShellDock({
    required this.id,
    required this.label,
    required this.activator,
    required this.build,
    this.mark,
    this.keys = const [],
    this.start,
    this.floating = false,
  }) : assert(!floating || start == null, 'a window waits to be asked for');

  /// Unique among the docks: `[a-z][a-z0-9_]*`. The keys of the panel are
  /// `shell-dock-<id>` (the panel) and `shell-dock-close-<id>` («Закрити
  /// панель»).
  final String id;

  /// The panel name shown to the user: in its header and in the tooltip of the
  /// action that opens it.
  final String label;

  /// Opens the panel and focuses it; pressed inside the open panel, it closes
  /// the panel and returns the focus to the screen. It must be Ctrl+Shift+… and
  /// not already used by the program ([ShellKeys.taken]).
  final SingleActivator activator;

  /// The panel content, shown below its header. It is built only while the
  /// panel is open, so state that must survive closing the panel belongs in the
  /// module's providers. Over a dialog the panel opens as a separate dialog and
  /// [build] runs there ([ShellDockArea], «Over a dialog»).
  final WidgetBuilder build;

  /// The module's own look for the panel: the face of the top bar button that
  /// opens it, repeated before [label] in the header. If `null`, the button
  /// shows the plain icon of its action and the header has no mark.
  final ShellMark? mark;

  /// Keys that run the panel's own actions from anywhere in the shell
  /// ([DockKey]): the panel opens and the action runs immediately.
  final List<DockKey> keys;

  /// Whether the panel opens by itself ([DockStart]). With `null`, or a
  /// provider that gives `null`, the panel waits for its key, its button or
  /// what `ui.prefs` has saved for it. It is a provider because the module may
  /// learn this while the client runs (from the server or from its own
  /// service).
  final Provider<DockStart?>? start;

  /// The panel is a window over the corner of the page instead of a column at the
  /// edge of the program: it takes no room from the page, which stays in use, and
  /// draws its own header, with a button that calls [ShellDockArea.close]. On a
  /// phone it is a sheet at the bottom edge. It is closed after a reload.
  final bool floating;
}

/// A dock that opens by itself, before the user asks for it (`ShellDockArea`,
/// «By itself»): only beside the page, never over it, in a window at least
/// [opensFrom] wide on a device whose main pointer is not a finger, once it is
/// [ready].
///
/// What the user then says of it (closed, its width) is kept in this browser
/// (`ShellDockArea.browserKey`), never in the database: the database
/// preferences arrive after the shell is drawn, and where many people share one
/// login, the choice of one is not the choice of the others. Once closed, the
/// panel never opens by itself again.
@immutable
final class DockStart {
  const DockStart({required this.opensFrom, this.ready = true});

  /// The narrowest window the panel opens in by itself.
  final double opensFrom;

  /// Whether the panel has something to show: a module whose service does not
  /// respond (or has not been asked yet) says `false`, and nothing opens. The
  /// panel's key and button ignore it.
  final bool ready;

  @override
  bool operator ==(Object other) =>
      other is DockStart &&
      other.opensFrom == opensFrom &&
      other.ready == ready;

  @override
  int get hashCode => Object.hash(opensFrom, ready);
}

/// A key for a dock action that works from anywhere in the shell: a journal, a
/// form, a report, the top bar, a dialog that does not bind the key itself (a
/// dialog does not pass shell keys on, so the keyboard handler takes this one
/// first, as it takes the dock key). The panel opens as with the dock key, or
/// takes the keyboard if it is already open, and [run] runs (the voiced
/// question of a panel: it opens and records immediately). Inside the panel the
/// key belongs to the panel content: while the panel has the focus the shell
/// does not see it, so the content binds the same key itself. A field that
/// hides its input (a password) keeps the key, as it keeps the dock key.
///
/// The key is Ctrl+Shift+…, like a dock key, or Alt+Shift with a letter (no
/// Ctrl+Shift letter is free of both the browsers and the program; Alt+Shift is
/// neither AltGr nor a button mnemonic) that nothing else uses
/// ([ShellKeys.taken]). It works by the position of its letter in any layout
/// ([ShellKeys.acceptsByPlace]).
final class DockKey {
  const DockKey({required this.activator, required this.run});

  final SingleActivator activator;

  /// What the key does once its panel is opening: [ref] is the shell's.
  /// Synchronous: what lasts lives in the module's providers.
  final void Function(WidgetRef ref) run;
}

/// A module's own look for its dock button: the face drawn inside a box that
/// the shell owns. The shell controls the size, position, tooltip, key and
/// press behavior. [build] draws a [size] px square using design system colour
/// roles (`DsColors`), never its own colours.
final class ShellMark {
  const ShellMark(this.build);

  /// The mark's face, [size] px square: [buttonSize] on the top bar,
  /// [headerSize] in the panel header.
  final Widget Function(BuildContext context, double size) build;

  /// The face on the top bar: within the 32 px of an icon button
  /// (`DsSize.button`), a ring of 2 px left for its hover and focus.
  static const double buttonSize = 28;

  /// The size of the mark before the panel name in the header.
  static const double headerSize = 24;
}

/// What a top bar action receives when it runs.
final class ShellActionContext {
  const ShellActionContext({
    required this.context,
    required this.ref,
    required this.toggleDock,
  });

  final BuildContext context;
  final WidgetRef ref;

  /// Opens the dock with this id and moves the focus into it, or closes it if
  /// it is already open.
  final void Function(String id) toggleDock;
}

/// A module's action on the top bar: an icon with its [tooltip], placed before
/// «Повідомити про проблему». [activator] runs it from anywhere in the shell.
///
/// [TopBarAction.openDock] is the usual action for a dock: its button opens or
/// closes the dock, the tooltip is the dock name with its key, and the face is
/// the dock's [ShellMark] if it has one. **A dock always has a button in sight**:
/// its own on the page ([onPage]), or this one on the bar (on a phone, a tablet
/// and a desktop, never in the `⋮` menu); over a dialog the shell draws it on
/// the bar, above the barrier. A standalone action is an item of `⋮` on a phone,
/// where the bar has no room for it.
final class TopBarAction {
  const TopBarAction({
    required this._id,
    required this.icon,
    required this._tooltip,
    required ShellAction this.onPressed,
    this.activator,
  }) : dock = null,
       onPage = null;

  /// Opens or closes [dock]. Its key is the dock key, which is bound only once.
  const TopBarAction.openDock(
    ShellDock this.dock, {
    required this.icon,
    this.onPage,
  }) : _id = null,
       _tooltip = null,
       onPressed = null,
       activator = null;

  final String? _id;
  final String? _tooltip;
  final IconData icon;

  /// The action of the module; `null` for [TopBarAction.openDock].
  final ShellAction? onPressed;

  /// The action's own key (with the same rules as [ShellDock.activator]);
  /// `null` if it has none or uses the key of its [dock].
  final SingleActivator? activator;

  /// The dock this action opens ([TopBarAction.openDock]).
  final ShellDock? dock;

  /// Whether the dock has a button of its own on the page now
  /// (`shell.corner`); `null` if it never has.
  final bool Function(BuildContext context, WidgetRef ref)? onPage;

  /// The bar then keeps only the button over the dialogs.
  bool hasOwnButton(BuildContext context, WidgetRef ref) =>
      onPage?.call(context, ref) ?? false;

  /// Unique among actions: `[a-z][a-z0-9_]*`. The button's key is
  /// `top-bar-<id>`; the key of the `⋮` item on a phone is
  /// `app-menu-action-<id>`.
  String get id => _id ?? dock!.id;

  String get tooltip => _tooltip ?? dock!.label;

  /// The face of the button: the dock's mark ([ShellDock.mark]); if `null`, the
  /// button shows the plain [icon].
  ShellMark? get mark => dock?.mark;

  /// The key shown with the tooltip: the action's own or its dock's.
  SingleActivator? get shownKey => activator ?? dock?.activator;
}

/// A full-width strip that a module puts above the top bar, below the program's
/// own banners («Доступна нова версія», «Немає ролей»). [build] returns what
/// the strip shows now, or an empty box if it has nothing to show (for example,
/// the public demo strip of an edition module). Its [id] is unique among the
/// strips.
final class ShellBanner {
  const ShellBanner({required this.id, required this.build});

  final String id;
  final WidgetBuilder build;
}

/// What a module keeps over the page beside the side menu, whichever page is
/// open (a character that offers help). [build] gets the whole area of the page
/// and draws at its edge; only what it draws takes the mouse, the rest of the
/// area is the page's. It lies under the dialogs and under the buttons of a
/// panel, comes after the page in the Tab order, and is not there before a base
/// has an organization. On a phone, where every pixel is the page's, it is there
/// only when it asks for that ([onPhone]). Its [id] is unique among the corners.
final class ShellCorner {
  const ShellCorner({
    required this.id,
    required this.build,
    this.onPhone = false,
  });

  final String id;
  final WidgetBuilder build;
  final bool onPhone;
}

/// What a module does when the user leaves the session from the menu: «Вийти»
/// in the user menu or «Вийти й обрати іншу базу» ([beforeLeaving]). [before]
/// runs first and leaving waits for it (for example, a module window with the
/// public demo offer). It never cancels leaving. Its [id] is unique among the
/// steps.
final class ShellLeave {
  const ShellLeave({required this.id, required this.before});

  final String id;
  final Future<void> Function(BuildContext context, WidgetRef ref) before;
}

/// The module steps that run before the user leaves the session.
const shellLeave = Slot<ShellLeave>('shell.leave');

/// Runs the [ShellLeave] steps of the active modules in order, awaiting each,
/// while [context] is mounted. Every menu path out of the session calls it
/// before `logout`.
Future<void> beforeLeaving(BuildContext context, WidgetRef ref) async {
  for (final step in ref.read(activeModulesProvider).of(shellLeave)) {
    if (!context.mounted) return;
    await step.before(context, ref);
  }
}

/// A module's top bar action.
typedef ShellAction = void Function(ShellActionContext context);

/// The side panels of the modules at the right edge of the window.
const shellDock = Slot<ShellDock>('shell.dock');

/// The top bar actions of the modules.
const shellTopBarAction = Slot<TopBarAction>('shell.topBarAction');

/// The module strips above the top bar.
const shellBanner = Slot<ShellBanner>('shell.banner');

/// What the modules keep over the page.
const shellCorner = Slot<ShellCorner>('shell.corner');

/// The additions of the modules to the shell, checked: what the shell
/// draws, in the order of the modules.
final class ShellContributions {
  const ShellContributions._(
    this.docks,
    this.actions,
    this.banners,
    this.corners,
  );

  final List<ShellDock> docks;
  final List<TopBarAction> actions;
  final List<ShellBanner> banners;
  final List<ShellCorner> corners;

  static final _id = RegExp(r'^[a-z][a-z0-9_]*$');

  /// The docks and actions of [modules]. Throws a [StateError] if the modules
  /// do not fit together, and then the client does not start
  /// (`startOverrides`):
  ///
  /// * an id that does not match its pattern, or two docks (two actions, two
  ///   strips, two corners) with the same id;
  /// * an action that opens a dock no module adds;
  /// * a key other than Ctrl+Shift+…: Ctrl with a single letter belongs to the
  ///   browser or a text field, Alt+letter is a button mnemonic, Ctrl+Alt is
  ///   AltGr on Windows (the Ukrainian layout types «ґ» with it) and ⌘ / Win
  ///   belongs to the system. A dock action key ([DockKey]) may also be
  ///   Alt+Shift with a letter;
  /// * a key that the program, the browser or the system already uses
  ///   ([ShellKeys.taken]), or one key shared by two docks or actions.
  static ShellContributions of(ActiveModules modules) {
    final docks = modules.of(shellDock);
    final actions = modules.of(shellTopBarAction);
    final banners = modules.of(shellBanner);
    final corners = modules.of(shellCorner);
    final bannerIds = <String>{};
    for (final b in banners) {
      if (!_id.hasMatch(b.id)) {
        throw StateError(
          'shell.banner: the id «${b.id}» is not [a-z][a-z0-9_]*',
        );
      }
      if (!bannerIds.add(b.id)) {
        throw StateError('shell.banner: two strips with the id «${b.id}»');
      }
    }
    final cornerIds = <String>{};
    for (final c in corners) {
      if (!_id.hasMatch(c.id)) {
        throw StateError(
          'shell.corner: the id «${c.id}» is not [a-z][a-z0-9_]*',
        );
      }
      if (!cornerIds.add(c.id)) {
        throw StateError('shell.corner: two corners with the id «${c.id}»');
      }
    }
    final dockIds = <String>{};
    for (final d in docks) {
      if (!_id.hasMatch(d.id)) {
        throw StateError('shell.dock: the id «${d.id}» is not [a-z][a-z0-9_]*');
      }
      if (!dockIds.add(d.id)) {
        throw StateError('shell.dock: two docks with the id «${d.id}»');
      }
    }
    final actionIds = <String>{};
    for (final a in actions) {
      if (!_id.hasMatch(a.id)) {
        throw StateError(
          'shell.topBarAction: the id «${a.id}» is not [a-z][a-z0-9_]*',
        );
      }
      if (!actionIds.add(a.id)) {
        throw StateError(
          'shell.topBarAction: two actions with the id «${a.id}»',
        );
      }
      if (a.dock case final dock? when !docks.any((d) => identical(d, dock))) {
        throw StateError(
          'shell.topBarAction «${a.id}» opens the dock «${dock.id}» that no '
          'module adds to shell.dock',
        );
      }
    }
    final keys = <(SingleActivator, String, bool)>[
      for (final d in docks) (d.activator, 'shell.dock «${d.id}»', false),
      for (final a in actions)
        if (a.activator case final k?)
          (k, 'shell.topBarAction «${a.id}»', false),
      for (final d in docks)
        for (final k in d.keys)
          (k.activator, 'a key of shell.dock «${d.id}»', true),
    ];
    for (var i = 0; i < keys.length; i++) {
      final (key, owner, ofAction) = keys[i];
      final ctrlShift = key.control && key.shift && !key.alt && !key.meta;
      final altShift =
          ofAction &&
          key.alt &&
          key.shift &&
          !key.control &&
          !key.meta &&
          ShellKeys.placeOf(key.trigger) != null;
      if (!ctrlShift && !altShift) {
        throw StateError(
          '$owner: the key ${_describe(key)} is not Control and Shift with '
          'a key${ofAction ? ', or Alt and Shift with a letter' : ''}',
        );
      }
      if (ShellKeys.isTaken(key)) {
        throw StateError(
          '$owner: the key ${_describe(key)} is taken by the program or the '
          'browser (ShellKeys.taken)',
        );
      }
      for (var j = 0; j < i; j++) {
        if (ShellKeys.same(keys[j].$1, key)) {
          throw StateError(
            '$owner and ${keys[j].$2} have one key ${_describe(key)}',
          );
        }
      }
    }
    return ShellContributions._(
      List.unmodifiable(docks),
      List.unmodifiable(actions),
      List.unmodifiable(banners),
      List.unmodifiable(corners),
    );
  }

  static String _describe(SingleActivator key) => [
    if (key.control) 'Ctrl',
    if (key.alt) 'Alt',
    if (key.shift) 'Shift',
    if (key.meta) 'Meta',
    key.trigger.keyLabel,
  ].join('+');
}
