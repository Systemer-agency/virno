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

/// The bar over the page, on the colour of its section: the organization → the
/// working period → «Чекаємо на завершення операції іншого користувача…» while a
/// call waits for the database → the link with the server → «Пошук і команди»
/// (Ctrl+K) → module actions (`shell.topBarAction`, none unless a module adds
/// one) → «Повідомити про проблему» (Ctrl+Shift+B) → the `⋮` menu. Each one is a
/// tile.
///
/// The database, the user, «Тема» ([showThemeSheet]) and «Можливості програми»
/// (F1) are items of `⋮` at any width.
///
/// A bar narrower than [labelledWidth] shows the search as an icon; one narrower
/// than [roomyWidth] has smaller tiles and keeps the arrows of the period in
/// `⋮`. A phone (`DsBreakpoint.isPhone`) has the logo or, held sideways, «☰»
/// ([onOpenMenu]) with the search, then the period, the link, the module dock
/// buttons, the bug report and `⋮`; the organization and the other module actions
/// are items of `⋮` there. The keys are the same at any width.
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
    this.searches = true,
  });

  final VoidCallback onOpenPalette;

  /// «Можливості програми» for the current place.
  final VoidCallback? onHelp;

  /// «☰»: opens the side menu that is hidden in a phone-sized window
  /// (`nav-menu`); `null` when the menu stands beside the page or there is none,
  /// and then there is no button.
  final VoidCallback? onOpenMenu;

  /// Whether the search is here: the bar of a phone has it under the page.
  final bool searches;

  /// From this bar width, plus [actionWidth] for every module action, the bar
  /// shows the search with its words; a narrower bar shows its icon, so the
  /// organization keeps the room for its name.
  static const double labelledWidth = 940;

  /// The width that one module action takes on the bar.
  static const double actionWidth = 56;

  /// Below this bar width (plus [actionWidth] for every module action) the tiles
  /// are smaller and the arrows of the period are items of `⋮`.
  static const double roomyWidth = 640;

  /// The height of the logo on the bar of a phone, and the room that holds it
  /// beside the month: the word is never less than 72 px wide.
  static const double _logo = 26;
  static const double logoRoom = 360;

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
    final phone = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
    final extra = actions.length * actionWidth;
    final labelled =
        !phone && !CompactWindow.of(context) && room >= labelledWidth + extra;
    final cramped = phone || room < roomyWidth + extra;
    final gap = cramped ? DsSpace.sm : DsSpace.md + DsSpace.xxs;
    // A low window keeps its height for the page.
    final window = MediaQuery.sizeOf(context);
    // A phone held sideways too, but its tiles stay as large as a finger needs.
    final aside = DsBreakpoint.isPhoneAside(window);
    final low = DsBreakpoint.isLowWindow(window) || aside;
    final side = low && !aside
        ? DsSize.barTileLow
        : cramped || aside
        ? DsSize.barTileDense
        : DsSize.barTile;
    void help() =>
        onHelp == null ? context.go(AppRoutes.helpRoot) : onHelp!.call();
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: cramped ? DsSpace.xl : DsPage.gutter,
      ),
      child: SizedBox(
        height: low ? DsSize.topBarLow : DsSize.topBar,
        child: Align(
          alignment: Alignment.bottomCenter,
          child: DsButtonStyle.onTopBar(
            side: side,
            child: Row(
              children: [
                if (onOpenMenu case final open?) ...[
                  ToolbarIconButton(
                    key: const Key('nav-menu'),
                    tooltip: 'Розділи',
                    icon: DsIcons.menu,
                    onPressed: open,
                  ),
                  SizedBox(width: gap),
                ],
                // The menu that holds the logo elsewhere is not beside the page.
                if (!searches && room >= logoRoom) ...[
                  const ExcludeSemantics(child: BrandLogo(height: _logo)),
                  SizedBox(width: gap * 2),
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
                        SizedBox(width: gap),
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
                SizedBox(width: gap),
                const LiveStatusIndicator(),
                SizedBox(width: gap),
                if (!searches)
                  const SizedBox.shrink()
                else if (labelled)
                  SearchButton(onPressed: onOpenPalette)
                else
                  ToolbarIconButton(
                    key: const Key('palette-button'),
                    tooltip: AppCommands.withKey(
                      context,
                      'Пошук і команди',
                      ShellKeys.palette,
                    ),
                    icon: DsIcons.search,
                    onPressed: onOpenPalette,
                  ),
                for (final action in actions)
                  if (action.dock != null) ...[
                    if (!action.hasOwnButton(context, ref))
                      SizedBox(width: gap),
                    DockButton(
                      action: action,
                      aside: action.hasOwnButton(context, ref),
                    ),
                  ] else if (!phone) ...[
                    SizedBox(width: gap),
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
                  ],
                // A newer version of a build for download: opens «Про програму».
                UpdateMark(gap: gap),
                SizedBox(width: gap),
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
                      onPressed: () => unawaited(openBugReport(context, ref)),
                    ),
                  ),
                ),
                SizedBox(width: gap),
                AppMenuButton(
                  phone: phone,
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
      ),
    );
  }
}
