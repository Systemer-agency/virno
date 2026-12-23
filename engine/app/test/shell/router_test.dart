// The router takes module pages from the registry (`ActiveModules.routes`):
// every location opens the screen recorded in the snapshot below, and the
// screens the palette and the section page know (`clientScreensProvider`) are
// the same set as the one written by hand below.
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/page_transition/page_transition.dart';
import 'package:oblik/features/auth/auth_routes.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/client_screens.dart';
import 'package:oblik/shell/router.dart';

import '../features/diia_city/capital_tax_page/capital_tax_page_harness.dart';
import '../features/diia_city/diia_city_compliance_page/diia_city_compliance_page_harness.dart';
import '../features/vat/vat_page/vat_page_harness.dart';
import '../harness_core/harness.dart';
import '../support/fixtures.dart';
import '../support/test_app.dart';

/// Which page the router builds for [location]: the template of the matched
/// path and the screen widget with its key (the tab a page opens on).
String _screen(GoRouter router, BuildContext context, String location) {
  final config = router.configuration;
  final match = config.findMatch(Uri.parse(location));
  if (match.isError || match.isEmpty) return 'not found';
  final route = match.last.route;
  final state = config.buildTopLevelGoRouterState(match);
  final Widget? child = switch (route.pageBuilder?.call(context, state)) {
    final MenuPage<Object?> page => page.child,
    final CustomTransitionPage<Object?> page => page.child,
    _ => route.builder?.call(context, state),
  };
  return '${match.fullPath} → ${child?.toStringShort()}';
}

/// Location → screen, taken from the router when it listed the modules
/// itself (between the generic features in router.dart).
const _before = {
  '/vat': '/vat → VatPage-[<VatTab.registry>]',
  '/vat?tab=registry': '/vat → VatPage-[<VatTab.registry>]',
  '/vat?tab=deadlines': '/vat → VatPage-[<VatTab.deadlines>]',
  '/vat?tab=sea': '/vat → VatPage-[<VatTab.sea>]',
  '/vat?tab=declaration': '/vat → VatPage-[<VatTab.declaration>]',
  '/vat?tab=dataTable': '/vat → VatPage-[<VatTab.dataTable>]',
  '/vat?tab=nonsense': '/vat → VatPage-[<VatTab.registry>]',
  '/vat/registry': 'not found',
  '/bank': '/bank → BankPage',
  '/payroll': '/payroll → PayrollPage-[<PayrollTab.sheet>]',
  '/payroll?tab=sheet': '/payroll → PayrollPage-[<PayrollTab.sheet>]',
  '/payroll?tab=payslips': '/payroll → PayrollPage-[<PayrollTab.payslips>]',
  '/payroll?tab=tax': '/payroll → PayrollPage-[<PayrollTab.tax>]',
  '/hr': 'not found',
  '/hr/personal-file?employee=e1&tab=print':
      "/hr/personal-file → PersonalFilePage-[<'hr-personal-file:e1:print'>]",
  '/hr/staffing?date=2026-11-01': '/hr/staffing → StaffingPage',
  '/hr/timesheet?period=2026-11': 'not found',
  '/hr/vacation-schedule?year=2026':
      '/hr/vacation-schedule → VacationSchedulePage',
  '/hr/journal?employee=e1': '/hr/journal → HrJournalPage',
  '/retail': '/retail → RetailPage-[<RetailTab.import>]',
  '/retail?tab=import': '/retail → RetailPage-[<RetailTab.import>]',
  '/retail?tab=journal': '/retail → RetailPage-[<RetailTab.journal>]',
  '/production': '/production → ProductionPage-[<ProductionTab.costing>]',
  '/production?tab=costing':
      '/production → ProductionPage-[<ProductionTab.costing>]',
  '/production?tab=planned':
      '/production → ProductionPage-[<ProductionTab.planned>]',
  '/production?tab=articles':
      '/production → ProductionPage-[<ProductionTab.articles>]',
  '/production?tab=divisions':
      '/production → ProductionPage-[<ProductionTab.divisions>]',
  '/fop': '/fop → FopPage',
  '/localtax/calendar': '/localtax/calendar → LocalTaxCalendarPage',
  '/localtax': 'not found',
  '/diia-city/compliance': '/diia-city/compliance → DiiaCityCompliancePage',
  '/diia-city/capital-tax': '/diia-city/capital-tax → CapitalTaxPage',
  '/diia-city': 'not found',
  '/diia-city/other': 'not found',
  '/statements': '/statements → StatementsPage',
  '/statements?tab=comparatives&to=2026-12-31': '/statements → StatementsPage',
  '/migration': '/migration → MigrationPage',
  '/regforms?module=vat&form=J0200126&period=2026-10':
      "/regforms → RegformsPage-[<'regforms-vat-J0200126-2026-10-null-null'>]",
  '/': '/ → DashboardPage',
  '/documents': '/documents → DocumentJournalPage',
  '/documents/new/trade.sales_invoice': "/documents/new/:type → DocumentFormPage-[<'new:trade.sales_invoice:null'>]",
  '/documents/d1': "/documents/:id → DocumentFormPage-[<'document:d1'>]",
  '/catalogs/counterparty/new':
      "/catalogs/:type/new → CatalogItemPage-[<'new:counterparty:'>]",
  '/catalogs/counterparty/c1':
      "/catalogs/:type/:id → CatalogItemPage-[<'item:counterparty:c1'>]",
  '/reports': '/reports → ReportListPage',
  '/reports/trial_balance?run=1':
      "/reports/:code → ReportViewerPage-[<'trial_balance?run=1'>]",
  '/closing?period=2026-03': "/closing → ClosingPage-[<'period=2026-03'>]",
  '/section/vat': "/section/:code → SectionPage-[<'section:vat'>]",
  '/processor/vat/vat.sea':
      "/processor/:section/:code → ProcessorPage-[<'processor:vat/vat.sea'>]",
  '/settings?tab=rates': '/settings → SettingsPage-[<(SettingsTab.rates, null, null, null, null, null)>]',
  '/settings/norms/min_wage?date=2026-01-01':
      "/settings/norms/:code → NormCardPage-[<'norm:min_wage:2026-01-01'>]",
  '/admin/base': '/admin/base → BasePage',
  '/setup': '/setup → SetupWizardPage',
  '/help/x': "/help/:id → HelpPage-[<'help:x'>]",
  '/accounts': '/accounts → AccountsPage',
  '/admin/users': '/admin/users → UsersPage-[<UsersTab.users>]',
  '/admin/audit': "/admin/audit → AuditJournalPage-[<'/admin/audit'>]",
  '/api-docs': "/api-docs → ApiOverviewPage-[<'api-overview:false'>]",
  '/login': '/login → LoginPage',
  '/login/first-user': '/login/first-user → FirstUserPage',
  '/nowhere': 'not found',
};

/// The expected client screens, written by hand.
const _screensBefore = {
  '',
  'documents',
  'catalogs',
  'reports',
  'closing',
  'vat',
  'bank',
  'payroll',
  'hr',
  'settings',
  'section',
  'processor',
  'migration',
  // «Бази» is on the login screen, so there is no `/bases`.
  'setup',
  'help',
  'accounts',
  'regforms',
  'retail',
  'production',
  'fop',
  'localtax',
  'diia-city',
  'statements',
  'login',
  'admin',
  'api-docs',
  // The link to a screen named as data.
  'open',
  // The pages of the module processors: «Розрахунок за активами», «Перевірка
  // собівартості».
  'assets',
  'inventory',
};

GoRouter _router(List<ClientModule> modules) {
  final router = createRouter(modules: ActiveModules(modules));
  addTearDown(router.dispose);
  return router;
}

/// A [BuildContext] for the page builders (they do not read it).
Future<BuildContext> _context(WidgetTester tester) async {
  late BuildContext context;
  await tester.pumpWidget(
    Builder(
      builder: (c) {
        context = c;
        return const SizedBox();
      },
    ),
  );
  return context;
}

/// The routes in [routes] that have a path, at the top level and inside a
/// [ShellRoute].
Iterable<GoRoute> _goRoutes(Iterable<RouteBase> routes) sync* {
  for (final r in routes) {
    switch (r) {
      case GoRoute():
        yield r;
      case ShellRouteBase(:final routes):
        yield* _goRoutes(routes);
    }
  }
}

final _withoutVat = [
  for (final m in clientModules)
    if (m.code != 'vat') m,
];

void main() {
  group('a location opens the screen it opened before', () {
    testWidgets('every location of the snapshot', (tester) async {
      final context = await _context(tester);
      final router = _router(clientModules);
      expect({
        for (final l in _before.keys) l: _screen(router, context, l),
      }, _before);
    });

    testWidgets('a page of a module is the route of its own folder, not '
        'one shadowed by another', (tester) async {
      final router = _router(clientModules);
      for (final m in clientModules) {
        for (final route in _goRoutes(m.routes)) {
          final match = router.configuration.findMatch(Uri.parse(route.path));
          expect(
            identical(match.last.route, route),
            isTrue,
            reason: '${route.path} of $m',
          );
        }
      }
    });

    test('no module has a page under a location of a generic screen or of '
        'another module', () {
      final seen = <String, String>{
        for (final r in _goRoutes([
          ...authRoutes,
          ...shellRoutesOf(ActiveModules(clientModules)),
        ]))
          r.path: 'generic',
      };
      for (final m in clientModules) {
        expect(
          screensOf(m.routes).intersection(genericClientScreens),
          isEmpty,
          reason: '$m',
        );
        for (final r in _goRoutes(m.routes)) {
          expect(seen[r.path], isNull, reason: '${r.path} of $m');
          seen[r.path] = '$m';
        }
      }
    });
  });

  group('the screens of the client', () {
    test('the generic screens are those of the routes of router.dart', () {
      expect(
        screensOf([
          ...authRoutes,
          ...shellRoutesOf(ActiveModules(clientModules)),
        ]),
        genericClientScreens,
      );
    });

    test('with every module they are the screens before the registry', () {
      expect(clientScreensOf(ActiveModules(clientModules)), _screensBefore);
    });

    test('the first segment of the path decides; the query does not', () {
      final screens = clientScreensOf(ActiveModules(clientModules));
      expect(isClientRoute('/vat?tab=registry', screens), isTrue);
      expect(isClientRoute('/diia-city/capital-tax', screens), isTrue);
      expect(isClientRoute('/hr/staffing?date=2026-11-01', screens), isTrue);
      expect(isClientRoute('/', screens), isTrue);
      expect(isClientRoute('/newer-screen?tab=x', screens), isFalse);
    });

    test('a build without a module has neither its pages nor its screens', () {
      final screens = clientScreensOf(ActiveModules(_withoutVat));
      expect(screens, isNot(contains('vat')));
      expect(isClientRoute('/vat?tab=sea', screens), isFalse);
      expect(screens, containsAll(['payroll', 'diia-city', 'regforms']));
    });

    testWidgets('a build without a module does not route to its pages', (
      tester,
    ) async {
      final context = await _context(tester);
      final router = _router(_withoutVat);
      expect(_screen(router, context, '/vat?tab=sea'), 'not found');
      expect(
        _screen(router, context, '/diia-city/compliance'),
        _before['/diia-city/compliance'],
      );
    });
  });

  group('the pages of modules in the app', () {
    testWidgets('/vat?tab=… opens «ПДВ» on that tab', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/vat?tab=sea',
      );
      final vat = app.screen.first(VatPageHarness.kind);
      expect(vat.sea, isShown);
      expect(vat.registry, isNotShown);
      app.router.go('/vat?tab=deadlines');
      await tester.pumpAndSettle();
      expect(app.screen.first(VatPageHarness.kind).deadlines, isShown);
      expect(app.location, '/vat?tab=deadlines');
    });

    testWidgets('/diia-city/… opens the pages of Дія Сіті', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/diia-city/compliance',
      );
      expect(app.screen.has(DiiaCityCompliancePageHarness.kind), isTrue);
      app.router.go('/diia-city/capital-tax');
      await tester.pumpAndSettle();
      expect(app.screen.has(CapitalTaxPageHarness.kind), isTrue);
      expect(app.screen.has(DiiaCityCompliancePageHarness.kind), isFalse);
    });

    testWidgets('the open program has no report builder: its paths under '
        '/reports are reports by code', (tester) async {
      final context = await _context(tester);
      final router = _router(clientModules);
      expect(
        _screen(router, context, '/reports/builder'),
        "/reports/:code → ReportViewerPage-[<'builder?'>]",
      );
      expect(_screen(router, context, '/reports/builder/v1'), 'not found');
      expect(
        _screen(router, context, '/reports/trial_balance?run=1'),
        _before['/reports/trial_balance?run=1'],
      );
    });

    testWidgets('without the module its page is «Сторінку не знайдено»', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/vat?tab=sea',
        modules: _withoutVat,
      );
      expect(app.screen.has(VatPageHarness.kind), isFalse);
      expect(app.screen, showsText('Сторінку не знайдено'));
    });
  });
}
