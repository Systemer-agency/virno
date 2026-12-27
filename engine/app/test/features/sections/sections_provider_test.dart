import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/catalog.dart';
import 'package:oblik/core/models/org_profile.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/features/sections/sections_provider.dart';

import '../../support/fixtures_sections.dart';

/// The `meta.sections` menu of a demo database without «Показати всі розділи»
/// (`test/support/meta/sections_<profile>.json`).
List<SectionInfo> _menu(String profile) =>
    parseSections(visibleOnly(recordedSections(profile)));

OrgProfile _org(JsonMap data) => OrgProfile.of(
  CatalogItem.fromJson({
    'id': 'o',
    'code': '1',
    'name': 'Org',
    'isGroup': false,
    'deletionMark': false,
    'data': data,
  }),
);

/// Who is signed in, for the test of a menu read again for another user.
class _Who extends Notifier<int> {
  @override
  int build() => 0;

  void set(int who) => state = who;
}

void main() {
  // The menu of the previous user must not remain the value while the menu of
  // the new one loads; otherwise the dashboard of a user without the right
  // requests the key balances (`report.run trial_balance`) and gets a silent
  // 1007.
  test('a menu read again for another user is not trusted until it comes; '
      'a refresh of the same menu keeps it', () async {
    final container = ProviderContainer();
    addTearDown(container.dispose);
    final who = NotifierProvider<_Who, int>(_Who.new);
    var gate = Completer<void>();
    final menu = FutureProvider<MenuAccess?>((ref) async {
      final user = ref.watch(who);
      await gate.future;
      return MenuAccess(user == 0 ? _menu('trade') : const []);
    });
    final sub = container.listen(menu, (_, _) {});
    const balances = (kind: MenuItemKind.report, code: 'trial_balance');
    bool shows() => menuShowsOf(sub.read())(balances);

    expect(shows(), isFalse, reason: 'nothing while the first menu loads');
    gate.complete();
    await container.read(menu.future);
    expect(shows(), isTrue);

    // An `access` row of `changes.since`: the user is the same, so the menu is
    // refreshed and stays shown meanwhile (no flashing panels).
    gate = Completer();
    container.invalidate(menu);
    expect(sub.read().isRefreshing, isTrue);
    expect(shows(), isTrue);
    gate.complete();
    await container.read(menu.future);

    // Another user: his menu, not the previous one.
    gate = Completer();
    container.read(who.notifier).set(1);
    expect(sub.read().isReloading, isTrue);
    expect(shows(), isFalse);
    gate.complete();
    await container.read(menu.future);
    expect(shows(), isFalse);

    // `reloadClientState` after a login or a switch to another database is also
    // a reload.
    gate = Completer();
    container.read(who.notifier).set(0);
    gate.complete();
    await container.read(menu.future);
    gate = Completer();
    container.invalidate(menu, asReload: true);
    expect(shows(), isFalse);
    gate.complete();
    await container.read(menu.future);
    expect(shows(), isTrue);
  });

  group('the menu of the server', () {
    test('sections are sorted by their order; the answer is kept as sent', () {
      final menu = parseSections([
        {'code': 'b', 'label': 'B', 'order': 20, 'groups': <Object?>[]},
        {'code': 'a', 'label': 'A', 'order': 10, 'groups': <Object?>[]},
      ]);
      expect([for (final s in menu) s.code], ['a', 'b']);
    });

    test('the saved menu is read back with what it was asked for; a damaged '
        'one is none', () {
      final saved = SavedSections(
        base: 'demo',
        user: 'u1',
        org: 'o1',
        all: true,
        sections: recordedSections('fop'),
      );
      final back = SavedSections.decode(saved.encode())!;
      expect(
        (back.base, back.user, back.org, back.all),
        ('demo', 'u1', 'o1', true),
      );
      expect(
        [for (final s in parseSections(back.sections)) s.code],
        [for (final s in parseSections(recordedSections('fop'))) s.code],
      );
      expect(SavedSections.decode('{"sections": 1'), isNull);
      expect(SavedSections.decode(null), isNull);
    });
  });

  group('organization profile', () {
    test('an organization without the profile flags is read compatibly', () {
      final legal = _org({'edrpou': '14360570', 'vatPayer': true});
      expect(legal.isFop, isFalse);
      expect(legal.flag('hasInventory'), isTrue);
      expect(legal.flag('hasProduction'), isFalse);
      final fop = _org({'edrpou': '3000000008'});
      expect(fop.isFop, isTrue);
      expect(fop.flag('hasInventory'), isFalse);
      expect(fop.flag('hasEmployees'), isTrue);
    });
  });

  group('section of a location', () {
    final sections = _menu('trade');
    String? of(String location, {String? from}) =>
        sectionOfLocation(Uri.parse(location), sections, from: from);

    test('special screens and journals map to their section', () {
      expect(of('/'), 'main');
      expect(of('/section/cash'), 'cash');
      // «Курси валют» of a ТОВ without foreign currency: no shown item
      expect(of('/settings?tab=rates'), 'admin');
      // A tab that a section item opens belongs to that section; the card of a
      // norm belongs to the list of norms, a block of «Адміністрування».
      expect(of('/settings?tab=norms'), 'admin');
      expect(of('/settings?tab=norms&area=VAT'), 'admin');
      expect(of('/settings/norms/min_wage?date=2026-01-01'), 'admin');
      expect(of('/settings?tab=interface'), 'admin');
      expect(of('/settings'), 'admin');
      expect(of('/admin/audit?user=u1'), 'admin');
      expect(of('/admin/users'), 'admin');
      expect(of('/documents?type=trade.sales_invoice'), 'sales');
      expect(of('/documents/new/hr.hire'), 'hr');
      expect(of('/reports/trial_balance'), 'reporting');
      expect(of('/documents/0192f000'), isNull);
    });

    test('the screen of a module maps to the section of the processor that '
        'opens it, by its path and the parameters of its route', () {
      // The processors of the owners (`meta.sections`), not a table of the
      // client.
      expect(of('/bank'), 'cash');
      expect(of('/vat?tab=sea'), 'vat');
      expect(of('/vat'), 'vat');
      expect(of('/payroll'), 'payroll');
      expect(of('/statements'), 'reporting');
      expect(of('/regforms'), 'reporting');
      // «ПДВ» opens `/regforms?module=vat` and «Звітність» opens `/regforms`:
      // the closer route wins, also when coming from «Звітність».
      expect(of('/regforms?module=vat'), 'vat');
      expect(of('/regforms?module=vat', from: 'reporting'), 'vat');
      expect(of('/regforms', from: 'vat'), 'reporting');
      expect(of('/vat?tab=declaration', from: 'reporting'), 'vat');
      // A ТОВ without production does not use «Виробництво».
      expect(of('/production'), isNull);
      expect(sectionOfLocation(Uri.parse('/fop'), _menu('fop')), 'main');
    });

    test('a special screen maps to the section of its processor, also one '
        'the client does not name (w3-verify: «Кадри», «Звітність»)', () {
      JsonMap processor(String code, String route) => {
        'kind': 'PROCESSOR',
        'code': code,
        'label': code,
        'route': route,
      };
      final screens = [
        for (final (code, items) in [
          ('main', [processor('fop', '/fop')]),
          (
            'hr',
            [
              processor('hr.staffing', '/hr/staffing'),
              processor('hr.vacationPlan', '/hr/vacation-schedule'),
            ],
          ),
          ('reporting', [processor('statements', '/statements')]),
        ])
          SectionInfo.fromJson({
            'code': code,
            'label': code,
            'groups': [
              {'code': 'processors', 'label': 'Обробки', 'items': items},
            ],
          }),
      ];
      String? at(String location, {String? from}) =>
          sectionOfLocation(Uri.parse(location), screens, from: from);
      expect(at('/hr/staffing'), 'hr');
      expect(at('/hr/vacation-schedule?year=2026', from: 'admin'), 'hr');
      expect(at('/statements', from: 'main'), 'reporting');
      expect(at('/unknown'), isNull);
    });

    test('the help is of no section, though a processor of «Адміністрування» '
        'opens `/help` (0.18.0, п. 5)', () {
      final admin = [
        SectionInfo.fromJson({
          'code': 'admin',
          'label': 'admin',
          'groups': [
            {
              'code': 'processors',
              'label': 'Обробки',
              'items': [
                {
                  'kind': 'PROCESSOR',
                  'code': 'admin.help',
                  'label': 'Можливості програми',
                  'route': '/help',
                },
              ],
            },
          ],
        }),
      ];
      String? at(String location, {String? from}) =>
          sectionOfLocation(Uri.parse(location), admin, from: from);
      expect(at('/help?q=281', from: 'sales'), isNull);
      expect(at('/help'), isNull);
      expect(at('/help/sales?section=sales'), isNull);
    });

    test('catalogs, the chart of accounts and all documents (З-8)', () {
      // «Довідники» are a block of «Адміністрування».
      expect(of('/section/catalogs'), 'admin');
      expect(of('/catalogs'), 'admin');
      expect(of('/accounts'), 'admin');
      // «Усі документи» keeps the last visited section.
      expect(of('/documents'), isNull);
      // A catalog not placed in any business section → «Довідники».
      expect(of('/catalogs/no_such_catalog'), 'admin');
      expect(of('/catalogs/no_such_catalog/0192f000'), 'admin');
      // Opened from a section that includes it, it belongs to that section;
      // opened from anywhere else, to «Довідники».
      expect(of('/catalogs/counterparty', from: 'sales'), 'sales');
      expect(of('/catalogs/counterparty'), 'admin');
      expect(of('/catalogs/counterparty', from: 'admin'), 'admin');
      expect(of('/catalogs/counterparty', from: 'catalogs'), 'admin');
    });
  });

  group('section of a location by where the user came from', () {
    // The server layout of `engine/src/sections.rs`, in short: the register of
    // order № 356 is in «Звітність» without a preset and in «Продаж» /
    // «Закупівля» with the presets of Відомість 3.1 / 3.3; the counterparties
    // are in «Продаж», «Закупівля» and «Довідники».
    SectionItem rep(String code, [JsonMap params = const {}]) => SectionItem(
      kind: MenuItemKind.report,
      code: code,
      label: code,
      params: params,
    );
    SectionItem cat(String code) =>
        SectionItem(kind: MenuItemKind.catalog, code: code, label: code);
    SectionItem doc(String code) =>
        SectionItem(kind: MenuItemKind.document, code: code, label: code);
    SectionInfo section(String code, int order, List<SectionItem> items) =>
        SectionInfo(
          code: code,
          label: code,
          order: order,
          groups: [SectionGroup(code: 'g', label: 'g', items: items)],
        );
    final sections = [
      section('main', 1, [doc('manual_operation')]),
      section('sales', 2, [
        doc('trade.sales_invoice'),
        cat('counterparty'),
        rep('register_356', {'form': 'V3_1'}),
      ]),
      section('purchases', 3, [
        doc('trade.purchase_receipt'),
        doc('vat.incoming_tax_invoice'),
        cat('counterparty'),
        rep('register_356', {'form': 'V3_3'}),
      ]),
      section('vat', 11, [doc('vat.incoming_tax_invoice'), rep('vat.control')]),
      section('reporting', 12, [rep('trial_balance'), rep('register_356')]),
      section('catalogs', 14, [cat('counterparty')]),
    ];
    String? of(String location, {String? from}) =>
        sectionOfLocation(Uri.parse(location), sections, from: from);

    test('a report: the preset, the section the user came from, the plain '
        'placement, «Звітність»', () {
      // (а) «Звітність» → «Регістри обліку» highlighted «Продаж».
      expect(of('/reports/register_356', from: 'reporting'), 'reporting');
      // Ctrl+K from «Головне»: the plain placement, not the first preset.
      expect(of('/reports/register_356', from: 'main'), 'reporting');
      expect(of('/reports/register_356'), 'reporting');
      // A preset link names its section, also after F5.
      expect(of('/reports/register_356?form=V3_3', from: 'main'), 'purchases');
      expect(of('/reports/register_356?form=V3_1&run=1'), 'sales');
      // Opened from «Продаж» without parameters, it stays in «Продаж».
      expect(of('/reports/register_356', from: 'sales'), 'sales');
      // A report placed in one module section only.
      expect(of('/reports/vat.control', from: 'main'), 'vat');
      // A report that no section knows belongs to «Звітність».
      expect(of('/reports/no_such_report', from: 'sales'), 'reporting');
    });

    test('a catalog: the section the user came from, else «Довідники»', () {
      // (г) «Довідники → Контрагенти» highlighted «Продаж».
      expect(of('/catalogs/counterparty', from: 'catalogs'), 'catalogs');
      expect(of('/catalogs/counterparty/0192f', from: 'catalogs'), 'catalogs');
      expect(of('/catalogs/counterparty', from: 'purchases'), 'purchases');
      expect(of('/catalogs/counterparty', from: 'main'), 'catalogs');
    });

    test('a document type: the section the user came from, else the first '
        'that places it', () {
      expect(
        of('/documents?type=vat.incoming_tax_invoice', from: 'purchases'),
        'purchases',
      );
      expect(
        of('/documents?type=vat.incoming_tax_invoice', from: 'vat'),
        'vat',
      );
      expect(
        of('/documents/new/vat.incoming_tax_invoice', from: 'main'),
        'purchases',
      );
      expect(
        sectionOfDocumentType(
          'vat.incoming_tax_invoice',
          sections,
          from: 'vat',
        ),
        'vat',
      );
      // «Усі документи» does not tell.
      expect(of('/documents', from: 'sales'), isNull);
    });
  });

  group('trail of pages', () {
    test('a new page remembers the section it was opened from', () {
      final trail = SectionTrail();
      final journal = trail.visit('/documents', current: 'purchases');
      expect(journal.from, 'purchases');
      journal.section = 'purchases';
      final form = trail.visit('/documents/n1', current: 'main');
      expect(form.from, 'purchases');
      expect(form.returned, isFalse);
      // The same location again (a rebuild) is the same page.
      expect(identical(trail.visit('/documents/n1'), form), isTrue);
    });

    test('closing the page on top returns the page below with its section', () {
      final trail = SectionTrail();
      trail.visit('/documents/r1', current: 'purchases').section = 'purchases';
      trail.visit('/documents/n1').section = 'vat';
      trail.closed();
      final back = trail.visit('/documents/r1');
      expect(back.returned, isTrue);
      expect(back.section, 'purchases');
    });

    test('going to the previous address without closing is a new page', () {
      // «Довідники» → «Контрагенти» after «Контрагенти» from «Продаж».
      final trail = SectionTrail();
      trail.visit('/catalogs/counterparty', current: 'sales').section = 'sales';
      trail.visit('/section/catalogs').section = 'catalogs';
      final again = trail.visit('/catalogs/counterparty');
      expect(again.returned, isFalse);
      expect(again.from, 'catalogs');
    });

    test('closing a page returns only to the page it was opened from', () {
      final trail = SectionTrail();
      trail.visit('/a', current: 'sales').section = 'sales';
      trail.visit('/b').section = 'vat';
      trail.closed();
      final other = trail.visit('/c');
      expect(other.returned, isFalse);
      expect(other.from, 'vat');
      // The flag does not outlive the next page.
      trail.visit('/b');
      expect(trail.visit('/b').returned, isFalse);
    });
  });
}
