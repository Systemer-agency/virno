/// The parts of the frame of the program that stand on the `TopBar`, over the page
/// on the colour of its section.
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
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart' show DialogHost;
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/input_mode/input_mode.dart';
import '../../../core/ui/pwa/pwa_install.dart';
import '../../../core/ui/theme_picker/theme_picker.dart';
import '../../../features/auth/auth_controller.dart';
import '../../../features/auth/user_menu.dart';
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

/// «Пошук і команди» (Ctrl+K) with its words and its key: a field that opens the
/// palette.
class SearchButton extends StatelessWidget {
  const SearchButton({super.key, required this.onPressed});

  final VoidCallback onPressed;

  static const double width = 300;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final touch = InputModeScope.of(context) == InputMode.touch;
    return withSemanticsId(
      'action:palette-button',
      SizedBox(
        width: width,
        child: TextButton(
          key: const Key('palette-button'),
          onPressed: onPressed,
          child: Row(
            children: [
              const Icon(DsIcons.search, size: DsSize.iconMd),
              const SizedBox(width: DsSpace.md),
              Expanded(
                child: Text(
                  'Пошук і команди',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: scheme.onSurfaceVariant,
                    fontWeight: DsFontWeight.regular,
                  ),
                ),
              ),
              if (!touch)
                KeyCap(
                  AppCommands.hint(ShellKeys.palette),
                  color: scheme.onSurface,
                ),
            ],
          ),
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
///
/// A dock that has its own button on the page ([aside]) needs none on the bar:
/// only the button over the dialogs is left, at the end of the search.
class DockButton extends ConsumerStatefulWidget {
  const DockButton({
    super.key,
    required this.action,
    this.color,
    this.aside = false,
  });

  final TopBarAction action;

  /// The colour of the icon on the top bar; the theme's one without it.
  final Color? color;

  final bool aside;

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
          targetAnchor: widget.aside ? Alignment.centerLeft : Alignment.topLeft,
          followerAnchor: widget.aside
              ? Alignment.centerRight
              : Alignment.topLeft,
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
    before: widget.aside ? DsSize.barTile : 0,
    child: CompositedTransformTarget(
      link: _link,
      child: widget.aside
          ? const SizedBox.shrink()
          : _button(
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
  const FloatsOverDialogs({super.key, required this.child, this.before = 0});

  final Widget child;

  /// How far before [child] the button over the dialogs starts.
  final double before;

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
      width: window.size.width - at.dx + widget.before,
      bottom: at.dy + box.size.height,
    ));
  }

  @override
  Widget build(BuildContext context) {
    WidgetsBinding.instance.addPostFrameCallback((_) => _measure());
    return widget.child;
  }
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
    this.holdsMonths = false,
    this.hasPeriod = false,
    required this.onHelp,
    this.actions = const [],
  });

  final bool phone;

  /// «Попередній місяць» and «Наступний місяць» are menu items because the bar has
  /// no room for the arrows of the period (always so on a [phone]).
  final bool holdsMonths;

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
      if (base != null) ...[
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
        padding: EdgeInsets.zero,
        onSelected: (v) {
          if (UserMenu.handle(context, ref, v)) return;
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
              if (ref.read(currentUserProvider) case final user?)
                ...UserMenu.items(user),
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
  const OrganizationSelector({super.key});

  /// The minimum width that still shows part of the name beside the two icons.
  static const double _minNamed = 80;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final orgs = ref.watch(organizationsProvider);
    final active = ref.watch(activeOrganizationProvider).value;
    final ink = Theme.of(context).colorScheme.onSurface;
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
            child: LayoutBuilder(
              builder: (context, box) => _named(
                context,
                box.maxWidth < _minNamed ? null : active?.name ?? '—',
              ),
            ),
          ),
        );
      },
    );
  }

  /// The tile of the organization; its picture alone where a name has no room.
  Widget _named(BuildContext context, String? name) {
    final scheme = Theme.of(context).colorScheme;
    final edge = DsShape.of(context).tileSide(scheme);
    return Ink(
      height: DsButtonStyle.heightOfBar(context),
      decoration: ShapeDecoration(
        color: scheme.secondaryContainer,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(
            DsShape.of(context).radiusControl,
          ),
          side: edge,
        ),
      ),
      // An Ink adds the width of its line to the room around its content.
      padding: EdgeInsets.symmetric(horizontal: DsSpace.lg - 2 - edge.width),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          GlassIcon(GlassIcons.company, size: _picture),
          if (name != null) ...[
            const SizedBox(width: DsSpace.md),
            Flexible(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 300),
                child: Text(
                  name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: DsText.body(context)
                      .copyWith(fontWeight: DsFontWeight.strong),
                ),
              ),
            ),
            const SizedBox(width: DsSpace.sm),
            Icon(
              DsIcons.chevronDown,
              size: DsSize.iconSm,
              color: scheme.onSurface,
            ),
          ],
        ],
      ),
    );
  }

  static const double _picture = 28;
}

/// The working period («Березень 2026»): a click opens the months, the arrows
/// beside it go one month back and forward. One tile of the bar.
class PeriodSelector extends ConsumerWidget {
  const PeriodSelector({super.key, this.arrows = true});

  /// Whether the arrows stand beside the month; without them the months are items
  /// of `⋮`.
  final bool arrows;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final period = ref.watch(workingPeriodProvider);
    final notifier = ref.read(workingPeriodProvider.notifier);
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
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
      TextButton(
        key: const Key('period-selector'),
        style: DsButtonStyle.bare(arrows ? DsSpace.sm : DsSpace.lg),
        onPressed: () => unawaited(pick()),
        child: _Turning(
          text: period.label,
          style: DsText.body(
            context,
          ).copyWith(color: scheme.onSurface, fontWeight: DsFontWeight.strong),
        ),
      ),
    );
    Widget step(Key key, String tip, IconData icon, VoidCallback go) =>
        ToolbarIconButton(key: key, tooltip: tip, icon: icon, onPressed: go);
    return Material(
      color: scheme.secondaryContainer,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(shape.radiusControl),
        side: shape.tileSide(scheme),
      ),
      clipBehavior: Clip.antiAlias,
      child: DsButtonStyle.bareIcons(
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (arrows)
              step(
                const Key('period-previous'),
                'Попередній місяць',
                DsIcons.chevronLeft,
                () => unawaited(notifier.previous()),
              ),
            Flexible(child: month),
            if (arrows)
              step(
                const Key('period-next'),
                'Наступний місяць',
                DsIcons.chevronRight,
                () => unawaited(notifier.next()),
              ),
          ],
        ),
      ),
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
  const WaitingNotice({super.key});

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

/// The dot that says the server does not answer, by the last poll
/// (`changes.since`). A connection that is there says nothing.
class LiveStatusIndicator extends ConsumerWidget {
  const LiveStatusIndicator({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final status = ref.watch(liveStatusProvider).value ?? LiveStatus.connecting;
    if (status != LiveStatus.disconnected) return const SizedBox.shrink();
    return StatusDot(
      key: const Key('live-status'),
      tone: StatusTone.error,
      tooltip: status.label,
      color: Theme.of(context).colorScheme.error,
    );
  }
}
