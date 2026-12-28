import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/sections/sections_provider.dart';
import 'package:oblik/modules.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_sections.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('a new day re-reads the organizations and the business date: '
      'the card shows the tax status on today', (tester) async {
    final rpc = standardRpc();
    // The `pumpApp` clock is at 20.03.2026; a minute before midnight.
    await pumpApp(tester, rpc);
    var today = DateTime(2026, 3, 20, 23, 59);
    WorkingPeriodNotifier.now = () => today;
    addTearDown(() => WorkingPeriodNotifier.now = DateTime.now);
    int orgReads() => [
      for (final p in rpc.paramsOf('catalog.list'))
        if (p['type'] == organizationCatalog) p,
    ].length;
    final orgs = orgReads();
    final infos = rpc.count('system.info.get');
    // The same day: nothing is read again.
    await tester.pump(dayCheckInterval);
    await tester.pumpAndSettle();
    expect(orgReads(), orgs);
    // midnight has passed
    today = DateTime(2026, 3, 21, 0, 1);
    await tester.pump(dayCheckInterval);
    await tester.pumpAndSettle();
    expect(orgReads(), greaterThan(orgs));
    expect(rpc.count('system.info.get'), greaterThan(infos));
  });

  testWidgets('shell shows the business sections, organization and period', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    // ТОВ «Приклад Трейд» from the fixtures, a VAT-paying legal entity without
    // profile flags, has 12 entries.
    for (final code in [
      'main',
      'sales',
      'purchases',
      'inventory',
      'cash',
      'assets',
      'hr',
      'payroll',
      'vat',
      'reporting',
      'closing',
      'admin',
    ]) {
      expect(app.shell.section(code), isShown, reason: code);
    }
    // «Довідники» are a block of «Адміністрування».
    expect(app.shell.section('catalogs'), isNotShown);
    expect(app.shell.section('production'), isNotShown);
    expect(app.shell.section('retail'), isNotShown);
    // The logo is «Головне»: no line of the menu repeats it.
    expect(app.shell.sideNavigation, isNot(showsText('Головне')));
    expect(app.screen, showsText('Банк і каса'));
    expect(app.shell.topBar, showsText('ТОВ «Приклад Трейд»'));
    expect(app.shell.periodLabel, 'Березень 2026');
    expect(app.screen, showsText('База: demo.db'));
    expect(app.location, '/');
  });

  testWidgets('side navigation and Alt+digit shortcuts switch sections', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    await app.shell.openSection('reporting');
    expect(app.location, '/section/reporting');
    await app.shell.openSectionIndex();
    final trialBalance = app.screen.sectionItem('report', 'trial_balance');
    expect(trialBalance, showsText('Оборотно-сальдова відомість'));
    expect(app.screen, showsText('Оборотно-сальдова відомість'));
    await trialBalance.tap();
    expect(app.location, '/reports/trial_balance');

    // Alt+4 is the fourth visible section, «Склад».
    await app.shell.sectionByKey(4);
    expect(app.location, '/section/inventory');
    await app.shell.openSectionIndex();
    expect(app.screen, showsText('Залишки товарів'));
    await app.screen.keys.escape();

    // Alt+0 is free: the program has no «Бази» (databases are chosen on the
    // login screen).
    await app.shell.sectionByKey(0);
    expect(app.location, '/section/inventory');
  });

  testWidgets('«Усі документи» keeps the section of the page it is opened '
      'from (З-8)', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/documents/new/trade.sales_invoice',
    );
    await tester.pumpAndSettle();
    String? selected() => app.screen.sideNavigation.paintedSelectedKey;

    final section = selected();
    expect(section, isNotNull);
    expect(section, isNot('nav-main'));
    app.router.go('/documents');
    await tester.pumpAndSettle();
    expect(selected(), section);
  });

  testWidgets('switching to a ФОП rebuilds the sections and leaves a hidden '
      'one', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/vat');
    expect(app.shell.section('vat'), isShown);
    await app.shell.organization.tap();
    await MenuHarness(tester).entry('ФОП Петренко').tap();
    // ФОП without VAT, stock and fixed assets: 10 sections.
    expect(app.shell.section('vat'), isNotShown);
    expect(app.shell.section('inventory'), isNotShown);
    expect(app.shell.section('assets'), isNotShown);
    expect(app.shell.section('closing'), isShown);
    expect(app.location, '/');
    expect(
      app.screen,
      showsText('Розділ «ПДВ» не використовується вибраною організацією'),
    );
  });

  for (final pinned in [true, false]) {
    testWidgets('without a menu (the server cannot be reached) the '
        '${pinned ? 'panel' : 'strip of icons'} says so and «Повторити» loads '
        'it; the page shows the error', (tester) async {
      var fail = true;
      final rpc = standardRpc();
      rpc.on('meta.sections', (p) {
        if (fail) {
          throw RpcException(
            code: RpcErrorCode.network,
            message: 'Сервер недоступний',
          );
        }
        return visibleOnly(recordedSections('trade'));
      });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/section/sales',
        pinnedMenu: pinned,
      );
      expect(app.shell.sectionsError, isShown);
      const said = 'Не вдалося завантажити розділи';
      if (pinned) {
        expect(app.shell.sectionsError, showsText(said));
      } else {
        expect(app.shell.sectionsError.tooltipMessages, ['$said. Повторити']);
      }
      expect(app.shell.sections, isEmpty);
      // The section page reports the error too, with its own «Повторити».
      expect(app.screen, showsText('Сервер недоступний', times: null));

      fail = false;
      await app.shell.retrySections();
      expect(app.shell.sectionsError, isNotShown);
      expect(app.shell.section('sales'), isShown);
      expect(app.shell.sections.first, 'main');
    });
  }

  testWidgets('the menu received last is drawn while the server cannot be '
      'reached', (tester) async {
    final saved = SavedSections(
      base: '',
      org: orgId,
      all: false,
      sections: visibleOnly(recordedSections('trade')),
    ).encode();
    final rpc = standardRpc()
      ..on(
        'meta.sections',
        (p) => throw RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер недоступний',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      store: {'session.period': '2026-03', SavedSections.storeKey: saved},
    );
    expect(app.shell.sectionsError, isNotShown);
    expect(app.shell.sections, [
      for (final s in visibleOnly(recordedSections('trade')))
        if (s['code'] != 'catalogs') s['code'],
    ]);
  });

  // The menu belongs to the user: the server leaves out what the roles do not
  // allow them to see. The menu last received by another user is never drawn
  // (the menu of «Адміністратор» must not stay for a cashier while the server
  // cannot supply the cashier's).
  testWidgets('the menu another user received last is not drawn', (
    tester,
  ) async {
    final saved = SavedSections(
      base: '',
      user: 'another-user',
      org: orgId,
      all: false,
      sections: visibleOnly(recordedSections('trade')),
    ).encode();
    final rpc = standardRpc()
      ..on(
        'meta.sections',
        (p) => throw RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер недоступний',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      store: {'session.period': '2026-03', SavedSections.storeKey: saved},
    );
    expect(app.shell.sections, isEmpty);
    expect(app.shell.sectionsError, isShown);
  });

  // A cashier's roles may not allow reading the organizations; the menu must
  // not wait for them and leave the side panel empty. The database menu comes
  // without an organization profile.
  testWidgets('the organizations are refused: the menu of the base still '
      'comes', (tester) async {
    final rpc = standardRpc()
      ..on('meta.sections', (p) => visibleOnly(recordedSections('trade')));
    final list = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) {
      if (p['type'] == 'organization') {
        throw const RpcException(
          code: RpcErrorCode.auth,
          message: 'Немає права «Перегляд» для довідника «Організація».',
          data: {'kind': 'FORBIDDEN', 'reason': 'NO_PERMISSION'},
        );
      }
      return list(p);
    });
    final app = await pumpApp(tester, rpc);
    expect(app.shell.sectionsError, isNotShown);
    expect(app.shell.sections, isNotEmpty);
    // Asked without an organization.
    expect(rpc.paramsOf('meta.sections').any((p) => p.isEmpty), isTrue);
  });

  testWidgets('a menu that came is saved for the next start', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final saved = SavedSections.decode(
      app.store.getString(SavedSections.storeKey),
    )!;
    expect((saved.base, saved.org, saved.all), ('', orgId, false));
    expect([
      for (final s in parseSections(saved.sections)) s.code,
    ], app.shell.sections);
  });

  testWidgets('server meta.sections decides the layout', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.sections', [
        {
          'code': 'main',
          'label': 'Головне',
          'icon': 'home',
          'order': 10,
          'help': 'main',
          'groups': <Object?>[],
        },
        {
          'code': 'sales',
          'label': 'Продаж',
          'icon': 'storefront',
          'order': 20,
          'help': 'sales',
          'groups': [
            {
              'code': 'documents',
              'label': 'Документи',
              'items': [
                {
                  'kind': 'DOCUMENT',
                  'code': 'trade.sales_invoice',
                  'label': 'Реалізація товарів і послуг',
                  'create': true,
                },
              ],
            },
            {
              'code': 'reports',
              'label': 'Звіти',
              'items': [
                {
                  'kind': 'REPORT',
                  'code': 'trade.settlements',
                  'label': 'Стан розрахунків з покупцями',
                  'params': {'side': 'CUSTOMER'},
                },
              ],
            },
          ],
        },
      ])
      ..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(tester, rpc);
    // The menu of the organization; what the user may view is the menu of every
    // section (`all: true`).
    expect(
      rpc.paramsOf('meta.sections'),
      containsAll([
        {'org': orgId},
        {'org': orgId, 'all': true},
      ]),
    );
    expect(app.shell.section('sales'), isShown);
    expect(app.shell.section('vat'), isNotShown);
    await app.shell.openSection('sales');
    await app.shell.openSectionIndex();
    final settlements = app.screen.sectionItem('report', 'trade.settlements');
    expect(settlements, showsText('Стан розрахунків з покупцями'));
    await settlements.tap();
    expect(app.location, '/reports/trade.settlements?side=CUSTOMER');
    await app.shell.openSection('sales');
    await app.shell.openSectionIndex();
    await app.screen.sectionCreate('trade.sales_invoice').tap();
    expect(app.location, '/documents/new/trade.sales_invoice');
  });

  testWidgets('period selector moves and persists the working period', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    await app.shell.buttonWithTooltip('Наступний місяць').tap();
    expect(app.shell.periodLabel, 'Квітень 2026');
    expect(app.store.getString(StoreKeys.period), '2026-04');

    final picker = await app.shell.openPeriod();
    await picker.previousYear();
    expect(picker.month(12).label, 'Грудень');
    await picker.choose(12);
    expect(app.shell.periodLabel, 'Грудень 2025');
    expect(app.store.getString(StoreKeys.period), '2025-12');
  });

  testWidgets('organization selector switches and persists organization', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    await app.shell.organization.tap();
    await MenuHarness(tester).entry('ФОП Петренко').tap();
    expect(app.store.getString(StoreKeys.organization), org2Id);
    expect(app.shell.topBar, showsText('ФОП Петренко'));
  });

  testWidgets('the organization menu opens on the current one, highlighted; '
      'the arrows go on from it, Enter switches (KB2)', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    await app.shell.organization.tap();
    final menu = MenuHarness(tester);
    expect(app.screen.arrowMenu.currentText, 'ТОВ «Приклад Трейд»');
    expect(app.screen.arrowMenu.hasFocusOnCurrent, isTrue);
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(app.store.getString(StoreKeys.organization), org2Id);
    expect(app.shell.topBar, showsText('ФОП Петренко'));

    await app.shell.organization.tap();
    expect(app.screen.arrowMenu.currentText, 'ФОП Петренко');
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(app.store.getString(StoreKeys.organization), orgId);
  });

  testWidgets('preferences stored in the base win over the browser ones '
      '(ui.prefs)', (tester) async {
    final rpc = standardRpc()
      ..onValue('ui.prefs.get', {
        'values': {'selectedOrg': org2Id, 'workingPeriod': '2025-12'},
      })
      ..onValue('ui.prefs.set', {});
    final app = await pumpApp(tester, rpc);
    expect(app.shell.topBar, showsText('ФОП Петренко'));
    expect(app.shell.periodLabel, 'Грудень 2025');
    // Restoring does not write the values back.
    expect(rpc.count('ui.prefs.set'), 0);
    await app.shell.buttonWithTooltip('Наступний місяць').tap();
    expect(rpc.lastParams('ui.prefs.set'), {
      'values': {'workingPeriod': '2026-01'},
    });
    expect(app.store.getString(StoreKeys.period), '2026-01');
  });

  testWidgets('section processors open special screens', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/section/vat');
    await app.shell.openSectionIndex();
    final sea = app.screen.sectionItem('processor', 'vat.sea');
    expect(sea, showsText('СЕА ПДВ'));
    await sea.tap();
    expect(app.location, '/vat?tab=sea');
    await app.shell.openSection('admin');
    // «Ця база» (the processor `admin.bases`)
    await app.shell.openSectionIndex();
    final base = app.screen.sectionItem('processor', 'admin.bases');
    expect(base, showsText('Ця база'));
    await base.tap();
    expect(app.location, '/admin/base');
  });

  // The screens of processors come from the registry:
  // a build without the module has no screen for its route, and the
  // processor without a method has nowhere to open.
  testWidgets('a processor routed to a module the build has not stays on the '
      'section page', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/section/reporting',
      modules: [
        for (final m in clientModules)
          if (m.code != 'statements') m,
      ],
    );
    await app.screen.sectionItem('processor', 'statements.packageScreen').tap();
    expect(app.location, '/section/reporting');
    expect(
      app.screen,
      showsText(
        'Обробка «Фінансова звітність: комплект і затвердження» недоступна '
        'в цій версії клієнта',
      ),
    );
  });

  testWidgets('unknown address shows a friendly page', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/nowhere');
    expect(app.screen, showsText('Сторінку не знайдено'));
  });

  testWidgets('the side menu lists the sections and paints the current one', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc());
    final AppShellHarness shell = app.harness(AppShellHarness.kind);
    expect(shell.sections.first, 'main');
    final SideNavigationHarness nav = shell.sideNavigation;
    expect(nav.selected, 'main');
    expect(nav.paintedSelectedKey, 'nav-main');

    await shell.openSection('sales');
    expect(nav.selected, 'sales');
    expect(nav.paintedSelectedKey, 'nav-sales');
  });

  testWidgets('the icons of the menu have the ink of the menu whatever the '
      'accounting area of the section, also one the client does not know', (
    tester,
  ) async {
    Map<String, Object?> section(String code, int order, String accent) => {
      'code': code,
      'label': code,
      'icon': 'folder',
      'order': order,
      'help': code,
      'accent': accent,
      'groups': <Object?>[],
    };
    final rpc = standardRpc()
      ..onValue('meta.sections', [
        section('main', 10, 'GENERAL'),
        section('sales', 20, 'SALES'),
        // A section from a newer server, in an area this client has no hue for.
        section('space', 30, 'SPACE_TRAVEL'),
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      store: {'session.period': '2026-03', 'ui.theme': 'virno'},
    );
    final SideNavigationHarness nav = app.shell.sideNavigation;
    // The brand book: an icon has the colour of the ink.
    expect(nav.iconColorOf('sales'), DsColors.virno.navForeground);
    expect(nav.iconColorOf('space'), DsColors.virno.navForeground);

    await app.shell.openSection('space');
    expect(app.location, '/section/space');
    expect(nav.paintedSelectedKey, 'nav-space');
  });

  testWidgets('shell: sections, top bar, period, palette', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    final shell = app.shell;
    expect(shell.sections, containsAll(['main', 'sales', 'reporting']));
    expect(shell.sections, isNot(contains('production')));
    expect(shell.baseLabel, 'База: demo.db');
    expect(shell.periodLabel, 'Березень 2026');
    expect(shell.organization, showsText('ТОВ «Приклад Трейд»'));

    await shell.openSection('reporting');
    expect(app.location, '/section/reporting');
    await shell.sectionByKey(4);
    expect(app.location, '/section/inventory');

    await shell.buttonWithTooltip('Наступний місяць').tap();
    expect(shell.periodLabel, 'Квітень 2026');
    final picker = await shell.openPeriod();
    expect(picker.year, 2026);
    await picker.choose(3);
    expect(shell.periodLabel, 'Березень 2026');

    final palette = await shell.openPalette();
    expect(palette.query, isShown);
    await palette.search('картка');
    expect(palette.entries.join(' | '), contains('Звіт: Картка рахунку'));
    expect(palette, hidesText('Звіт: Оборотно-сальдова відомість'));
    // The section the user is in comes first: «Картка складського обліку» of
    // «Склад», not the account card of the whole program.
    await palette.runSelected();
    expect(app.location, '/reports/inventory.stock_card');
  });
}
