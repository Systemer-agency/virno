import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/period.dart';
import '../../core/models/org_profile.dart';
import '../../core/models/sections.dart';
import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';

/// What a dashboard panel receives: the active organization, its profile and
/// the working period.
final class DashboardPanelContext {
  const DashboardPanelContext({
    required this.org,
    required this.profile,
    required this.period,
  });

  final String org;
  final OrgProfile profile;
  final Period period;
}

/// Where a module's panel sits on the dashboard. The dashboard defines the
/// places, between its own panels, for wide and narrow windows.
enum DashboardPlace {
  /// A separate row above «Ключові залишки»: below the three top panels on a
  /// wide window, below «Поточний період» on a narrow one (the single tax).
  overBalances,

  /// Beside «Непроведені документи» (a 3 : 2 split of the row) on a wide
  /// window, below it on a narrow one (the registration of tax invoices).
  besideUnposted,
}

/// A panel a module puts on the dashboard: where it sits ([place]), for which
/// organizations ([applies]) and what it shows ([build]). On «Оновити»
/// (Ctrl+Shift+F5), [refresh] requests its data again, for every panel, shown
/// or not; the panel follows changes to the books in its providers
/// (`reloadOnChanges`, like the dashboard's own panels: `dashboardChanged`).
/// [shows] names the menu objects the panel shows: it appears only if the user
/// may view one of them («панель без права на свій звіт чи журнал зникає») and
/// leaves no empty space.
final class DashboardPanel {
  const DashboardPanel({
    required this.place,
    required this.applies,
    required this.build,
    this.shows = const [],
    this.refresh,
  });

  final DashboardPlace place;
  final bool Function(OrgProfile profile) applies;

  /// The menu journals, reports or processors whose data the panel shows; if
  /// empty, the panel needs no separate right.
  final List<MenuObject> shows;
  final Widget Function(DashboardPanelContext ctx) build;
  final void Function(WidgetRef ref, DashboardPanelContext ctx)? refresh;
}

/// The panels of modules on the dashboard:
/// `dashboardPanel.add(…)`.
/// The dashboard reads [dashboardPanelsOf] and imports no module.
const dashboardPanel = Slot<DashboardPanel>('dashboard.panel');

/// The panels of [modules], in module order (`lib/modules.dart`): panels
/// sharing a place appear in this order.
List<DashboardPanel> dashboardPanelsOf(ActiveModules modules) =>
    modules.of(dashboardPanel);
