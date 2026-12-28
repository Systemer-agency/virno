import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/modules/active_modules.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart' show DialogHost;
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/compact_window.dart';
import '../../../core/ui/theme_picker/theme_picker.dart';
import '../../../features/bases/bases_api.dart';
import '../../../features/bug_report/bug_report_scope.dart';
import 'bar_parts.dart';
import 'update_mark/update_mark.dart';
import '../../routes.dart';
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
/// phone, a bar narrower than [roomyWidth] (600–676 px beside the icon panel)
/// also moves the database into `⋮`, and the narrowest one (up to 640 px) the
/// «‹ ›» of the period. The keys are the same at any width.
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
    this.menuBeside = false,
  });

  final VoidCallback onOpenPalette;

  /// «Можливості програми» for the current place.
  final VoidCallback? onHelp;

  /// «☰»: opens the side menu that is hidden in a phone-sized window
  /// (`nav-menu`), or slides the whole menu out from the strip of icons beside
  /// the page (`nav-expand`, [menuBeside]); `null` if there is no menu, and then
  /// there is no button.
  final VoidCallback? onOpenMenu;

  /// Whether the strip of icons stands beside the page.
  final bool menuBeside;

  /// From this bar width, plus [actionWidth] for every module action, the bar
  /// shows the database and search with their labels; a narrower bar shows them
  /// as icons, as in a narrow window. Otherwise the labels would leave the
  /// organization no room for its name. Measured with the test font, which is
  /// wider than the client font: the name stays from 996 px.
  static const double labelledWidth = 1000;

  /// The width that «☰» takes beside the strip of icons.
  static const double menuWidth = 38;

  /// The width that one module action takes on the bar.
  static const double actionWidth = 34;

  /// Below this bar width (plus [actionWidth] for every module action and
  /// [menuWidth] for «☰»), the bar of a window that is not a phone moves the
  /// database into `⋮`, as a phone does. Otherwise, in a 600–640 px window with
  /// the icon panel beside the page, the narrow bar overflows and the
  /// organization selector shrinks to nothing. Measured with the test font: the
  /// organization keeps its name beside the database from 524 px, with the
  /// buttons side by side ([gaps]).
  static const double roomyWidth = 530;

  /// The room between the buttons of the bar: one narrower than [roomyWidth]
  /// and these gaps gives it to the name of the organization.
  static const double gaps = 16;

  /// The side of an icon button of a narrow bar: smaller than a button of a
  /// page, so the organization keeps its name beside the period.
  static const double narrowButton = DsSize.compactButton;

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

  /// [child] with icon buttons of the side [side], or of the bar for `null`.
  /// Always the same widgets, so a resize keeps the state of the buttons.
  Widget _iconSize(double? side, Widget child) => Builder(
    builder: (context) {
      final style = IconButtonTheme.of(context).style;
      return IconButtonTheme(
        data: IconButtonThemeData(
          style: side == null
              ? style
              : style?.copyWith(
                  minimumSize: WidgetStatePropertyAll(Size.square(side)),
                ),
        ),
        child: child,
      );
    },
  );

  Widget _bar(
    BuildContext context,
    WidgetRef ref, {
    required double room,
    required List<TopBarAction> actions,
    required bool hasPeriod,
  }) {
    final colors = DsColors.of(context);
    // The bar has the ground of the side panel: its buttons are told their
    // colour, and the menus they open keep the theme of the page.
    final ink = colors.navForeground;
    final width = MediaQuery.sizeOf(context).width;
    final phone = DsBreakpoint.isPhone(width);
    final extra = actions.length * actionWidth + (menuBeside ? menuWidth : 0);
    final narrow =
        DsBreakpoint.isNarrow(width) ||
        CompactWindow.of(context) ||
        room < labelledWidth + extra;
    // The database is an item of `⋮` on a phone, and on a bar too tight to fit
    // it beside the organization and the period.
    final tight = phone || room < roomyWidth + extra;
    // «☰» of the narrowest window with the strip of icons takes the room of the
    // arrows of the period, so the organization keeps its name.
    final cramped =
        !phone &&
        menuBeside &&
        room < roomyWidth + actions.length * actionWidth;
    final dense = !phone && room < roomyWidth + gaps + extra;
    final gap = dense ? 0.0 : DsSpace.xs;
    void help() =>
        onHelp == null ? context.go(AppRoutes.helpRoot) : onHelp!.call();
    return ColoredBox(
      color: colors.topBarBackground,
      child: SizedBox(
        height: DsSize.topBar,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
          child: DsButtonStyle.inBar(
            context,
            _iconSize(
              narrow ? narrowButton : null,
              DsButtonStyle.onNav(
                child: Row(
                  children: [
                    if (onOpenMenu case final open?) ...[
                      ToolbarIconButton(
                        key: Key(menuBeside ? 'nav-expand' : 'nav-menu'),
                        tooltip: menuBeside ? 'Розгорнути меню' : 'Розділи',
                        icon: DsIcons.menu,
                        color: ink,
                        onPressed: open,
                      ),
                      SizedBox(width: gap),
                    ],
                    if (!tight) ...[
                      BaseButton(iconOnly: narrow),
                      SizedBox(width: gap),
                    ],
                    // This part gets all the free width, so the buttons after it stay at
                    // the right edge at any window width. With a loose `Flexible` next to
                    // a `Spacer`, the unused share would stay empty at the end of the
                    // bar.
                    Expanded(
                      child: Row(
                        children: [
                          if (!phone) ...[
                            const Flexible(child: OrganizationSelector()),
                            SizedBox(width: dense ? DsSpace.xs : DsSpace.lg),
                          ],
                          if (hasPeriod)
                            phone
                                ? const Flexible(
                                    child: PeriodSelector(arrows: false),
                                  )
                                : PeriodSelector(arrows: !cramped),
                          const WaitingNotice(),
                        ],
                      ),
                    ),
                    const LiveStatusIndicator(),
                    const SizedBox(width: 8),
                    if (narrow)
                      ToolbarIconButton(
                        key: const Key('palette-button'),
                        tooltip: AppCommands.withKey(
                          context,
                          'Пошук і команди',
                          ShellKeys.palette,
                        ),
                        icon: DsIcons.search,
                        color: ink,
                        onPressed: onOpenPalette,
                      )
                    else
                      SearchButton(onPressed: onOpenPalette),
                    SizedBox(width: gap),
                    for (final action in actions)
                      if (action.dock != null)
                        DockButton(action: action, color: ink)
                      else if (!phone)
                        ToolbarIconButton(
                          key: Key('top-bar-${action.id}'),
                          tooltip: AppCommands.withKey(
                            context,
                            action.tooltip,
                            action.shownKey,
                          ),
                          icon: action.icon,
                          color: ink,
                          onPressed: () =>
                              runTopBarAction(context, ref, action),
                        ),
                    // A newer version of a build for download: opens «Про програму».
                    UpdateMark(color: ink),
                    BugReportAnchor(
                      child: FloatsOverDialogs(
                        child: ToolbarIconButton(
                          key: const Key('bug-report-button'),
                          tooltip: AppCommands.withKey(
                            context,
                            'Повідомити про проблему',
                            BugReportScope.activator,
                          ),
                          icon: DsIcons.bug,
                          color: ink,
                          onPressed: () =>
                              unawaited(openBugReport(context, ref)),
                        ),
                      ),
                    ),
                    AppMenuButton(
                      phone: phone,
                      dense: narrow && !phone,
                      color: ink,
                      holdsBase: tight,
                      holdsMonths: cramped,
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
              ),
            ),
            compact: narrow,
          ),
        ),
      ),
    );
  }
}
