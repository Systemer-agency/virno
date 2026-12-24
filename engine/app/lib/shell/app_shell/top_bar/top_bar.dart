import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/config/server_config.dart';
import '../../../core/local_backend/local_backend.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/rpc/change_poller.dart';
import '../../../core/session.dart';
import '../../../core/models/sections.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart' show DialogHost;
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/input_mode/input_mode.dart';
import '../../../core/ui/page_frame/compact_window.dart';
import '../../../core/ui/pwa/pwa_install.dart';
import '../../../core/ui/theme_picker/theme_picker.dart';
import '../../../features/auth/auth_controller.dart';
import '../../../features/auth/user_chip.dart';
import '../../../features/bases/base_session.dart';
import '../../../features/bases/bases_api.dart';
import '../../../features/bases/other_sessions.dart';
import '../../../features/bug_report/bug_report_scope.dart';
import '../../../features/sections/sections_provider.dart';
import 'about_dialog/about_dialog.dart';
import 'update_mark/update_mark.dart';
import '../../routes.dart';
import '../shell_dock_area/shell_dock_area.dart';
import '../shell_keys.dart';
import '../shell_slots.dart';

/// Top bar: database → organization → working period → «Чекаємо на завершення
/// операції іншого користувача…» while a call waits for the database → server
/// status → «Пошук і команди» (Ctrl+K) → module actions (`shell.topBarAction`,
/// none unless a module adds one) → «Повідомити про проблему» (Ctrl+Shift+B) →
/// the `⋮` menu.
///
/// «Тема» (a list of themes, [showThemeSheet]) and «Можливості програми» (F1)
/// are the first items of `⋮` at any width: as buttons they crowded the bar,
/// and the assistant button must be easy to hit. The theme can also be chosen
/// in «Налаштування → Інтерфейс» and in Ctrl+K («Тема оформлення»).
///
/// A narrow window (`DsBreakpoint.isNarrow`, such as a phone held landscape)
/// shows the database and search as icons. A phone (`DsBreakpoint.isPhone`)
/// keeps «☰» ([onOpenMenu]), the working period, the status, search, the module
/// dock buttons, the bug report and `⋮`; the organization, «‹ ›», the database
/// and the other module actions are items of `⋮`. In a window that is not a
/// phone, a bar narrower than [roomyWidth] (600–636 px beside the icon panel)
/// also moves the database into `⋮`. The keys are the same at any width.
///
/// **A dock button is always on the bar** ([TopBarAction.openDock]; the
/// assistant button is always visible): at any width, with the face the module
/// provides ([ShellMark]). While a dialog is open the same button is shown in
/// its place above the barrier, as «Повідомити про проблему» is, and both
/// reserve a strip at the top end of the window ([DialogHost.reserveTopEnd]),
/// so a dialog that fills a phone keeps its header out of it.
class TopBar extends ConsumerWidget {
  const TopBar({
    super.key,
    required this.onOpenPalette,
    this.onHelp,
    this.onOpenMenu,
  });

  final VoidCallback onOpenPalette;

  /// «Можливості програми» for the current place.
  final VoidCallback? onHelp;

  /// «☰»: opens the side menu that is hidden in a phone-sized window
  /// (`nav-menu`); `null` if the menu is beside the page, and then there is no
  /// button.
  final VoidCallback? onOpenMenu;

  /// From this bar width, plus [actionWidth] for every module action, the bar
  /// shows the database and search with their labels; a narrower bar shows them
  /// as icons, as in a narrow window. Otherwise the labelled bar would overflow
  /// beside the side menu in windows of 840 to about 1150 px, and a module dock
  /// beside the page leaves a 1280–1440 px window with that little room.
  /// Measured with the test font, which is wider than the client font: the
  /// labelled bar fits from 944 px, or 976 with a dock button, even with the
  /// longest database name («Рецензія»).
  static const double labelledWidth = 960;

  /// The width that one module action takes on the bar.
  static const double actionWidth = 40;

  /// Below this bar width (plus [actionWidth] for every module action), the bar
  /// of a window that is not a phone moves the database into `⋮`, as a phone
  /// does. Otherwise, in a 600–640 px window with the icon panel beside the
  /// page, the narrow bar overflows by up to 41 px and the organization
  /// selector shrinks to nothing. Measured with the test font: the organization
  /// keeps its name beside the database from 555 px, or 587 with a dock button.
  static const double roomyWidth = 560;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // Module actions (`shell.topBarAction`): buttons before the bug report, or
    // items of `⋮` on a phone. With none, nothing is shown here.
    final actions = ShellContributions.of(ref.watch(activeModulesProvider))
        .actions;
    // With no database yet, or a database without an organization (before the
    // wizard), there is no working period to choose.
    final orgs = ref.watch(organizationsProvider);
    final hasPeriod =
        !isNoBaseError(orgs.error) && !(orgs.value?.isEmpty ?? false);
    return LayoutBuilder(
      builder: (context, box) => _bar(
        context,
        ref,
        room: box.maxWidth,
        actions: actions,
        hasPeriod: hasPeriod,
      ),
    );
  }

  Widget _bar(
    BuildContext context,
    WidgetRef ref, {
    required double room,
    required List<TopBarAction> actions,
    required bool hasPeriod,
  }) {
    final scheme = Theme.of(context).colorScheme;
    final width = MediaQuery.sizeOf(context).width;
    final phone = DsBreakpoint.isPhone(width);
    final narrow =
        DsBreakpoint.isNarrow(width) ||
        CompactWindow.of(context) ||
        room < labelledWidth + actions.length * actionWidth;
    // The database is an item of `⋮` on a phone, and on a bar too tight to fit
    // it beside the organization and the period.
    final tight = phone || room < roomyWidth + actions.length * actionWidth;
    void help() =>
        onHelp == null ? context.go(AppRoutes.helpRoot) : onHelp!.call();
    return Container(
      height: DsSize.topBar,
      padding: const EdgeInsets.symmetric(horizontal: 12),
      decoration: BoxDecoration(
        color: DsColors.of(context).topBarBackground,
        border: Border(bottom: BorderSide(color: scheme.outlineVariant)),
      ),
      child: Row(
        children: [
          if (onOpenMenu case final open?) ...[
            ToolbarIconButton(
              key: const Key('nav-menu'),
              tooltip: 'Розділи',
              icon: Icons.menu,
              onPressed: open,
            ),
            const SizedBox(width: 4),
          ],
          if (!tight) ...[
            _BaseButton(iconOnly: narrow),
            const SizedBox(width: 4),
          ],
          // This part gets all the free width, so the buttons after it stay at
          // the right edge at any window width. With a loose `Flexible` next to
          // a `Spacer`, the unused share would stay empty at the end of the
          // bar.
          Expanded(
            child: Row(
              children: [
                if (!phone) ...[
                  const Flexible(child: _OrganizationSelector()),
                  const SizedBox(width: 12),
                ],
                if (hasPeriod)
                  phone
                      ? const Flexible(child: _PeriodSelector(arrows: false))
                      : const _PeriodSelector(),
                const _WaitingNotice(),
              ],
            ),
          ),
          // The signed-in user; shows nothing if there are no users.
          const UserChip(),
          const _LiveStatusIndicator(),
          const SizedBox(width: 8),
          if (narrow)
            ToolbarIconButton(
              key: const Key('palette-button'),
              tooltip: AppCommands.withKey(
                context,
                'Пошук і команди',
                ShellKeys.palette,
              ),
              icon: Icons.search,
              onPressed: onOpenPalette,
            )
          else
            _SearchButton(onPressed: onOpenPalette),
          const SizedBox(width: 4),
          for (final action in actions)
            if (action.dock != null)
              _DockButton(action: action)
            else if (!phone)
              ToolbarIconButton(
                key: Key('top-bar-${action.id}'),
                tooltip: AppCommands.withKey(
                  context,
                  action.tooltip,
                  action.shownKey,
                ),
                icon: action.icon,
                onPressed: () => runTopBarAction(context, ref, action),
              ),
          // A newer version of a build for download: opens «Про програму».
          const UpdateMark(),
          BugReportAnchor(
            child: _FloatsOverDialogs(
              child: ToolbarIconButton(
                key: const Key('bug-report-button'),
                tooltip: AppCommands.withKey(
                  context,
                  'Повідомити про проблему',
                  BugReportScope.activator,
                ),
                icon: Icons.bug_report_outlined,
                onPressed: () => unawaited(openBugReport(context, ref)),
              ),
            ),
          ),
          _AppMenuButton(
            phone: phone,
            holdsBase: tight,
            hasPeriod: hasPeriod,
            onHelp: help,
            actions: phone
                ? [
                    for (final a in actions)
                      if (a.dock == null) a,
                  ]
                : const [],
          ),
        ],
      ),
    );
  }
}

/// «Пошук і команди» with its key: a button that looks like the field it opens.
class _SearchButton extends StatelessWidget {
  const _SearchButton({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final muted = Theme.of(context).colorScheme.onSurfaceVariant;
    final touch = InputModeScope.of(context) == InputMode.touch;
    return withSemanticsId(
      'action:palette-button',
      OutlinedButton(
        key: const Key('palette-button'),
        onPressed: onPressed,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.search, size: DsSize.iconMd, color: muted),
            const SizedBox(width: DsSpace.md),
            Text('Пошук і команди', style: TextStyle(color: muted)),
            // A finger has no keys.
            if (!touch) ...[
              const SizedBox(width: DsSpace.lg),
              KeyCap(AppCommands.hint(ShellKeys.palette)),
            ],
          ],
        ),
      ),
    );
  }
}

/// Runs a module action from the top bar ([context] is inside the shell): the
/// action's own callback, or opening or closing its dock.
void runTopBarAction(BuildContext context, WidgetRef ref, TopBarAction action) {
  void toggle(String id) => ShellDockArea.toggle(context, id);
  if (action.dock case final dock?) {
    toggle(dock.id);
    return;
  }
  action.onPressed?.call(
    ShellActionContext(context: context, ref: ref, toggleDock: toggle),
  );
}

/// A module's dock button ([TopBarAction.openDock]) on the bar, at any width:
/// its face is the dock's mark, or its icon, and the tooltip is the dock name
/// with its key. While a dialog is open the same button is shown in its place
/// above the barrier (`dialog-top-bar-<id>`), on the surface colour like
/// «Повідомити про проблему»: a press opens the panel over the dialog
/// (`ShellDockArea`, «Over a dialog»).
class _DockButton extends ConsumerStatefulWidget {
  const _DockButton({required this.action});

  final TopBarAction action;

  @override
  ConsumerState<_DockButton> createState() => _DockButtonState();
}

class _DockButtonState extends ConsumerState<_DockButton> {
  final _link = LayerLink();

  /// The button over the dialogs, while one is open.
  OverlayEntry? _over;

  @override
  void initState() {
    super.initState();
    DialogHost.openCount.addListener(_syncOver);
    WidgetsBinding.instance.addPostFrameCallback((_) => _syncOver());
  }

  @override
  void dispose() {
    DialogHost.openCount.removeListener(_syncOver);
    _dropOver();
    super.dispose();
  }

  /// A root overlay entry stays above routes that the navigator pushes later
  /// (`Overlay.rearrange` leaves it on top), so the button is above every
  /// dialog in the stack.
  ///
  /// That includes the case when its panel is beside the page, under the scrim.
  /// There is no button over a question that the panel opened itself, or over
  /// the panel when it is open above a dialog (its header has the same mark).
  void _syncOver() {
    if (!mounted) {
      _dropOver();
      return;
    }
    final area = context.findAncestorStateOfType<ShellDockAreaState>();
    final want =
        DialogHost.openCount.value > 0 &&
        !(area?.dialogOfPanel ?? false) &&
        !(area?.isOverDialog ?? false);
    if (want && _over == null) {
      final overlay = Overlay.maybeOf(context, rootOverlay: true);
      if (overlay == null) return;
      overlay.insert(_over = OverlayEntry(builder: _overDialogs));
    } else if (!want) {
      _dropOver();
    }
  }

  void _dropOver() {
    final over = _over;
    if (over == null) return;
    _over = null;
    over
      ..remove()
      ..dispose();
  }

  Widget _overDialogs(BuildContext context) => Stack(
    children: [
      Positioned(
        left: 0,
        top: 0,
        child: CompositedTransformFollower(
          link: _link,
          showWhenUnlinked: false,
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: Theme.of(context).colorScheme.surface,
              shape: BoxShape.circle,
            ),
            child: _button(context, Key('dialog-top-bar-${widget.action.id}')),
          ),
        ),
      ),
    ],
  );

  Widget _button(BuildContext context, Key key) {
    final action = widget.action;
    final mark = action.mark;
    return ToolbarIconButton(
      key: key,
      tooltip: AppCommands.withKey(context, action.tooltip, action.shownKey),
      onPressed: () => runTopBarAction(this.context, ref, action),
      icon: action.icon,
      face: mark == null
          ? null
          : SizedBox.square(
              key: Key('${keyName(key)}-mark'),
              dimension: ShellMark.buttonSize,
              child: mark.build(context, ShellMark.buttonSize),
            ),
    );
  }

  @override
  Widget build(BuildContext context) => _FloatsOverDialogs(
    child: CompositedTransformTarget(
      link: _link,
      child: _button(context, Key('top-bar-${widget.action.id}')),
    ),
  );
}

/// A bar button that stays available over dialogs: after every layout it
/// reports to [DialogHost.reserveTopEnd] how far its left edge is from the
/// right edge of the window.
class _FloatsOverDialogs extends StatefulWidget {
  const _FloatsOverDialogs({required this.child});

  final Widget child;

  @override
  State<_FloatsOverDialogs> createState() => _FloatsOverDialogsState();
}

class _FloatsOverDialogsState extends State<_FloatsOverDialogs> {
  @override
  void initState() {
    super.initState();
    // A banner over the bar moves the button without a new layout of it:
    // measured again as a dialog opens.
    DialogHost.addOpeningListener(_onOpening);
  }

  @override
  void dispose() {
    DialogHost.removeOpeningListener(_onOpening);
    // Not while the tree is being torn down (the shell was left for the login
    // screen): the headers that listen to the strip may be removed in the same
    // frame.
    final owner = this;
    scheduleMicrotask(() => DialogHost.reserveTopEnd(owner, null));
    super.dispose();
  }

  void _onOpening(BuildContext _) => _measure();

  /// Measured against the root overlay, which covers the whole window, because
  /// a dock beside the page gives the bar a narrower `MediaQuery`.
  void _measure() {
    if (!mounted) return;
    final box = context.findRenderObject();
    final window = Overlay.maybeOf(
      context,
      rootOverlay: true,
    )?.context.findRenderObject();
    if (box is! RenderBox ||
        window is! RenderBox ||
        !box.hasSize ||
        !window.hasSize) {
      return;
    }
    final at = box.localToGlobal(Offset.zero, ancestor: window);
    // Its left edge and its bottom: a banner above the top bar pushes the
    // button down.
    DialogHost.reserveTopEnd(this, (
      width: window.size.width - at.dx,
      bottom: at.dy + box.size.height,
    ));
  }

  @override
  Widget build(BuildContext context) {
    WidgetsBinding.instance.addPostFrameCallback((_) => _measure());
    return widget.child;
  }
}

/// The database menu entries (the program has no «Бази»; databases are chosen
/// on the login screen): the full name of the open database; «Ця база»
/// (`/admin/base`) for users who have it in their menu; «Вийти й обрати іншу
/// базу», which ends the session and opens the login screen on its database
/// list. [name] is the open database.
List<ActionMenuEntry> baseMenuEntries(
  BuildContext context,
  WidgetRef ref,
  String? name,
) {
  final (:admin, :leave) = baseMenuOffers(ref);
  return [
    ActionMenuEntry(
      id: 'base-menu-name',
      label: name == null ? 'Базу не відкрито' : 'Відкрита база: «$name»',
      icon: Icons.storage_outlined,
    ),
    if (admin)
      ActionMenuEntry(
        id: 'base-menu-admin',
        label: 'Ця база',
        icon: Icons.settings_outlined,
        hint: 'Перейменувати, копія, резервні копії, скидання',
        dividerBefore: true,
        onPressed: () => context.go(AppRoutes.baseAdmin),
      ),
    if (leave)
      ActionMenuEntry(
        id: 'base-menu-leave',
        label: 'Вийти й обрати іншу базу',
        icon: Icons.logout,
        dividerBefore: !admin,
        onPressed: () => unawaited(leaveToOtherBase(context, ref)),
      ),
  ];
}

/// What the database menu offers besides the name: «Ця база», if this item of
/// «Адміністрування» is in the user menu (or the menu is not known yet; the
/// server rejects what the roles do not allow), and «Вийти й обрати іншу базу»,
/// if the user signed in to a database from the registry (with `serve --db`, or
/// on a server without users, there is nothing to choose).
({bool admin, bool leave}) baseMenuOffers(WidgetRef ref) {
  final access = ref.read(menuAccessProvider).value;
  return (
    admin:
        access?.shows((kind: MenuItemKind.processor, code: 'admin.bases')) ??
        true,
    leave:
        ref.read(authProvider).signedIn &&
        ref.read(basesRegistryProvider).value != null,
  );
}

/// «База: …»: shows which database is open and opens the database menu
/// ([baseMenuEntries]). With [iconOnly] (a narrow window) it shows only the
/// icon, with the name in its tooltip.
class _BaseButton extends ConsumerWidget {
  const _BaseButton({this.iconOnly = false});

  final bool iconOnly;

  void _open(BuildContext context, WidgetRef ref, String? name) {
    final box = context.findRenderObject();
    final at = box is RenderBox && box.hasSize
        ? box.localToGlobal(box.size.bottomLeft(Offset.zero))
        : Offset.zero;
    unawaited(
      showEntryMenu(
        context,
        position: at,
        entries: baseMenuEntries(context, ref, name),
      ),
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final name = ref.watch(currentBaseNameProvider);
    final tip = name == null ? 'Базу не відкрито' : 'База: $name';
    if (iconOnly) {
      return withSemanticsId(
        'action:base-button',
        Builder(
          builder: (context) => ToolbarIconButton(
            key: const Key('base-button'),
            tooltip: tip,
            icon: Icons.storage_outlined,
            onPressed: () => _open(context, ref, name),
          ),
        ),
      );
    }
    // At 1280 px a long database name («ТОВ «Приклад Трейд»») would leave the
    // organization selector less room than its icons need, so the name shrinks.
    final narrow = MediaQuery.sizeOf(context).width < 1440;
    return withSemanticsId(
      'action:base-button',
      Tooltip(
        message: tip,
        child: Builder(
          builder: (context) => TextButton.icon(
            key: const Key('base-button'),
            onPressed: () => _open(context, ref, name),
            icon: const Icon(Icons.storage_outlined),
            label: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: narrow ? 140 : 220),
              child: Text(
                name == null ? 'База' : 'База: $name',
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The `⋮` menu: the program version (a line, not an item), «Про програму»,
/// «Налаштування», «Встановити застосунок» (in a browser that can install the
/// program, `core/ui/pwa/`), «Завершити роботу» (app mode). On a [phone] it
/// starts with what the bar has no room for: the organizations (the active one
/// checked) and the previous and next month. At any width it holds «Тема» and
/// «Можливості програми» (F1), plus the database when the bar has no room for
/// it ([holdsBase]: a phone or a tight bar).
class _AppMenuButton extends ConsumerWidget {
  const _AppMenuButton({
    this.phone = false,
    this.holdsBase = false,
    this.hasPeriod = false,
    required this.onHelp,
    this.actions = const [],
  });

  final bool phone;

  /// The database is a menu item because the bar has no room for it (always so
  /// on a [phone]).
  final bool holdsBase;

  /// The bar has a working period: its months are items on a [phone].
  final bool hasPeriod;
  final VoidCallback onHelp;

  /// Module actions that do not fit on the bar of a phone: items after «Тема»,
  /// «Можливості програми» and the database.
  final List<TopBarAction> actions;

  /// The value prefix of a module action's menu item.
  static const _action = 'action:';

  Future<void> _shutdown(BuildContext context, WidgetRef ref) async {
    final ok = await showConfirmDialog(
      context,
      title: 'Завершити роботу?',
      message: ServerConfig.desktop
          ? 'Сервер обліку буде зупинено, дані збережено, вікно '
                'закриється. Щоб продовжити, запустіть програму знову.'
          : 'Сервер обліку буде зупинено, дані збережено. Щоб продовжити, '
                'запустіть програму знову.',
      confirmLabel: 'Завершити',
    );
    if (!ok) return;
    try {
      // Other people at work: their names, «Завершити їхні сеанси».
      if (!context.mounted) return;
      final rpc = ref.read(rpcProvider);
      final done = await runEndingOtherSessions(context, (force) async {
        await rpc.call('server.shutdown', {if (force) 'force': true});
        return true;
      });
      if (done == null) return;
      // The desktop window has nothing to show without its server.
      if (ServerConfig.desktop) closeDesktopWindow();
      if (context.mounted) {
        showInfoSnack(context, 'Роботу завершено. Вкладку можна закрити.');
      }
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
    }
  }

  /// The value prefix of an organization item.
  static const _org = 'org:';

  /// The items of a phone's menu the bar has no room for: the
  /// organization and the months.
  List<PopupMenuEntry<String>> _phoneItems(WidgetRef ref) {
    final orgs = ref.read(organizationsProvider).value ?? const [];
    final active = ref.read(activeOrganizationProvider).value;
    return [
      if (orgs.isNotEmpty) ...[
        const PopupMenuItem<String>(
          enabled: false,
          height: DsSize.button,
          child: Text('Організація'),
        ),
        for (final o in orgs)
          CheckedPopupMenuItem<String>(
            key: Key('app-menu-org-${o.id}'),
            value: '$_org${o.id}',
            checked: o.id == active?.id,
            child: withSemanticsId('option:${o.id}', Text(o.name)),
          ),
        const PopupMenuDivider(),
      ],
      if (hasPeriod) ...[
        PopupMenuItem<String>(
          key: const Key('app-menu-period-previous'),
          value: 'period.previous',
          child: withSemanticsId(
            'action:app-menu-period-previous',
            const _MenuLine(Icons.chevron_left, 'Попередній місяць'),
          ),
        ),
        PopupMenuItem<String>(
          key: const Key('app-menu-period-next'),
          value: 'period.next',
          child: withSemanticsId(
            'action:app-menu-period-next',
            const _MenuLine(Icons.chevron_right, 'Наступний місяць'),
          ),
        ),
        const PopupMenuDivider(),
      ],
    ];
  }

  /// Items for the module actions that do not fit on the bar of a phone.
  List<PopupMenuEntry<String>> _actionItems(BuildContext context) {
    return [
      for (final a in actions)
        PopupMenuItem<String>(
          key: Key('app-menu-action-${a.id}'),
          value: '$_action${a.id}',
          child: withSemanticsId(
            'action:app-menu-action-${a.id}',
            _MenuLine(
              a.icon,
              AppCommands.withKey(context, a.tooltip, a.shownKey),
            ),
          ),
        ),
    ];
  }

  /// «Тема» and «Можливості програми» (F1) at any width, plus the database when
  /// the bar has no room for it: its name, «Ця база» and «Вийти й обрати іншу
  /// базу» (the database menu, [baseMenuEntries], as items).
  List<PopupMenuEntry<String>> _helpItems(
    BuildContext context,
    WidgetRef ref,
    String? base,
  ) {
    final offers = baseMenuOffers(ref);
    return [
      PopupMenuItem<String>(
        key: const Key('app-menu-theme'),
        value: 'theme',
        child: withSemanticsId(
          'action:app-menu-theme',
          const _MenuLine(Icons.palette_outlined, ThemePicker.label),
        ),
      ),
      PopupMenuItem<String>(
        key: const Key('app-menu-help'),
        value: 'help',
        child: withSemanticsId(
          'action:app-menu-help',
          _MenuLine(
            Icons.help_outline,
            AppCommands.withKey(context, 'Можливості програми', ShellKeys.help),
          ),
        ),
      ),
      if (holdsBase && base != null) ...[
        PopupMenuItem<String>(
          key: const Key('app-menu-base'),
          enabled: false,
          child: _MenuLine(Icons.storage_outlined, 'База: $base'),
        ),
        if (offers.admin)
          PopupMenuItem<String>(
            key: const Key('app-menu-base-admin'),
            value: 'base.admin',
            child: withSemanticsId(
              'action:app-menu-base-admin',
              const _MenuLine(Icons.settings_outlined, 'Ця база'),
            ),
          ),
        if (offers.leave)
          PopupMenuItem<String>(
            key: const Key('app-menu-base-leave'),
            value: 'base.leave',
            child: withSemanticsId(
              'action:app-menu-base-leave',
              const _MenuLine(Icons.logout, 'Вийти й обрати іншу базу'),
            ),
          ),
      ],
    ];
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final appMode = ref.watch(systemInfoProvider).value?.isAppMode ?? false;
    // `action:app-menu`: the menu is also reachable on a phone, where it holds
    // the organization, months and help.
    return withSemanticsId(
      'action:app-menu',
      PopupMenuButton<String>(
        key: const Key('app-menu'),
        tooltip: 'Меню',
        icon: const Icon(Icons.more_vert),
        onSelected: (v) {
          if (UserChip.handleUserMenu(context, ref, v)) return;
          if (v.startsWith(_action)) {
            final id = v.substring(_action.length);
            final action = actions.where((a) => a.id == id).firstOrNull;
            if (action != null) runTopBarAction(context, ref, action);
            return;
          }
          if (v.startsWith(_org)) {
            unawaited(
              ref
                  .read(selectedOrganizationIdProvider.notifier)
                  .select(v.substring(_org.length)),
            );
            return;
          }
          final period = ref.read(workingPeriodProvider.notifier);
          switch (v) {
            case 'about':
              unawaited(showAboutProgramDialog(context));
            case 'base.admin':
              context.go(AppRoutes.baseAdmin);
            case 'base.leave':
              unawaited(leaveToOtherBase(context, ref));
            case 'settings':
              context.go(AppRoutes.settings);
            case 'install':
              unawaited(installApp(context, ref.read(pwaInstallProvider)));
            case 'shutdown':
              unawaited(_shutdown(context, ref));
            case 'period.previous':
              unawaited(period.previous());
            case 'period.next':
              unawaited(period.next());
            case 'help':
              onHelp();
            case 'theme':
              unawaited(showThemeSheet(context));
          }
        },
        // The keyboard walks the menu opened by a click too.
        itemBuilder: (_) => [
          ArrowMenu(
            entries: [
              // «virno 0.3.1» and the build: seen without opening anything.
              const PopupMenuItem<String>(
                key: Key('app-menu-version'),
                enabled: false,
                child: ProgramVersionLine(),
              ),
              const PopupMenuDivider(),
              if (phone) ..._phoneItems(ref),
              ..._helpItems(context, ref, ref.read(currentBaseNameProvider)),
              if (phone) ..._actionItems(context),
              const PopupMenuDivider(),
              // A narrow window: the items of the user chip.
              if (ref.read(currentUserProvider) case final user?
                  when UserChip.isCompact(context))
                ...UserChip.userMenuItems(user, header: true),
              const PopupMenuItem(value: 'about', child: Text('Про програму')),
              const PopupMenuItem(
                value: 'settings',
                child: Text('Налаштування'),
              ),
              // Read on opening: the browser may offer the installation
              // later than the page starts.
              if (ref.read(pwaInstallProvider).offer != PwaInstallOffer.none)
                PopupMenuItem(
                  key: const Key('app-menu-install'),
                  value: 'install',
                  child: withSemanticsId(
                    'action:app-menu-install',
                    const Text('Встановити застосунок'),
                  ),
                ),
              if (appMode)
                const PopupMenuItem(
                  value: 'shutdown',
                  child: Text('Завершити роботу'),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

/// An item of `⋮` with an icon.
class _MenuLine extends StatelessWidget {
  const _MenuLine(this.icon, this.label);

  final IconData icon;
  final String label;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      Icon(icon, size: DsSize.iconMd),
      const SizedBox(width: DsSpace.md),
      Flexible(child: Text(label, overflow: TextOverflow.ellipsis)),
    ],
  );
}

class _OrganizationSelector extends ConsumerWidget {
  const _OrganizationSelector();

  /// The minimum width that still shows part of the name beside the two icons.
  static const double _minNamed = 80;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final orgs = ref.watch(organizationsProvider);
    final active = ref.watch(activeOrganizationProvider).value;
    return orgs.when(
      skipLoadingOnReload: true,
      loading: () =>
          const SizedBox(width: 180, child: Text('Завантаження організацій…')),
      error: (e, _) => isNoBaseError(e)
          ? TextButton.icon(
              onPressed: () => context.go(AppRoutes.login),
              icon: const Icon(Icons.storage_outlined),
              label: const Text('Базу не відкрито'),
            )
          : TextButton.icon(
              onPressed: () => ref.invalidate(organizationsProvider),
              icon: Icon(
                Icons.error_outline,
                color: Theme.of(context).colorScheme.error,
              ),
              label: const Text('Організації недоступні — повторити'),
            ),
      data: (list) {
        if (list.isEmpty) {
          return withSemanticsId(
            'action:org-new',
            TextButton.icon(
              onPressed: () => context.go(AppRoutes.setup),
              icon: const Icon(Icons.add_business_outlined),
              label: const Text('Нова організація'),
            ),
          );
        }
        return withSemanticsId(
          'action:org-selector',
          PopupMenuButton<String>(
            key: const Key('org-selector'),
            tooltip: active == null
                ? 'Організація'
                : 'Організація: ${active.name}',
            onSelected: (id) => unawaited(
              ref.read(selectedOrganizationIdProvider.notifier).select(id),
            ),
            // Opens with the current organization highlighted, and the arrow
            // keys move on from it, in a browser too.
            itemBuilder: (_) => [
              ArrowMenu(
                initialValue: active?.id,
                entries: [
                  for (final o in list)
                    PopupMenuItem(value: o.id, child: Text(o.name)),
                ],
              ),
            ],
            // With too little room for even one word of the name (a window
            // about 600 px wide with a dock button), only the icon is shown,
            // with the name in its tooltip, so the bar never overflows.
            borderRadius: BorderRadius.circular(
              DsShape.of(context).radiusControl,
            ),
            child: LayoutBuilder(
              builder: (context, box) => Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 4),
                child: box.maxWidth < _minNamed
                    ? const IconMark(Icons.business_outlined)
                    : Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          const IconMark(Icons.business_outlined),
                          const SizedBox(width: 8),
                          Flexible(
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 280),
                              child: Text(
                                active?.name ?? '—',
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(
                                  fontWeight: DsFontWeight.strong,
                                ),
                              ),
                            ),
                          ),
                          const SizedBox(width: 2),
                          Icon(
                            Icons.expand_more,
                            size: DsSize.iconMd,
                            color: Theme.of(context)
                                .colorScheme
                                .onSurfaceVariant,
                          ),
                        ],
                      ),
              ),
            ),
          ),
        );
      },
    );
  }
}

/// The working period: «‹», the month (opens the month picker), «›» in one
/// block, since the three move the same thing. Without
/// [arrows], only the month is shown (on a phone, where «‹ ›» are items of
/// `⋮`).
class _PeriodSelector extends ConsumerWidget {
  const _PeriodSelector({this.arrows = true});

  final bool arrows;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final period = ref.watch(workingPeriodProvider);
    final notifier = ref.read(workingPeriodProvider.notifier);
    final steps = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (arrows)
          ToolbarIconButton(
            key: const Key('period-previous'),
            tooltip: 'Попередній місяць',
            icon: Icons.chevron_left,
            onPressed: () => unawaited(notifier.previous()),
          ),
        Flexible(
          child: withSemanticsId(
            'action:period-selector',
            TextButton.icon(
              key: const Key('period-selector'),
              onPressed: () async {
                final picked = await showMonthPicker(
                  context,
                  period,
                  today: ref.read(businessTodayProvider),
                );
                if (picked != null) await notifier.set(picked);
              },
              icon: const Icon(Icons.calendar_month_outlined),
              label: Text(period.label, overflow: TextOverflow.ellipsis),
            ),
          ),
        ),
        if (arrows)
          ToolbarIconButton(
            key: const Key('period-next'),
            tooltip: 'Наступний місяць',
            icon: Icons.chevron_right,
            onPressed: () => unawaited(notifier.next()),
          ),
      ],
    );
    if (!arrows) return steps;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surfaceContainer,
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      ),
      child: steps,
    );
  }
}

/// «Чекаємо на завершення операції іншого користувача…»: shown when a call from
/// this window has taken over 2 s and is being repeated because the database is
/// busy with another operation (1009). Nothing otherwise.
class _WaitingNotice extends ConsumerWidget {
  const _WaitingNotice();

  static const text = 'Чекаємо на завершення операції іншого користувача…';

  /// Shown while the database of a call is being upgraded after a program
  /// update.
  static const upgradeText = 'База оновлюється після оновлення програми…';

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (ref.watch(waitingForUpgradeProvider)) {
      return const Flexible(
        child: Padding(
          padding: EdgeInsets.only(left: 12),
          child: StatusPill(
            key: Key('waiting-upgrade'),
            tone: StatusTone.pending,
            icon: Icons.hourglass_top,
            label: upgradeText,
            tooltip:
                '$upgradeText Після оновлення програми сервер оновлює бази '
                'у фоні: ваш запит виконається, щойно оновлення закінчиться',
          ),
        ),
      );
    }
    if (!ref.watch(waitingForOthersProvider)) return const SizedBox.shrink();
    return const Flexible(
      child: Padding(
        padding: EdgeInsets.only(left: 12),
        child: StatusPill(
          key: Key('waiting-others'),
          tone: StatusTone.pending,
          icon: Icons.hourglass_top,
          label: text,
          tooltip:
              '$text Ваш запит виконається, щойно база звільниться: '
              'програма повторює його сама',
        ),
      ),
    );
  }
}

/// The dot of the link with the server: the result of the last poll
/// (`changes.since`).
class _LiveStatusIndicator extends ConsumerWidget {
  const _LiveStatusIndicator();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final status = ref.watch(liveStatusProvider).value ?? LiveStatus.connecting;
    return StatusDot(
      key: const Key('live-status'),
      tone: switch (status) {
        LiveStatus.connected => StatusTone.success,
        LiveStatus.connecting => StatusTone.pending,
        LiveStatus.disconnected => StatusTone.error,
      },
      tooltip: status.label,
    );
  }
}
