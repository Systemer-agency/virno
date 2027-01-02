import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/models/org_profile.dart';
import '../../../core/models/sections.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/session.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../closing/closing_api.dart';
import '../../sections/section_page/workspace_data.dart';
import '../../sections/sections_provider.dart';
import '../../bases/first_run_wizard/first_run_wizard.dart';
import '../dashboard_data.dart';
import '../dashboard_slots.dart';
import '../dashboard_tasks.dart';
import 'org_card.dart';
import 'period_card.dart';
import 'opening_imbalance_banner.dart';
import 'closed_period_hint.dart';
import 'closing_card.dart';
import 'balances_card.dart';
import 'unposted_card.dart';
import 'favourites_card.dart';
import 'tasks_card.dart';
import 'even_row.dart';

/// «Робочий стіл» (Головне): what to do first and what waits in every section,
/// the closing of the year, the working period, the organization, key balances with drill-down to reports, unposted documents, module
/// panels (dashboardPanel: the single tax, the registration of tax invoices)
/// and favourite reports. Ctrl+Shift+F5 refreshes everything.
class DashboardPage extends ConsumerWidget {
  const DashboardPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final orgAsync = ref.watch(activeOrganizationProvider);
    if (orgAsync.isLoading && !orgAsync.hasValue) {
      // Shows the dashboard frame with an empty body (a spinner only past the
      // loading threshold). The same frame receives the cards when they arrive,
      // so the title does not jump.
      return _Dashboard(org: null, period: ref.watch(workingPeriodProvider));
    }
    if (orgAsync.hasError && !orgAsync.hasValue) {
      return PageFrame(
        title: 'Робочий стіл',
        child: ErrorPanel(
          error: orgAsync.error!,
          onRetry: () => ref.invalidate(organizationsProvider),
        ),
      );
    }
    final org = orgAsync.value;
    if (org == null || org.id == null) {
      // A new or reset database shows the steps of the first start.
      return const PageFrame(
        title: 'Головне',
        subtitle: 'У базі ще немає організації',
        child: FirstRunWizard(target: FirstRunTarget.currentBase),
      );
    }
    final period = ref.watch(workingPeriodProvider);
    return _Dashboard(org: org, period: period);
  }
}

class _Dashboard extends ConsumerWidget {
  const _Dashboard({required this.org, required this.period});

  /// `null` while the organization is loading: the frame without the cards.
  final CatalogItem? org;
  final Period period;

  String get _orgId => org!.id!;

  DashboardKey get _key => (org: _orgId, period: period);

  /// Below this width (inside the gutters), the cards form one column.
  static const double oneColumnBelow = 900;

  /// From this width on, the closing of the year stands beside the tasks.
  static const double _besideFrom = 960;

  DashboardPanelContext get _panelContext => DashboardPanelContext(
    org: _orgId,
    profile: OrgProfile.of(org!),
    period: period,
  );

  /// «Оновити» (Ctrl+Shift+F5): every panel asks the server again.
  void _refreshAll(WidgetRef ref, List<DashboardPanel> panels) {
    if (org == null) return;
    ref
      ..invalidate(closingStatusProvider((org: _orgId, year: period.year)))
      ..invalidate(systemInfoProvider)
      ..invalidate(dashboardTasksProvider(_key))
      ..invalidate(unpostedDocsProvider(_key))
      ..invalidate(draftsOutsidePeriodProvider(_key))
      ..invalidate(keyBalancesProvider(_key));
    for (final p in panels) {
      p.refresh?.call(ref, _panelContext);
    }
    ref.invalidate(periodLockProvider(_orgId));
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // While the organization is loading, shows the dashboard frame without
    // cards and asks the server for nothing yet, so the dashboard makes its
    // requests (the modules, the menu, the changes) as it would after a
    // spinner. It does not wait for the user's menu to load, although the cards
    // the menu hides are unknown until then: waiting would delay the cards'
    // requests, which go out immediately alongside the menu request.
    final waiting = org == null;
    final panels = waiting
        ? const <DashboardPanel>[]
        : dashboardPanelsOf(ref.watch(activeModulesProvider));
    // What the user may view (from the server's menu): a panel is removed if
    // the user has no right to its report, journal or processor.
    final shows = waiting
        ? (MenuObject _) => false
        : menuShowsOf(ref.watch(menuAccessProvider));
    // The list of tasks needs a section that counts something for this user; as
    // the other panels, it waits for their menu.
    final tasks = !waiting && _countsTasks(ref.watch(sectionsProvider));
    // Every panel follows changes in its own provider (`reloadOnChanges`:
    // dashboard_data.dart, `closingStatusProvider`, the providers of the module
    // panels).
    return ActionHost(
      actions: [
        AppAction(
          id: 'refresh',
          label: 'Оновити',
          icon: DsIcons.refresh,
          shortcut: AppCommands.refresh,
          run: () async {
            _refreshAll(ref, panels);
            return null;
          },
        ),
      ],
      child: Focus(
        autofocus: true,
        child: PageFrame(
          title: 'Робочий стіл',
          subtitle: [?org?.name, 'робочий період ${period.label}'].join(' · '),
          actions: const [ActionButtons()],
          // The panels come in one after another themselves.
          enters: false,
          child: DsDataSwitcher(
            state: waiting,
            child: waiting
                ? const LoadingIndicator()
                : LayoutBuilder(
                    builder: (context, constraints) => SingleChildScrollView(
                      padding: DsPage.body,
                      child: _layout(
                        constraints.maxWidth - 2 * DsPage.gutter,
                        panels,
                        shows,
                        tasks: tasks,
                      ),
                    ),
                  ),
          ),
        ),
      ),
    );
  }

  /// Whether a section of [menu] has signals for this user. The menu being read
  /// again for another user or organization is not theirs, so nothing is shown by
  /// it ([menuShowsOf]).
  static bool _countsTasks(AsyncValue<List<SectionInfo>> menu) =>
      !menu.isReloading &&
      (menu.value ?? const []).any((s) => workspaceSignals(s).isNotEmpty);

  /// The menu objects that the dashboard's own panels show.
  static const _balances = (kind: MenuItemKind.report, code: 'trial_balance');
  static const _closing = (kind: MenuItemKind.processor, code: 'closing.month');
  static const _journal = (kind: MenuItemKind.processor, code: 'main.journal');
  static const _organizations = (
    kind: MenuItemKind.catalog,
    code: organizationCatalog,
  );

  Widget _layout(
    double width,
    List<DashboardPanel> panels,
    bool Function(MenuObject object) shows, {
    required bool tasks,
  }) {
    final org = this.org!;
    final profile = OrgProfile.of(org);
    final ctx = _panelContext;
    // The panels of modules that apply to the organization and that the user
    // may view, by place.
    List<Widget> at(DashboardPlace place) => [
      for (final p in panels)
        if (p.place == place &&
            p.applies(profile) &&
            (p.shows.isEmpty || p.shows.any(shows)))
          p.build(ctx),
    ];
    final balancesShown = shows(_balances);
    final closingShown = shows(_closing);
    final journalShown = shows(_journal);
    final overBalances = at(DashboardPlace.overBalances);
    final besideUnposted = at(DashboardPlace.besideUnposted);
    final hint = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (balancesShown)
          OpeningImbalanceBanner(dashKey: _key, fop: profile.isFop),
        ClosedPeriodHint(org: _orgId, period: period),
      ],
    );
    final overview = DashboardOrgCard(org: org, opens: shows(_organizations));
    final current = DashboardPeriodCard(
      org: _orgId,
      period: period,
      closing: closingShown,
    );
    final closing = closingShown
        ? DashboardClosingCard(dashKey: _key, documents: journalShown)
        : null;
    // A ФОП keeps no chart of accounts (the setup wizard says so), so the key
    // balances are labelled without account numbers.
    final balances = balancesShown
        ? DashboardBalancesCard(dashKey: _key, fop: profile.isFop)
        : null;
    final unposted = journalShown ? DashboardUnpostedCard(dashKey: _key) : null;
    const favourites = DashboardFavouritesCard();
    // What to do comes first, in one sentence and a list; beside it the working
    // month with its year, then the three figures of the books. Below, the wide
    // side is the documents that wait, the narrow one what one looks up: the
    // period, the reports, the details of the organization, which seldom change.
    // A narrow window reads the same tiles one under another.
    final beside = tasks && closing != null && width >= _besideFrom;
    final head = [
      // The tasks keep their place in the tree when the closing comes beside
      // them or leaves: a card built anew would count them again.
      if (tasks)
        EvenRow(
          flex: beside ? const [4, 3] : const [1],
          gap: DsPage.gap,
          children: [
            DashboardTasksCard(dashKey: _key),
            if (beside) closing,
          ],
        ),
      if (!beside) ?closing,
      ...overBalances,
      ?balances,
    ];
    if (width < oneColumnBelow) {
      return _column([
        hint,
        ..._apart([
          ...head,
          ?unposted,
          ...besideUnposted,
          current,
          favourites,
          overview,
        ]),
      ]);
    }
    return _column([
      hint,
      ..._apart([
        ...head,
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              flex: 3,
              child: _column(_apart([?unposted, ...besideUnposted, overview])),
            ),
            const SizedBox(width: DsPage.gap),
            Expanded(flex: 2, child: _column(_apart([current, favourites]))),
          ],
        ),
      ]),
    ]);
  }

  static Widget _column(List<Widget> children) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: children,
  );

  /// [blocks] with the room between two of them.
  static List<Widget> _apart(List<Widget> blocks) => [
    for (final (i, block) in blocks.indexed) ...[
      if (i > 0) const SizedBox(height: DsPage.gap),
      DsEnter(child: block),
    ],
  ];
}
