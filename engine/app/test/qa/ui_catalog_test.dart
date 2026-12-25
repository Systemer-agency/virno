// This test keeps a catalog of the interface's words. It renders the main
// screens of the program through the harnesses: the login screen with
// «Керування базами…», the top bar and its «⋮», the workplace of a section
// («Створити», «Усе в розділі», «Нещодавні» and their «Колонки…»), a journal and its «Колонки…»,
// a document form with «Провести ▾», its menu, «⋮» and the postings panel, and
// a catalog card with «Записати і закрити ▾». It records what each says: the
// semantics identifiers with their labels (what the driver's `o.action(…)` and
// `o.field(…)` find and `o.texts()` reads), the texts on the screen and the
// menu entries.
//
// `ui_catalog.json` next to this test is the record; texts that name the
// screens (the driver's README among them) can be checked against it. The test
// fails when the screens say something other than the record: after a change to
// the interface, rewrite the record (`UI_CATALOG_UPDATE=1`).
import 'dart:collection';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../features/sections/section_page/section_page_harness.dart';
import '../features/auth/server_password_dialog/server_password_dialog_harness.dart';
import '../features/closing/closing_fixtures.dart';
import '../harness_core/harness.dart';
import '../support/fake_rpc.dart';
import '../support/fixtures.dart';
import '../support/fixtures_auth.dart';
import '../support/fixtures_workspace.dart';
import '../support/test_app.dart';

const _file = 'test/qa/ui_catalog.json';
const _update =
    'cd engine/app && UI_CATALOG_UPDATE=1 flutter test '
    'test/qa/ui_catalog_test.dart';

/// The record being made: screen → what it says.
final _screens = SplayTreeMap<String, Object?>();

/// What [screen] says now: each semantics identifier with its label (the first
/// node if an identifier repeats), the texts and tooltips on it (sorted,
/// without duplicates) and, when a menu is open, its entries in order.
Map<String, Object?> _snapshot(Harness screen, {MenuHarness? menu}) {
  final ids = SplayTreeMap<String, String>();
  for (final id in screen.semanticsIds) {
    ids.putIfAbsent(id, () => _zoneless(screen.semanticsTextOf(id)));
  }
  List<String> sorted(Iterable<String> all) =>
      {for (final t in all) _zoneless(t)}.toList()..sort();
  return {
    'ids': ids,
    'texts': sorted(screen.texts),
    'tooltips': sorted(screen.tooltipMessages),
    if (menu != null) 'menu': [for (final l in menu.labels) _zoneless(l)],
  };
}

/// A time the client shows in local time («Виконано» of a closing step:
/// `2026-04-02T09:15:00Z` is «02.04.2026 12:15» in Kyiv, «… 09:15» on a machine
/// in UTC) is replaced, so the record is the same on every machine.
String _zoneless(String text) => text.replaceAll(
  RegExp(r'\b\d{2}\.\d{2}\.\d{4} \d{2}:\d{2}\b'),
  'ДД.ММ.РРРР ГГ:ХХ',
);

void _record(String name, TestApp app, {MenuHarness? menu}) =>
    _screens[name] = _snapshot(app.screen, menu: menu);

/// A server with the «Головне» panels, the section workplaces and their
/// signals, two documents in the journals (a posted sales invoice and a draft
/// bank receipt marked for deletion), the sales invoice [invoiceJson] as a
/// draft with its postings, and the counterparties.
FakeRpc _rpc() {
  final rpc = closingRpc()
    // The «Головне» panels.
    ..onValue('period.lock.get', {'org': orgId, 'lockDate': '2026-02-28'})
    ..onValue('vat.deadline.list', const <Object?>[])
    ..onValue('report.run', trialBalanceResult)
    ..on('report.keyBalance.list', (p) => demoKeyBalances(p['date']))
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (p) => {'values': p['values']})
    ..on('doc.list', (_) => page(_rows))
    ..onValue('doc.get', invoiceJson())
    ..on('doc.new', (_) => invoiceJson(id: null))
    ..on('doc.recalculate', (p) => p['doc'])
    ..onValue('doc.movements.get', movementsJson)
    ..on(
      'catalog.get',
      (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
    );
  fakeWorkspace(rpc);
  fakeSignals(rpc, const {});
  return rpc;
}

final _rows = <JsonMap>[
  {
    'id': invoiceId,
    'type': 'trade.sales_invoice',
    'typeLabel': 'Реалізація товарів і послуг',
    'number': 'РН-000012',
    'date': '2026-03-15',
    'status': 'POSTED',
    'deletionMark': false,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': 'Перша поставка',
  },
  {
    'id': paymentId,
    'type': 'cash.bank_receipt',
    'typeLabel': 'Надходження на банківський рахунок',
    'number': 'НБ-000004',
    'date': '2026-03-20',
    'status': 'DRAFT',
    'deletionMark': true,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': '',
  },
];

/// Counts the scenarios declared and those that ran to the end: a partial run
/// (`--name`, `--plain-name`) checks and rewrites only their screens, and a
/// scenario that failed halfway does not drop from the record the screens it
/// did not reach (`UI_CATALOG_UPDATE=1` keeps them as they were).
var _declared = 0;
var _ran = 0;

void _scenario(String description, Future<void> Function(WidgetTester) body) {
  _declared++;
  testWidgets(description, (tester) async {
    await body(tester);
    _ran++;
  });
}

String _encode(Map<String, Object?> screens) =>
    '${const JsonEncoder.withIndent(' ').convert({'about': 'The words of the main screens of the client as the harnesses '
        'see them: test/qa/ui_catalog_test.dart writes it '
        '(UI_CATALOG_UPDATE=1); the tools of the testers read it.', 'screens': screens})}\n';

void main() {
  final update = Platform.environment['UI_CATALOG_UPDATE'] == '1';

  tearDownAll(() {
    final file = File(_file);
    final known = file.existsSync()
        ? asJsonMap(asJsonMap(jsonDecode(file.readAsStringSync()))['screens'])
        : const <String, Object?>{};
    final all = _ran == _declared;
    // A partial run keeps the screens of the scenarios it did not run.
    final made = SplayTreeMap<String, Object?>.of({
      if (!all) ...known,
      ..._screens,
    });
    if (update) {
      file.writeAsStringSync(_encode(made));
      return;
    }
    final changed = [
      for (final s in {...made.keys, ...known.keys})
        if (jsonEncode(made[s]) != jsonEncode(known[s])) s,
    ];
    if (changed.isEmpty) return;
    fail(
      'The screens say something else than engine/app/$_file (changed: '
      '${changed.join(', ')}). Rewrite the record: $_update — then '
      'the tools of the testers name the texts that use the old words.',
    );
  });

  _scenario('the login screen and its «Керування базами…»', (tester) async {
    final rpc = withServerAdmin(
      withAuth(standardRpc(), serverAdmin: serverAdminSet)
        ..onValue('infobase.list', registryJson),
    );
    final app = await pumpApp(tester, rpc, location: '/catalogs');
    final login = app.login;
    _record('login', app);
    await login.openBases();
    _record('login.bases-password', app);
    await ServerPasswordDialogHarness.on(app.screen).enter('admin123');
    _record('login.bases', app);
  });

  _scenario('the top bar and its «⋮»', (tester) async {
    final app = await pumpApp(tester, _rpc());
    _record('shell', app);
    final menu = await app.shell.openAppMenu();
    _record('shell.app-menu', app, menu: menu);
    await menu.keys.escape();
  });

  _scenario('the top bar of a phone: «☰»', (tester) async {
    final app = await pumpApp(tester, _rpc(), window: WindowSize.phone);
    _record('shell.phone', app);
  });

  _scenario('the workplace of a section: «Створити», «Нещодавні» and '
      'their «Колонки…»', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/section/sales',
      window: const Size(1440, 900),
    );
    _record('section', app);
    final section = app.harness(SectionPageHarness.kind);
    await section.openIndex();
    _record('section.index', app);
    await section.bar.toggle.tap();
    await section.recentBlock.table.openHeaderMenu();
    _record('section.recent-columns', app, menu: MenuHarness(tester));
  });

  _scenario('a journal and the menu of its header', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents?type=trade.sales_invoice',
    );
    _record('journal', app);
    final journal = app.journal;
    await journal.table.openHeaderMenu();
    _record('journal.columns', app, menu: MenuHarness(tester));
  });

  _scenario('«Створити» of the journal of every kind: «Вид документа»', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    await app.journal.createButton.tap();
    _record('journal.create-type', app);
  });

  _scenario('a document form: «Провести ▾» and its menu, «⋮», the '
      'postings panel', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    _record('document', app);
    final main = await form.openMainMenu();
    _record('document.post-menu', app, menu: main);
    await main.keys.escape();
    final more = await form.openMore();
    _record('document.more', app, menu: more);
    await more.keys.escape();
    await form.togglePostings();
    _record('document.postings', app);
  });

  _scenario('the window of a choice (F4 of a reference field)', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    await app.documentForm.field('counterparty').openPicker();
    _record('document.picker', app);
  });

  _scenario('a report (the trial balance) made', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance',
    );
    await app.report.run();
    _record('report', app);
  });

  _scenario('«Закриття періоду» of a month', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/closing?period=2026-03',
    );
    _record('closing', app);
  });

  _scenario('a new document', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/new/trade.sales_invoice',
    );
    _record('document.new', app);
  });

  _scenario('a card of a catalog: «Записати і закрити ▾» and its menu', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/counterparty/$alphaId',
    );
    _record('catalog-item', app);
    final menu = await app.catalogItem.saveSplit.openMenu();
    _record('catalog-item.save-menu', app, menu: menu);
    await menu.keys.escape();
  });
}
