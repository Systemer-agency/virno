/// The parts of the frame of the program that stand on the `TopBar` of a narrow
/// window and, in a wide one, in the side panel (`SidePanelHead`,
/// `SidePanelFoot`) and in the corner of the page (`PageTools`). With `onPanel` a
/// part takes the colours of the panel and its whole width.
library;

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/config/server_config.dart';
import '../../../core/local_backend/local_backend.dart';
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
import '../../../core/ui/pwa/pwa_install.dart';
import '../../../core/ui/theme_picker/theme_picker.dart';
import '../../../features/auth/auth_controller.dart';
import '../../../features/auth/user_chip.dart';
import '../../../features/bases/base_session.dart';
import '../../../features/bases/bases_api.dart';
import '../../../features/bases/other_sessions.dart';
import '../../../features/sections/sections_provider.dart';
import '../../../features/support_desk/desk.dart';
import '../../../features/support_desk/desk_panel.dart';
import 'about_dialog/about_dialog.dart';
import '../../routes.dart';
import '../shell_dock_area/shell_dock_area.dart';
import '../shell_keys.dart';
import '../shell_slots.dart';

/// A field of the side panel: a button that shows a value and opens a choice.
class _PanelField extends StatelessWidget {
  const _PanelField({
    super.key,
    required this.onPressed,
    required this.child,
    this.filled = true,
    this.height = fieldHeight,
    this.padding = const EdgeInsets.symmetric(horizontal: DsSpace.md),
  });

  final VoidCallback? onPressed;
  final Widget child;
  final bool filled;
  final double height;
  final EdgeInsetsGeometry padding;

  static const double fieldHeight = 34;

  @override
  Widget build(BuildContext context) => TextButton(
    onPressed: onPressed,
    style: DsButtonStyle.panel(
      DsColors.of(context),
      radius: DsShape.of(context).radiusControl,
      height: height,
      padding: padding,
      filled: filled,
    ),
    child: child,
  );
}

/// «Пошук і команди» with its key: a button that looks like the field it opens.
class SearchButton extends StatelessWidget {
  const SearchButton({
    super.key,
    required this.onPressed,
    this.onPanel = false,
  });

  final VoidCallback onPressed;
  final bool onPanel;

  @override
  Widget build(BuildContext context) {
    final muted = DsColors.of(context).navMuted;
    final touch = InputModeScope.of(context) == InputMode.touch;
    final icon = Icon(DsIcons.search, size: DsSize.iconMd, color: muted);
    final label = Text(
      'Пошук і команди',
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(color: muted),
    );
    // A finger has no keys.
    final cap = touch
        ? null
        : KeyCap(AppCommands.hint(ShellKeys.palette), color: muted);
    return withSemanticsId(
      'action:palette-button',
      _PanelField(
        key: const Key('palette-button'),
        onPressed: onPressed,
        child: Row(
          mainAxisSize: onPanel ? MainAxisSize.max : MainAxisSize.min,
          children: [
            icon,
            const SizedBox(width: DsSpace.md),
            if (onPanel) Expanded(child: label) else label,
            if (cap != null && !onPanel) const SizedBox(width: DsSpace.lg),
            ?cap,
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
class DockButton extends ConsumerStatefulWidget {
  const DockButton({super.key, required this.action, this.color});

  final TopBarAction action;

  /// The colour of the icon on the top bar; the theme's one without it.
  final Color? color;

  @override
  ConsumerState<DockButton> createState() => _DockButtonState();
}

class _DockButtonState extends ConsumerState<DockButton> {
  final _link = LayerLink();

  /// The button over the dialogs, while one is open.
  OverlayEntry? _over;

  /// The size of the icon buttons where this button stands (lower in a bar of
  /// buttons, [DsButtonStyle.inBar]). The button over the dialogs is outside
  /// the bar and takes it from here, so both have the same box.
  IconButtonThemeData? _size;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final size = IconButtonTheme.of(context);
    if (size == _size) return;
    _size = size;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _over?.markNeedsBuild(),
    );
  }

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
              borderRadius: BorderRadius.circular(
                DsShape.of(context).radiusControl,
              ),
            ),
            // On the ground of the page, not of the bar.
            child: IconButtonTheme(
              data: _size ?? IconButtonTheme.of(context),
              child: _button(
                context,
                Key('dialog-top-bar-${widget.action.id}'),
                // Outside the dialog: Tab from its last control would go to the
                // button, and the dialog would take the focus back onto
                // nothing. The mouse, a tap, a screen reader and the key of the
                // dock still reach it.
                inTabOrder: false,
              ),
            ),
          ),
        ),
      ),
    ],
  );

  Widget _button(
    BuildContext context,
    Key key, {
    Color? color,
    bool inTabOrder = true,
  }) {
    final action = widget.action;
    final mark = action.mark;
    return ToolbarIconButton(
      key: key,
      tooltip: AppCommands.withKey(context, action.tooltip, action.shownKey),
      onPressed: () => runTopBarAction(this.context, ref, action),
      icon: action.icon,
      color: color,
      inTabOrder: inTabOrder,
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
  Widget build(BuildContext context) => FloatsOverDialogs(
    child: CompositedTransformTarget(
      link: _link,
      child: _button(
        context,
        Key('top-bar-${widget.action.id}'),
        color: widget.color,
      ),
    ),
  );
}

/// A bar button that stays available over dialogs: after every layout it
/// reports to [DialogHost.reserveTopEnd] how far its left edge is from the
/// right edge of the window.
class FloatsOverDialogs extends StatefulWidget {
  const FloatsOverDialogs({super.key, required this.child});

  final Widget child;

  @override
  State<FloatsOverDialogs> createState() => _FloatsOverDialogsState();
}

class _FloatsOverDialogsState extends State<FloatsOverDialogs> {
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
      icon: DsIcons.database,
    ),
    if (admin)
      ActionMenuEntry(
        id: 'base-menu-admin',
        label: 'Ця база',
        icon: DsIcons.settings,
        hint: 'Перейменувати, копія, резервні копії, скидання',
        dividerBefore: true,
        onPressed: () => context.go(AppRoutes.baseAdmin),
      ),
    if (leave)
      ActionMenuEntry(
        id: 'base-menu-leave',
        label: 'Вийти й обрати іншу базу',
        icon: DsIcons.logOut,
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
class BaseButton extends ConsumerWidget {
  const BaseButton({super.key, this.iconOnly = false, this.onPanel = false});

  final bool iconOnly;

  /// The small line under the name of the organization in the side panel.
  final bool onPanel;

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
    final colors = DsColors.of(context);
    if (iconOnly) {
      return withSemanticsId(
        'action:base-button',
        Builder(
          builder: (context) => ToolbarIconButton(
            key: const Key('base-button'),
            tooltip: tip,
            icon: DsIcons.database,
            color: colors.navForeground,
            onPressed: () => _open(context, ref, name),
          ),
        ),
      );
    }
    if (onPanel) {
      return withSemanticsId(
        'action:base-button',
        Tooltip(
          message: tip,
          child: Builder(
            builder: (context) => _PanelField(
              key: const Key('base-button'),
              filled: false,
              height: 22,
              padding: const EdgeInsets.symmetric(horizontal: DsSpace.xs),
              onPressed: () => _open(context, ref, name),
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                child: Text(
                  name == null ? 'База' : 'База: $name',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: DsText.caption(context)
                      .copyWith(color: colors.navMuted),
                ),
              ),
            ),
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
            icon: const Icon(DsIcons.database),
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
class AppMenuButton extends ConsumerWidget {
  const AppMenuButton({
    super.key,
    this.phone = false,
    this.dense = false,
    this.color,
    this.holdsUser = true,
    this.holdsBase = false,
    this.holdsMonths = false,
    this.hasPeriod = false,
    required this.onHelp,
    this.actions = const [],
  });

  final bool phone;

  /// The button is as small as the icons of a narrow bar
  /// ([DsSize.compactButton]).
  final bool dense;

  /// The colour of the icon on the top bar; the theme's one without it.
  final Color? color;

  /// The database is a menu item because the bar has no room for it (always so
  /// on a [phone]).
  final bool holdsBase;

  /// «Попередній місяць» and «Наступний місяць» are menu items because the bar has
  /// no room for the arrows of the period (always so on a [phone]).
  final bool holdsMonths;

  /// The items of the user are here in a window without the side panel; `false`
  /// where the panel shows them at its foot (`UserChip`).
  final bool holdsUser;

  /// The bar has a working period: its months are items here if [holdsMonths].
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

  /// The items of a phone's menu the bar has no room for: the organizations.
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
    ];
  }

  /// The months of a bar without the arrows of the period.
  List<PopupMenuEntry<String>> _monthItems() {
    return [
      if (hasPeriod) ...[
        PopupMenuItem<String>(
          key: const Key('app-menu-period-previous'),
          value: 'period.previous',
          child: withSemanticsId(
            'action:app-menu-period-previous',
            const _MenuLine(DsIcons.chevronLeft, 'Попередній місяць'),
          ),
        ),
        PopupMenuItem<String>(
          key: const Key('app-menu-period-next'),
          value: 'period.next',
          child: withSemanticsId(
            'action:app-menu-period-next',
            const _MenuLine(DsIcons.chevronRight, 'Наступний місяць'),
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

  /// «Тема», «Можливості програми» (F1) and «Підтримка» at any width, plus the
  /// database when the bar has no room for it: its name, «Ця база» and «Вийти й
  /// обрати іншу базу» (the database menu, [baseMenuEntries], as items).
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
          const _MenuLine(DsIcons.theme, ThemePicker.label),
        ),
      ),
      PopupMenuItem<String>(
        key: const Key('app-menu-help'),
        value: 'help',
        child: withSemanticsId(
          'action:app-menu-help',
          _MenuLine(
            DsIcons.help,
            AppCommands.withKey(context, 'Можливості програми', ShellKeys.help),
          ),
        ),
      ),
      // Only a hosted server that names its support page.
      if (ref.read(supportPageProvider) != null)
        PopupMenuItem<String>(
          key: const Key('app-menu-support'),
          value: 'support',
          child: withSemanticsId(
            'action:app-menu-support',
            const _MenuLine(DsIcons.chat, supportTitle),
          ),
        ),
      if (holdsBase && base != null) ...[
        PopupMenuItem<String>(
          key: const Key('app-menu-base'),
          enabled: false,
          child: _MenuLine(DsIcons.database, 'База: $base'),
        ),
        if (offers.admin)
          PopupMenuItem<String>(
            key: const Key('app-menu-base-admin'),
            value: 'base.admin',
            child: withSemanticsId(
              'action:app-menu-base-admin',
              const _MenuLine(DsIcons.settings, 'Ця база'),
            ),
          ),
        if (offers.leave)
          PopupMenuItem<String>(
            key: const Key('app-menu-base-leave'),
            value: 'base.leave',
            child: withSemanticsId(
              'action:app-menu-base-leave',
              const _MenuLine(DsIcons.logOut, 'Вийти й обрати іншу базу'),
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
        icon: const Icon(DsIcons.moreVertical),
        // As wide as the icon buttons beside it, which are smaller there.
        padding: EdgeInsets.all(dense ? DsSpace.xs : DsSpace.md),
        iconColor: color ?? Theme.of(context).colorScheme.onSurfaceVariant,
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
            case 'support':
              unawaited(ref.read(supportDeskProvider).open(context));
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
              if (phone || holdsMonths) ..._monthItems(),
              ..._helpItems(context, ref, ref.read(currentBaseNameProvider)),
              if (phone) ..._actionItems(context),
              const PopupMenuDivider(),
              // A narrow window: the items of the user chip.
              if (ref.read(currentUserProvider) case final user? when holdsUser)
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

class OrganizationSelector extends ConsumerWidget {
  const OrganizationSelector({super.key, this.onPanel = false});

  /// The heading of the side panel: the name in strong letters over its whole
  /// width.
  final bool onPanel;

  /// The minimum width that still shows part of the name beside the two icons.
  static const double _minNamed = 80;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final orgs = ref.watch(organizationsProvider);
    final active = ref.watch(activeOrganizationProvider).value;
    final ink = DsColors.of(context).navForeground;
    return orgs.when(
      skipLoadingOnReload: true,
      loading: () => SizedBox(
        width: 180,
        child: Text('Завантаження організацій…', style: TextStyle(color: ink)),
      ),
      error: (e, _) => isNoBaseError(e)
          ? TextButton.icon(
              onPressed: () => context.go(AppRoutes.login),
              icon: const Icon(DsIcons.database),
              label: const Text('Базу не відкрито'),
            )
          : TextButton.icon(
              onPressed: () => ref.invalidate(organizationsProvider),
              icon: const Icon(DsIcons.error),
              label: const Text('Організації недоступні — повторити'),
            ),
      data: (list) {
        if (list.isEmpty) {
          return withSemanticsId(
            'action:org-new',
            TextButton.icon(
              onPressed: () => context.go(AppRoutes.setup),
              icon: const Icon(DsIcons.companyAdd),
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
            child: onPanel
                ? _named(context, active?.name)
                : LayoutBuilder(
                    builder: (context, box) => Padding(
                      padding: const EdgeInsets.all(DsSpace.xs),
                      child: box.maxWidth < _minNamed
                          ? Icon(
                              DsIcons.company,
                              size: DsSize.iconLg,
                              color: ink,
                            )
                          : ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 340),
                              child: _named(context, active?.name),
                            ),
                    ),
                  ),
          ),
        );
      },
    );
  }

  /// The name with the mark of a choice after it.
  Widget _named(BuildContext context, String? name) => Padding(
    padding: onPanel
        ? const EdgeInsets.symmetric(
            horizontal: DsSpace.xs,
            vertical: DsSpace.xxs,
          )
        : EdgeInsets.zero,
    child: Row(
      mainAxisSize: onPanel ? MainAxisSize.max : MainAxisSize.min,
      children: [
        if (!onPanel) ...[
          Icon(
            DsIcons.company,
            size: DsSize.iconMd,
            color: DsColors.of(context).navForeground,
          ),
          const SizedBox(width: DsSpace.md),
        ],
        Flexible(
          fit: onPanel ? FlexFit.tight : FlexFit.loose,
          child: Text(
            name ?? '—',
            maxLines: onPanel ? 2 : 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              color: DsColors.of(context).navForeground,
              fontWeight: DsFontWeight.strong,
            ),
          ),
        ),
        const SizedBox(width: DsSpace.xxs),
        Icon(
          DsIcons.chevronDown,
          size: DsSize.iconSm,
          color: DsColors.of(context).navMuted,
        ),
      ],
    ),
  );
}

/// The working period: «‹», the month (opens the month picker), «›» in one
/// block, since the three move the same thing. Without
/// [arrows], only the month is shown (on a phone, where «‹ ›» are items of
/// `⋮`).
class PeriodSelector extends ConsumerWidget {
  const PeriodSelector({super.key, this.arrows = true, this.onPanel = false});

  final bool arrows;
  final bool onPanel;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final period = ref.watch(workingPeriodProvider);
    final notifier = ref.read(workingPeriodProvider.notifier);
    final colors = DsColors.of(context);
    final ink = colors.navForeground;
    Future<void> pick() async {
      final picked = await showMonthPicker(
        context,
        period,
        today: ref.read(businessTodayProvider),
      );
      if (picked != null) await notifier.set(picked);
    }

    final month = withSemanticsId(
      'action:period-selector',
      onPanel
          ? _PanelField(
              key: const Key('period-selector'),
              filled: false,
              onPressed: () => unawaited(pick()),
              child: Center(
                child: _Turning(
                  text: period.label,
                  style: TextStyle(color: ink, fontWeight: DsFontWeight.strong),
                ),
              ),
            )
          : TextButton.icon(
              key: const Key('period-selector'),
              onPressed: () => unawaited(pick()),
              // Between ‹ and › a month needs no icon, and the organization
              // beside it gets the room for its name.
              icon: arrows ? null : const Icon(DsIcons.calendarMonth),
              label: Text(period.label, overflow: TextOverflow.ellipsis),
            ),
    );
    final steps = Row(
      mainAxisSize: onPanel ? MainAxisSize.max : MainAxisSize.min,
      children: [
        if (arrows)
          ToolbarIconButton(
            key: const Key('period-previous'),
            tooltip: 'Попередній місяць',
            icon: DsIcons.chevronLeft,
            color: ink,
            dense: onPanel,
            onPressed: () => unawaited(notifier.previous()),
          ),
        if (onPanel) Expanded(child: month) else Flexible(child: month),
        if (arrows)
          ToolbarIconButton(
            key: const Key('period-next'),
            tooltip: 'Наступний місяць',
            icon: DsIcons.chevronRight,
            color: ink,
            dense: onPanel,
            onPressed: () => unawaited(notifier.next()),
          ),
      ],
    );
    if (!arrows) return steps;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: colors.navField,
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      ),
      child: onPanel
          ? Padding(
              padding: const EdgeInsets.symmetric(horizontal: DsSpace.xs),
              child: steps,
            )
          : steps,
    );
  }
}

/// A value that has just changed: the new one appears where the old one was, a
/// short fade. With system animations off it is there at once.
class _Turning extends StatelessWidget {
  const _Turning({required this.text, required this.style});

  final String text;
  final TextStyle style;

  @override
  Widget build(BuildContext context) => AnimatedSwitcher(
    duration: DsMotion.of(context, DsDuration.blockIn),
    switchInCurve: DsMotion.standard,
    switchOutCurve: DsMotion.standard,
    child: Text(
      text,
      key: ValueKey(text),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: style,
    ),
  );
}

/// «Чекаємо на завершення операції іншого користувача…»: shown when a call from
/// this window has taken over 2 s and is being repeated because the database is
/// busy with another operation (1009). Nothing otherwise.
class WaitingNotice extends ConsumerWidget {
  const WaitingNotice({super.key, this.onPanel = false});

  /// The words whole, over the bottom line of the side panel.
  final bool onPanel;

  static const text = 'Чекаємо на завершення операції іншого користувача…';

  /// Shown while the database of a call is being upgraded after a program
  /// update.
  static const upgradeText = 'База оновлюється після оновлення програми…';

  /// What becomes of the call that waits (the tooltip of the notice).
  static const _tip =
      '$text Ваш запит виконається, щойно база звільниться: '
      'програма повторює його сама';
  static const _upgradeTip =
      '$upgradeText Після оновлення програми сервер оновлює бази '
      'у фоні: ваш запит виконається, щойно оновлення закінчиться';

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final upgrade = ref.watch(waitingForUpgradeProvider);
    if (onPanel) {
      if (!upgrade && !ref.watch(waitingForOthersProvider)) {
        return const SizedBox.shrink();
      }
      final words = upgrade ? upgradeText : text;
      return withSemanticsId(
        upgrade ? 'status:waiting-upgrade' : 'status:waiting-others',
        PanelNote(
          key: Key(upgrade ? 'waiting-upgrade' : 'waiting-others'),
          icon: DsIcons.hourglass,
          text: words,
          tooltip: upgrade ? _upgradeTip : _tip,
        ),
      );
    }
    if (upgrade) {
      return const Flexible(
        child: Padding(
          padding: EdgeInsets.only(left: 12),
          child: StatusPill(
            key: Key('waiting-upgrade'),
            tone: StatusTone.pending,
            icon: DsIcons.hourglass,
            label: upgradeText,
            tooltip: _upgradeTip,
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
          icon: DsIcons.hourglass,
          label: text,
          tooltip: _tip,
        ),
      ),
    );
  }
}

/// A line about what the program does now, over the foot of the side panel: an
/// icon and the words in full, on as many lines as they take.
class PanelNote extends StatelessWidget {
  const PanelNote({
    super.key,
    required this.icon,
    required this.text,
    this.tooltip,
  });

  final IconData icon;
  final String text;
  final String? tooltip;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    return Tooltip(
      message: tooltip ?? '',
      child: Container(
        padding: const EdgeInsets.all(DsSpace.lg),
        color: colors.navField,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(icon, size: DsSize.iconMd, color: colors.navForeground),
            const SizedBox(width: DsSpace.md),
            Expanded(
              child: Text(
                text,
                style: DsText.caption(context)
                    .copyWith(color: colors.navForeground),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// The dot of the link with the server: the result of the last poll
/// (`changes.since`).
class LiveStatusIndicator extends ConsumerWidget {
  const LiveStatusIndicator({super.key});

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
      // The bar and the panel are ink in most themes: a connection that is there
      // stays quiet, a lost one is as light as the text.
      color: switch (status) {
        LiveStatus.connected ||
        LiveStatus.connecting => DsColors.of(context).navDivider,
        LiveStatus.disconnected => DsColors.of(context).navForeground,
      },
    );
  }
}
