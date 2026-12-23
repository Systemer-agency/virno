// Tests «Повідомити про проблему»: the shortcut Ctrl+Shift+B in the shell, on
// the login screen and over a dialog, the top bar button, the fields, the
// screenshot checkbox and its preview, «Що буде надіслано», Ctrl+Enter, Esc,
// the states after sending, the context sent, and the marks on the screenshot,
// burned into the PNG that is sent.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/url_opener.dart';
import 'package:oblik/features/bug_report/bug_report_dialog/bug_report_dialog.dart';
import 'package:oblik/features/bug_report/bug_report_scope.dart';

import '../../../harness_core/harness.dart';
import '../../../harness_core/screen_rules.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/png.dart';
import '../../../support/test_app.dart';
import 'bug_report_dialog_harness.dart';

/// A 1×1 PNG.
final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==',
);

const _sent = {
  'number': 123,
  'url': 'https://tracker.example.com/example-org/oblik/issues/123',
  'queued': false,
  'id': '20261107-101500-abcdef',
};

/// The server sends the reports to the server of reports of the program
/// (`bugReportsVia: RELAY`, the build of Community).
FakeRpc _relayRpc() {
  final rpc = standardRpc();
  final info = rpc.handlerOf('system.info.get')!;
  rpc.on(
    'system.info.get',
    (p) async => {
      ...asJsonMap(await info(p)),
      'bugReports': true,
      'bugReportsVia': 'RELAY',
      'bugReportEmail': 'team@example.com',
    },
  );
  return rpc;
}

Future<TestApp> _pump(
  WidgetTester tester,
  FakeRpc rpc, {
  String location = '/',
  Uint8List? screenshot,
  bool noScreenshot = false,
  List<String>? opened,
  List<(String, List<int>)>? saved,
  Size window = const Size(1600, 1000),
}) => pumpApp(
  tester,
  rpc,
  location: location,
  window: window,
  overrides: [
    screenshotTakerProvider.overrideWithValue(
      () async => noScreenshot ? null : (screenshot ?? _png),
    ),
    bugReportLinkOpenerProvider.overrideWithValue((url) async {
      opened?.add(url);
      return true;
    }),
    bugReportFileSaverProvider.overrideWithValue((
      name,
      bytes, {
      mimeType = '',
    }) async {
      saved?.add((name, bytes));
      return 'Файл збережено: /downloads/$name';
    }),
  ],
);

void main() {
  setUp(ClientDiagnostics.instance.clear);

  testWidgets('Ctrl+Shift+B opens the dialog with its fields and the '
      'screenshot taken before it', (tester) async {
    final rpc = standardRpc()..onValue('bug.report', _sent);
    final app = await _pump(tester, rpc);
    final screen = app.screen;
    expect(screen.bugReportDialog, isNotShown);
    await screen.keys.bugReport();
    final dialog = screen.bugReportDialog;
    expect(screen.count(BugReportDialogHarness.kind), 1);
    expect(dialog.title, 'Повідомити про проблему');
    expect(screen, showsText('Повідомити про проблему'));
    expect(screen, showsText('Що сталося *'));
    expect(screen, showsText('Опис'));
    // The title has the focus, so the user can type immediately.
    expect(dialog.titleField.hasFocus, isTrue);
    // The screenshot is on by default and previewed.
    expect(dialog.screenshot.isChecked, isTrue);
    expect(dialog.preview, isShown);
    // A second Ctrl+Shift+B does not open another one.
    await screen.keys.bugReport();
    expect(screen.count(BugReportDialogHarness.kind), 1);
    // Esc closes it, and nothing is sent.
    await screen.keys.escape();
    expect(screen.bugReportDialog, isNotShown);
    expect(rpc.count('bug.report'), 0);
  });

  testWidgets('a secret on the screen: no screenshot, and why in the words '
      'of whoever hid it; without them — the token of an agent', (
    tester,
  ) async {
    final owner = Object();
    final app = await _pump(tester, standardRpc());
    ClientDiagnostics.instance.showSecret(
      owner,
      reason: 'на екрані було те, що не йде у звіт',
    );
    await app.screen.keys.bugReport();
    var dialog = app.screen.bugReportDialog;
    expect(dialog.screenshot.isChecked, isFalse);
    expect(
      dialog.field('screenshot').label,
      'Додати знімок екрана (на екрані було те, що не йде у звіт — знімок '
      'не зроблено)',
    );
    await app.screen.keys.escape();
    ClientDiagnostics.instance
      ..hideSecret(owner)
      ..showSecret(owner);
    await app.screen.keys.bugReport();
    dialog = app.screen.bugReportDialog;
    expect(
      dialog.field('screenshot').label,
      'Додати знімок екрана (на екрані був токен агента — знімок не зроблено)',
    );
    await app.screen.keys.escape();
    ClientDiagnostics.instance.hideSecret(owner);
  });

  testWidgets('«Від імені» names the GitHub login of the own token, or the '
      'program token', (tester) async {
    JsonMap state(String source, {String? author}) => {
      'issues': {'source': source, 'configured': source == 'USER'},
      'files': {'source': 'BUILT_IN'},
      'repo': 'test-owner/reports',
      'filesRepo': 'test-owner/report-files',
      'author': ?author,
    };
    final rpc = standardRpc()
      ..onValue('bug.token.get', state('USER', author: 'tester-olena'));
    final app = await _pump(tester, rpc);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    expect(dialog.author, showsText('Від імені: @tester-olena (ваш токен)'));
    await app.screen.keys.escape();

    rpc.onValue('bug.token.get', state('BUILT_IN'));
    await app.screen.keys.bugReport();
    expect(
      app.screen.bugReportDialog.author,
      showsText('Від імені: вбудований токен програми'),
    );
  });

  testWidgets('without «bug.token.get» (an older server) the row is not '
      'shown', (tester) async {
    final app = await _pump(tester, standardRpc());
    await app.screen.keys.bugReport();
    expect(app.screen.bugReportDialog.author, isNotShown);
  });

  testWidgets('the top bar button opens it too', (tester) async {
    final app = await _pump(tester, standardRpc());
    final button = app.screen.bugReportButton;
    expect(button.tooltip, 'Повідомити про проблему (Ctrl+Shift+B)');
    await button.tap();
    expect(app.screen.count(BugReportDialogHarness.kind), 1);
  });

  testWidgets('a build without reports of its own: the button and '
      'Ctrl+Shift+B open the public page of issues, no dialog', (tester) async {
    // The open build names no repository of reports (`system.info.get`
    // `bugReports: false`): the server would refuse `bug.report`.
    const issues = 'https://github.com/example-org/oblik-ce/issues';
    final opened = <String>[];
    final rpc = standardRpc();
    final info = rpc.handlerOf('system.info.get')!;
    rpc.on(
      'system.info.get',
      (p) async => {
        ...asJsonMap(await info(p)),
        'bugReports': false,
        'issuesUrl': issues,
      },
    );
    final app = await pumpApp(
      tester,
      rpc,
      overrides: [
        urlOpenerProvider.overrideWithValue((url) async {
          opened.add(url);
          return true;
        }),
      ],
    );
    await app.screen.bugReportButton.tap();
    expect(opened, [issues]);
    await app.screen.keys.bugReport();
    expect(opened, [issues, issues]);
    expect(app.screen.bugReportDialog, isNotShown);
    expect(rpc.count('bug.report'), 0);
    expect(rpc.count('bug.token.get'), 0);
  });

  testWidgets('Ctrl+Enter sends the report with the context and shows the '
      'number of the issue', (tester) async {
    final opened = <String>[];
    final rpc = standardRpc()..onValue('bug.report', _sent);
    ClientDiagnostics.instance
      ..recordCall(
        method: 'doc.save',
        params: {
          'doc': {'type': 'trade.sales_invoice'},
          'password': 'never',
        },
        startedAt: DateTime(2026, 3, 20, 10),
        duration: const Duration(milliseconds: 41),
        errorCode: 1001,
        errorMessage: 'Не заповнено поле «Контрагент»',
      )
      ..recordError('snack', 'Не заповнено поле «Контрагент»');
    final app = await _pump(tester, rpc, location: '/catalogs', opened: opened);
    final screen = app.screen;
    await screen.keys.bugReport();
    final dialog = screen.bugReportDialog;

    // An empty title is refused before anything is sent.
    await screen.keys.submit();
    expect(dialog.titleField.errorText, 'Не заповнено поле «Що сталося»');
    expect(screen, showsText('Не заповнено поле «Що сталося»'));
    expect(rpc.count('bug.report'), 0);

    await dialog.titleField.enterText('  Не проводиться  ');
    await dialog.descriptionField.enterText(
      'Натиснула «Провести»\nОчікувала проводки',
    );
    await screen.keys.submit();

    final p = rpc.lastParams('bug.report');
    expect(p['title'], 'Не проводиться');
    expect(p['description'], 'Натиснула «Провести»\nОчікувала проводки');
    expect(p['source'], 'APP');
    expect(base64Decode(p['screenshot']! as String), _png);
    final c = asJsonMap(p['context']);
    expect(c['route'], '/catalogs');
    expect(c['platform'], isNotEmpty);
    expect(asJsonMap(c['window'])['width'], 1600);
    expect(asJsonMap(c['organization'])['name'], 'ТОВ «Приклад Трейд»');
    expect(c['period'], '2026-03');
    final calls = c['rpcCalls']! as List;
    final save = calls
        .map(asJsonMap)
        .firstWhere((x) => x['method'] == 'doc.save');
    expect(asJsonMap(save['error'])['code'], 1001);
    expect(asJsonMap(save['params'])['password'], '***');
    final errors = (c['errors']! as List).map(asJsonMap);
    expect(errors.any((e) => e['kind'] == 'snack'), isTrue);

    expect(screen, showsText('Повідомлення № 123 надіслано'));
    expect(screen, showsTextContaining('20261107-101500-abcdef'));
    await dialog.openButton.tap();
    expect(opened, [
      'https://tracker.example.com/example-org/oblik/issues/123',
    ]);
    // «Готово» has the focus: Enter closes the result
    await screen.keys.enter();
    expect(screen.bugReportDialog, isNotShown);
  });

  testWidgets('without the screenshot checkbox no screenshot is sent; a '
      'queued report says it will be sent later', (tester) async {
    final rpc = standardRpc()
      ..onValue('bug.report', {'queued': true, 'id': '20261107-101500-abcdef'});
    final app = await _pump(tester, rpc);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.titleField.enterText('Не друкується');
    await dialog.toggleScreenshot();
    expect(dialog.preview, isNotShown);
    await dialog.send();
    expect(rpc.lastParams('bug.report').containsKey('screenshot'), isFalse);
    expect(app.screen, showsText('Збережено, надішлемо пізніше'));
    expect(dialog.openButton, isNotShown);
    // An answer without a reason (an older server): no «Причина».
    expect(dialog.reason, isNotShown);
  });

  testWidgets('the server of reports of the program: the data of the base '
      'go only when ticked, the view shows exactly what goes', (tester) async {
    final rpc = _relayRpc()
      ..onValue('bug.report', {'queued': false, 'id': '20261107-101500-abcdef'})
      ..onValue('doc.get', invoiceJson());
    ClientDiagnostics.instance.recordCall(
      method: 'doc.save',
      params: {
        'doc': {'type': 'trade.sales_invoice', 'note': 'секретна примітка'},
      },
      startedAt: DateTime(2026, 3, 20, 10),
      duration: const Duration(milliseconds: 41),
    );
    final app = await _pump(tester, rpc, location: '/documents/$invoiceId');
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    expect(dialog.screenshot.isChecked, isTrue);
    expect(dialog.journal.isChecked, isTrue);
    expect(dialog.data.isChecked, isFalse);
    expect(dialog.author, isNotShown, reason: 'no GitHub account behind it');
    expect(rpc.count('bug.token.get'), 0);

    await dialog.journalView.tap();
    final shown = dialog.journalJson;
    expect(shown, contains('"route": "/documents/$invoiceId"'));
    expect(shown, contains('doc.save'));
    expect(shown, isNot(contains('секретна примітка')));
    expect(shown, isNot(contains('Приклад Трейд')));

    await dialog.titleField.enterText('Не друкується');
    await dialog.contactField.enterText('v@example.com');
    await dialog.send();
    final p = rpc.lastParams('bug.report');
    expect(p['includeData'], isFalse);
    expect(p['contact'], 'v@example.com');
    final c = asJsonMap(p['context']);
    expect(c.keys, isNot(contains('organization')));
    expect(c.keys, isNot(contains('page')));
    expect(c.keys, isNot(contains('user')));
    expect(jsonEncode(c), isNot(contains('секретна примітка')));
    expect(jsonEncode(c), isNot(contains('"params"')));
    expect(app.screen, showsText('Повідомлення надіслано'));
    expect(dialog.openButton, isNotShown);
  });

  testWidgets('ticked «Додати дані з бази» and the journal off: the data go, '
      'the calls do not', (tester) async {
    final rpc = _relayRpc()
      ..onValue('bug.report', {'queued': false, 'id': '20261107-101500-abcdef'})
      ..onValue('doc.get', invoiceJson());
    final app = await _pump(tester, rpc, location: '/documents/$invoiceId');
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.data.toggle();
    await dialog.journal.toggle();
    await dialog.titleField.enterText('Сума ПДВ не та');
    await dialog.send();
    final p = rpc.lastParams('bug.report');
    expect(p['includeData'], isTrue);
    final c = asJsonMap(p['context']);
    expect(asJsonMap(c['page'])['kind'], 'document');
    expect(asJsonMap(c['organization'])['name'], 'ТОВ «Приклад Трейд»');
    expect(c.keys, isNot(contains('rpcCalls')));
    expect(c.keys, isNot(contains('errors')));
    expect(c['route'], '/documents/$invoiceId');
  });

  testWidgets('«Зберегти у файл»: a ZIP with the text, the context and the '
      'screenshot, and where to mail it; nothing is sent', (tester) async {
    final saved = <(String, List<int>)>[];
    final rpc = _relayRpc();
    final app = await _pump(tester, rpc, saved: saved);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.titleField.enterText('Не друкується');
    await dialog.fileButton.tap();
    expect(rpc.count('bug.report'), 0);
    final (name, bytes) = saved.single;
    expect(name, startsWith('chekchek-report-'));
    expect(name, endsWith('.zip'));
    final text = latin1.decode(bytes);
    for (final entry in ['README.txt', 'report.json', 'screenshot.png']) {
      expect(text, contains(entry), reason: entry);
    }
    expect(
      utf8.decode(bytes, allowMalformed: true),
      contains('team@example.com'),
    );
    expect(app.screen, showsText('Повідомлення збережено у файл'));
    expect(dialog.savedTo, showsTextContaining('/downloads/chekchek-report-'));
    expect(app.screen, showsTextContaining('team@example.com'));
  });

  testWidgets('a queued report of the server of reports offers the file', (
    tester,
  ) async {
    final saved = <(String, List<int>)>[];
    final rpc = _relayRpc()
      ..onValue('bug.report', {
        'queued': true,
        'id': '20261107-101500-abcdef',
        'reason': 'немає зв\'язку з chekchek.com.ua',
      });
    final app = await _pump(tester, rpc, saved: saved, noScreenshot: true);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.titleField.enterText('Не друкується');
    await dialog.send();
    expect(app.screen, showsText('Збережено, надішлемо пізніше'));
    await dialog.fileButton.tap();
    expect(saved.single.$1, endsWith('.zip'));
    expect(latin1.decode(saved.single.$2), isNot(contains('screenshot.png')));
  });

  testWidgets('a server of the team: no contact, no file, the data go as '
      'before', (tester) async {
    final app = await _pump(tester, standardRpc());
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    expect(dialog.contactField, isNotShown);
    expect(dialog.data.isChecked, isTrue);
    expect(dialog.fileButton, isNotShown);
  });

  testWidgets('a queued report shows why it waits', (tester) async {
    final rpc = standardRpc()
      ..onValue('bug.report', {
        'queued': true,
        'id': '20261107-101500-abcdef',
        'reason': 'GitHub відповів 401: Bad credentials',
      });
    final app = await _pump(tester, rpc);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.titleField.enterText('Не друкується');
    await dialog.send();
    expect(app.screen, showsText('Збережено, надішлемо пізніше'));
    expect(
      dialog.reason,
      showsText('Причина: GitHub відповів 401: Bad credentials'),
    );
    expect(dialog.openButton, isNotShown);
  });

  testWidgets('«Що буде надіслано» lists the collected context', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await _pump(tester, rpc, location: '/documents/$invoiceId');
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    expect(app.screen, showsText('Що буде надіслано'));
    expect(dialog.details, showsText('Що буде надіслано'));
    expect(dialog.summary, isNotShown);
    await dialog.openDetails();
    expect(dialog.summary, isShown);
    for (final label in [
      'Програма',
      'Вікно',
      'Сторінка',
      'Організація',
      'Останні виклики сервера',
      'Відкрите на сторінці',
      'Сервер додасть',
    ]) {
      expect(
        dialog.summary,
        showsTextContaining(label, times: null),
        reason: label,
      );
    }
    expect(app.screen, showsTextContaining('документ (усі поля й рядки)'));
  });

  testWidgets('«Що буде надіслано» names the calls still running and what '
      'the page before a reload left', (tester) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await _pump(tester, rpc, location: '/documents/$invoiceId');
    final running = ClientDiagnostics.instance.callStarted(
      method: 'review.signal.list',
      requestId: 'r-1',
    );
    ClientDiagnostics.instance.previousPage = {
      'rpcCalls': [
        {'method': 'doc.list', 'durationMs': 7},
      ],
      'pendingCalls': [
        {'method': 'doc.get', 'runningMs': 9000},
      ],
    };
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.openDetails();
    expect(
      dialog.summary,
      showsTextContaining('Виклики сервера, що ще виконуються'),
    );
    expect(dialog.summary, showsTextContaining('review.signal.list —'));
    expect(dialog.summary, showsTextContaining('До перезавантаження сторінки'));
    expect(
      dialog.summary,
      showsTextContaining('викликів сервера: 1, не дочекалися відповіді: 1'),
    );
    ClientDiagnostics.instance.callEnded(running);
  });

  testWidgets('the open document goes into the context as JSON', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('doc.get', invoiceJson())
      ..onValue('bug.report', _sent);
    final app = await _pump(tester, rpc, location: '/documents/$invoiceId');
    await app.screen.keys.bugReport();
    await app.screen.bugReportDialog.titleField.enterText('Сума ПДВ не та');
    await app.screen.keys.submit();
    final page = asJsonMap(
      asJsonMap(rpc.lastParams('bug.report')['context'])['page'],
    );
    expect(page['kind'], 'document');
    final data = asJsonMap(page['data']);
    expect(data['id'], invoiceId);
    expect(data['header'], isA<Map<String, Object?>>());
    expect(data['unsavedChanges'], isFalse);
  });

  testWidgets('the call log and the messages go without personal data: '
      'IBAN, РНОКПП, names of people, phones, e-mails', (tester) async {
    final rpc = standardRpc()..onValue('bug.report', _sent);
    ClientDiagnostics.instance.recordCall(
      method: 'org.create',
      params: {
        'draft': {
          'kind': 'FOP',
          'organization': {
            'name': 'ФОП Тестовенко Ольга',
            'edrpou': '3111111116',
            'directorName': 'Ольга ТЕСТОВЕНКО',
            'phone': '+380 44 000 0067',
            'email': 'olga@example.com',
          },
          'bankAccounts': [
            {'iban': 'UA213223130000026007233566001'},
          ],
        },
      },
      startedAt: DateTime(2026, 3, 20, 10),
      duration: const Duration(milliseconds: 41),
      errorCode: 1001,
      errorMessage:
          'Банківські рахунки, рядок 1: IBAN «UA21 3223 1300 0002 6007 2335 '
          '6600 1»: контрольна сума не збігається',
    );
    final app = await _pump(tester, rpc);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.openDetails();
    expect(dialog.summary, showsTextContaining('Персональні дані'));
    await dialog.titleField.enterText('Не створюється ФОП');
    await app.screen.keys.submit();
    final c = asJsonMap(rpc.lastParams('bug.report')['context']);
    final call = (c['rpcCalls']! as List).map(asJsonMap).single;
    final text = jsonEncode(call);
    for (final secret in [
      'UA213223130000026007233566001',
      'UA21 3223 1300 0002 6007 2335 6600 1',
      '3111111116',
      'Тестовенко',
      'ТЕСТОВЕНКО',
      'olga@example.com',
      '000 0067',
    ]) {
      expect(text, isNot(contains(secret)), reason: secret);
    }
    final org = asJsonMap(
      asJsonMap(asJsonMap(call['params'])['draft'])['organization'],
    );
    // The shape is kept for triage: the length, the first and last digit.
    expect(org['edrpou'], '3********6');
    expect(org['name'], 'ФОП Т. О.');
    final bank = asJsonMap(
      (asJsonMap(asJsonMap(call['params'])['draft'])['bankAccounts']! as List)
          .single,
    );
    expect(bank['iban'], 'UA21322313***************6001');
    expect(asJsonMap(call['error'])['message'], contains('UA21322313'));
  });

  testWidgets('a failure of the server keeps the typed text', (tester) async {
    final rpc = standardRpc()
      ..onError(
        'bug.report',
        const RpcException(
          code: RpcErrorCode.network,
          message: 'Немає з\'єднання з сервером',
        ),
      );
    final app = await _pump(tester, rpc);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.titleField.enterText('Зник зв\'язок');
    await app.screen.keys.submit();
    expect(dialog.error, isShown);
    expect(dialog.titleField.text, 'Зник зв\'язок');
    expect(app.screen, showsText('Зник зв\'язок'));
    expect(dialog.sendButton, isShown);
  });

  testWidgets(
    'the arrows move the caret in «Що сталося» and «Опис», ↑ ↓ go between the lines of «Опис»',
    (tester) async {
      final app = await _pump(tester, standardRpc());
      await app.screen.keys.bugReport();
      final dialog = app.screen.bugReportDialog;
      final keys = app.screen.keys;

      await dialog.titleField.enterText('Не проводиться');
      expect(dialog.titleField.caret, 14);
      await keys.arrowLeft();
      await keys.arrowLeft();
      expect(dialog.titleField.caret, 12);
      await keys.arrowRight();
      expect(dialog.titleField.caret, 13);
      // The arrows stay in the field, and the focus does not move to «Опис».
      expect(dialog.titleField.hasFocus, isTrue);

      await dialog.descriptionField.focus();
      await dialog.descriptionField.enterText('Перший рядок\nДругий');
      expect(dialog.descriptionField.caret, 19);
      await keys.arrowUp();
      // Up to the first line, in the same column.
      expect(dialog.descriptionField.caret, 6);
      expect(dialog.descriptionField.hasFocus, isTrue);
      await keys.arrowRight();
      expect(dialog.descriptionField.caret, 7);
      await keys.arrowDown();
      expect(dialog.descriptionField.caret, 19);
      await keys.arrowLeft();
      expect(dialog.descriptionField.caret, 18);
      expect(dialog.descriptionField.hasFocus, isTrue);
    },
  );

  testWidgets('without a screenshot the checkbox is off and disabled', (
    tester,
  ) async {
    final app = await _pump(tester, standardRpc(), noScreenshot: true);
    await app.screen.keys.bugReport();
    final box = app.screen.bugReportDialog.screenshot;
    expect(box.isChecked, isFalse);
    expect(box.isEnabled, isFalse);
    expect(app.screen, showsTextContaining('не вдалося зробити'));
  });

  testWidgets('Ctrl+Shift+B works over another dialog', (tester) async {
    final app = await _pump(tester, standardRpc());
    final screen = app.screen;
    await screen.keys.palette();
    expect(screen.materialDialogCount, 1, reason: 'the palette is open');
    await screen.keys.bugReport();
    expect(screen.count(BugReportDialogHarness.kind), 1);
    expect(screen.materialDialogCount, 2);
    // The report's title has the keyboard.
    expect(screen.bugReportDialog.titleField.hasFocus, isTrue);
  });

  testWidgets('over a dialog the bug button stays clickable on its place', (
    tester,
  ) async {
    final app = await _pump(tester, standardRpc());
    final screen = app.screen;
    // No dialog: only the button of the top bar.
    expect(screen.dialogBugReportButton, isNotShown);
    await screen.keys.palette();
    expect(screen.materialDialogCount, 1, reason: 'the palette is open');
    final over = screen.dialogBugReportButton;
    expect(over, isShown);
    expect(over.tooltip, 'Повідомити про проблему (Ctrl+Shift+B)');
    // Drawn exactly over the top bar's button, which the barrier covers.
    expect(over.rect, screen.bugReportButton.rect);
    await over.tap();
    expect(screen.count(BugReportDialogHarness.kind), 1);
    expect(screen.materialDialogCount, 2);
    // While the report is open the button is gone.
    expect(screen.dialogBugReportButton, isNotShown);
    await screen.keys.escape();
    expect(screen.count(BugReportDialogHarness.kind), 0);
    expect(screen.dialogBugReportButton, isShown);
    await screen.keys.escape();
    expect(screen.materialDialogCount, 0);
    expect(screen.dialogBugReportButton, isNotShown);
  });

  // One rule for every overlay: over a dialog, a menu of a dialog and a bottom
  // sheet «Повідомити про проблему» is under the dimming like the rest of the
  // page (it must not shine over the dimmed page of «Період» or of the menu of
  // a cell), yet takes a click; under the mouse it lights up. A popup menu dims
  // nothing and adds no copy.
  for (final (overlay, open) in <(String, WidgetBuilder)>[
    (
      'a dialog',
      (_) => const AppDialog(title: 'Період', child: SizedBox(height: 80)),
    ),
    (
      'a menu of a dialog',
      (_) => DrillMenuDialog<String>(
        title: 'Розшифрування',
        options: const [
          DrillMenuOption(value: 'open', label: 'Відкрити документ'),
        ],
      ),
    ),
    (
      'a bottom sheet',
      (_) => const AppSheet(title: 'Створити', child: SizedBox(height: 80)),
    ),
  ]) {
    testWidgets('over $overlay the bug button is dimmed with the page, takes '
        'a click and lights up under the mouse', (tester) async {
      for (final window in [const Size(1440, 900), WindowSize.phone]) {
        final app = await _pump(tester, standardRpc(), window: window);
        final screen = app.screen;
        showAppDialog<Object>(
          screen.first(WidgetHarness.ofType<Scaffold>()).element,
          builder: open,
        ).ignore();
        await screen.settle();
        final over = screen.dialogBugReportButton;
        expect(over, isShown);
        expect(over.rect, screen.bugReportButton.rect);
        // Over a page on a phone the top bar is hidden, not dimmed, so the
        // button is lit on the header, in the strip kept for it.
        final page = overlay == 'a dialog' && window == WindowSize.phone;
        expect(screen.dialogBugReportLight, page ? 1 : 0);
        await over.hover();
        expect(screen.dialogBugReportLight, 1);
        await over.tap();
        expect(screen.count(BugReportDialogHarness.kind), 1);
        // While the report is open the copy is gone; back over the overlay.
        expect(screen.dialogBugReportButton, isNotShown);
        await screen.keys.escape();
        expect(screen.count(BugReportDialogHarness.kind), 0);
        expect(screen.dialogBugReportButton, isShown);
      }
    });
  }

  // The copy is outside the dialog, so Tab from the last control of a modal
  // dialog could reach it. It must not, or the dialog takes the focus back onto
  // its bare scope and one Tab is lost on every round. A screen reader hears
  // one button: the copy, not the one under the barrier too.
  testWidgets('Tab goes round inside a dialog and never to the bug button '
      'over it; a screen reader hears that button once', (tester) async {
    final semantics = tester.ensureSemantics();
    for (final window in [const Size(1440, 900), WindowSize.phone]) {
      final app = await _pump(tester, standardRpc(), window: window);
      final screen = app.screen;
      showAppDialog<Object>(
        screen.first(WidgetHarness.ofType<Scaffold>()).element,
        builder: (context) => AppDialog(
          title: 'Період',
          primary: DialogPrimary.button(
            onPressed: () {},
            label: const Text('OK'),
          ),
          child: const TextField(autofocus: true),
        ),
      ).ignore();
      await screen.settle();
      expect(screen.dialogBugReportButton, isShown);
      expect(screen.bugReportButtonsHeard, 1);
      for (var i = 0; i < 8; i++) {
        await screen.keys.tab();
        expect(
          screen.dialog.hasFocus,
          isTrue,
          reason: 'Tab ${i + 1}: ${screen.focusedDescription}',
        );
      }
      await screen.keys.escape();
    }
    semantics.dispose();
  });

  // The print preview is a full-size frame with its own header (the button must
  // not cover «Друкувати»). It starts under the top bar on a desktop as on a
  // phone; the bar shows dimmed above it, the button with it, and nothing of
  // the frame is under the button.
  testWidgets('a frame of the full size starts under the top bar: the bug '
      'button is dimmed above it and covers none of its header', (
    tester,
  ) async {
    for (final window in [const Size(1440, 900), WindowSize.phone]) {
      final app = await _pump(tester, standardRpc(), window: window);
      final screen = app.screen;
      showAppDialog<Object>(
        screen.first(WidgetHarness.ofType<Scaffold>()).element,
        builder: (_) => const AppDialog.frame(
          key: Key('preview'),
          size: DialogSize.full,
          child: SizedBox.expand(),
        ),
      ).ignore();
      await screen.settle();
      final over = screen.dialogBugReportButton;
      expect(over, isShown);
      expect(screen.dialogBugReportLight, 0);
      expect(screen.dialog.fillsWindow, isFalse);
      expect(
        screen.dialog.frameRect.top,
        greaterThanOrEqualTo(over.rect.bottom),
      );
      await screen.keys.escape();
    }
  });

  // On a phone the bug button must not cover the header of a dialog that fills
  // the window («Історія змін» of a card, «Друк таблиці з екрана…»). A
  // full-size window on a desktop and a page on a phone keep their header out
  // of the button's strip.
  testWidgets('a dialog that fills the window: the bug button covers '
      'nothing of its header, on a desktop and on a phone', (tester) async {
    for (final window in [const Size(1440, 900), WindowSize.phone]) {
      final app = await _pump(tester, standardRpc(), window: window);
      final screen = app.screen;
      showAppDialog<Object>(
        screen.first(WidgetHarness.ofType<Scaffold>()).element,
        builder: (_) => AppDialog(
          title: 'Історія змін: ТОВ «Торговельний дім «Південний Буг»»',
          size: DialogSize.full,
          primary: DialogPrimary.button(
            label: const Text('OK'),
            onPressed: () {},
          ),
          child: const SizedBox.expand(),
        ),
      ).ignore();
      await screen.settle();
      expect(screen.dialogBugReportButton, isShown);
      expect(screen.headerBreaches(), isEmpty, reason: '$window');
      await screen.keys.escape();
    }
  });

  testWidgets('a popup menu dims nothing: no copy of the bug button', (
    tester,
  ) async {
    final app = await _pump(tester, standardRpc());
    await app.shell.openAppMenu();
    expect(app.screen.dialogBugReportButton, isNotShown);
    await app.screen.keys.escape();
  });

  testWidgets('the login screen has the button and the shortcut', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc())..onValue('bug.report', _sent);
    final app = await _pump(tester, rpc, location: '/catalogs');
    expect(app.location, startsWith('/login'));
    expect(app.login.bugReportButton, isShown);
    await app.screen.keys.bugReport();
    expect(app.screen.count(BugReportDialogHarness.kind), 1);
    await app.screen.bugReportDialog.titleField.enterText('Не входить');
    await app.screen.keys.submit();
    final c = asJsonMap(rpc.lastParams('bug.report')['context']);
    expect(c['route'], startsWith('/login'));
    // Nothing that needs a session was requested to collect it.
    expect(rpc.count('meta.model'), 0);
    expect(app.screen, showsText('Повідомлення № 123 надіслано'));
  });

  testWidgets('the screenshot of the app boundary is a PNG', (tester) async {
    await pumpApp(tester, standardRpc());
    final png = await tester.runAsync(() => captureBoundary(appBoundaryKey));
    expect(png, isNotNull);
    expect(png!.sublist(0, 8), [137, 80, 78, 71, 13, 10, 26, 10]);
  });

  testWidgets('marks drawn on the screenshot go burned into the PNG at its '
      'full size; the original without them is not sent; the context is '
      'masked as before', (tester) async {
    final shot = (await tester.runAsync(() => solidPng(1600, 1000)))!;
    final rpc = standardRpc()..onValue('bug.report', _sent);
    ClientDiagnostics.instance.recordCall(
      method: 'org.create',
      params: {
        'draft': {
          'bankAccounts': [
            {'iban': 'UA213223130000026007233566001'},
          ],
        },
      },
      startedAt: DateTime(2026, 3, 20, 10),
      duration: const Duration(milliseconds: 41),
    );
    final app = await _pump(tester, rpc, screenshot: shot);
    final screen = app.screen;
    await screen.keys.bugReport();
    final dialog = screen.bugReportDialog;
    expect(dialog.markupButton.label, 'Позначити на знімку');
    expect(dialog.previewImage.marks, isEmpty);

    await dialog.openMarkup();
    final editor = screen.markupEditor;
    expect(screen.markupDialog.title, 'Позначити на знімку екрана');
    // The editor is over the whole window, the report under it.
    expect(screen.markupDialog.frameRect.size, const Size(1600, 1000));
    await editor.keys.press(LogicalKeyboardKey.digit3);
    await editor.draw(const Offset(200, 200), const Offset(800, 600));
    expect(editor.marks, hasLength(1));
    // Esc closes only the editor and keeps the mark.
    await screen.keys.escape();
    expect(screen.count(MarkupEditorHarness.kind), 0);
    expect(screen.count(BugReportDialogHarness.kind), 1);
    expect(dialog.previewImage.marks, hasLength(1));
    expect(dialog.markupButton.label, 'Змінити позначки (1)');

    await dialog.titleField.enterText('Не та сума');
    await dialog.sendBurningMarks();
    expect(screen, showsText('Повідомлення № 123 надіслано'));
    final p = rpc.lastParams('bug.report');
    final sent = base64Decode(p['screenshot']! as String);
    expect(sent, isNot(shot));
    final pixels = await tester.runAsync(
      () async => (await decodePng(shot), await decodePng(sent)),
    );
    final (before, after) = pixels!;
    expect((after.width, after.height), (1600, 1000));
    // The rectangle 200,200 – 800,600: its edges red, the rest untouched.
    expect(after.isRed(200, 400), isTrue);
    expect(after.isRed(500, 600), isTrue);
    expect(after.isWhite(500, 400), isTrue);
    expect(after.isWhite(1200, 800), isTrue);
    expect(after.differingFrom(before), greaterThan(0));
    // The context is masked the same way as without the marks.
    final text = jsonEncode(p['context']);
    expect(text, isNot(contains('UA213223130000026007233566001')));
    expect(text, contains('UA21322313***************6001'));
  });

  testWidgets('the marks stay when the editor is opened again from the '
      'preview; Ctrl+Z there takes one back; without the screenshot none is '
      'sent', (tester) async {
    final shot = (await tester.runAsync(() => solidPng(1600, 1000)))!;
    final rpc = standardRpc()..onValue('bug.report', _sent);
    final app = await _pump(tester, rpc, screenshot: shot);
    final screen = app.screen;
    await screen.keys.bugReport();
    final dialog = screen.bugReportDialog;
    // From the keyboard: the button, Enter.
    await dialog.markupButton.focus();
    await screen.keys.enter();
    final editor = screen.markupEditor;
    await editor.draw(const Offset(100, 100), const Offset(600, 400));
    await editor.keys.press(LogicalKeyboardKey.digit2);
    await editor.draw(const Offset(900, 500), const Offset(1300, 900));
    await screen.markupDone.tap();
    expect(dialog.markupButton.label, 'Змінити позначки (2)');

    await dialog.openMarkupFromPreview();
    expect(screen.markupEditor.marks, hasLength(2));
    await screen.markupEditor.undo();
    await screen.keys.escape();
    expect(dialog.previewImage.marks.map((m) => m.tool), [MarkTool.arrow]);

    await dialog.toggleScreenshot();
    expect(dialog.preview, isNotShown);
    expect(dialog.markupButton, isNotShown);
    await dialog.titleField.enterText('Без знімка');
    await dialog.send();
    expect(rpc.lastParams('bug.report').containsKey('screenshot'), isFalse);
  });
}
