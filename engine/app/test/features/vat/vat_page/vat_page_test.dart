import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/decimal_arithmetic.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/target_opener.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';
import 'vat_page_harness.dart';

const nbsp = ' ';

const tn1 = '0192f000-0000-7000-8000-000000000f01';
const tn2 = '0192f000-0000-7000-8000-000000000f02';
const tn3 = '0192f000-0000-7000-8000-000000000f03';
const tn4 = '0192f000-0000-7000-8000-000000000f04';
const generatedId = '0192f000-0000-7000-8000-000000000f05';

/// Stateful stand-in for mod-vat: submissions and explanations change the
/// statuses the registry returns afterwards.
class VatServer {
  VatServer(this.rpc) {
    rpc
      ..onValue('system.info.get', {
        'version': '0.1.0',
        'dbPath': 'demo.db',
        'modules': const <Object?>[],
        // Business date: 16 April 2026. March invoices dated 1–15 are due on 5
        // April (overdue); those dated 16–31 are due on 18 April (in 2 days).
        'today': '2026-04-16',
      })
      ..on('vat.erpnStatus.list', (_) => entries)
      ..on('vat.erpnStatusTotals.get', (_) => totals())
      ..on(
        'vat.deadline.list',
        (_) => [
          for (final e in entries)
            {
              'docId': e['docId'],
              'number': e['number'],
              'deadline': e['deadline'],
              'status': e['status'],
              'penalty': ?e['penalty'],
            },
        ],
      )
      ..on('vat.deadlineTotals.get', (_) => totals())
      ..on('vat.erpn.submit', (p) {
        final e = entries.firstWhere((e) => e['docId'] == p['id']);
        final outcome = submitOutcomes[p['id']]!;
        e['status'] = outcome['status'];
        e['penalty'] = outcome['penalty'];
        return outcome;
      })
      ..on('vat.erpn.explain', (p) {
        final e = entries.firstWhere((e) => e['docId'] == p['id']);
        e['status'] = 'REGISTERED';
        return {'status': 'REGISTERED'};
      });
  }

  /// The server's totals (`vat.erpnStatusTotals.get`, ПКУ п. 192.1): a
  /// decreasing РК counts with «−», as the server's `signed_change` adds them.
  JsonMap totals() {
    var total = Decimal.zero;
    var vat = Decimal.zero;
    var penalties = Decimal.zero;
    Decimal n(Object? v) => Decimal.tryParse('${v ?? 0}') ?? Decimal.zero;
    for (final e in entries) {
      final sign = e['kind'] == 'DECREASE' ? -1 : 1;
      total += n(e['total']) * Decimal.fromInt(sign);
      vat += n(e['vat']) * Decimal.fromInt(sign);
      penalties += n(e['penalty']);
    }
    return {
      'count': entries.length,
      'total': total.toStringAsFixed(2),
      'vat': vat.toStringAsFixed(2),
      'penalties': penalties.toStringAsFixed(2),
    };
  }

  final FakeRpc rpc;

  final entries = <JsonMap>[
    {
      'docId': tn1,
      'number': 'ПН-000001',
      'date': '2026-03-05',
      r'counterparty$': 'ТОВ «Альфа»',
      'status': 'NOT_SUBMITTED',
      'deadline': '2026-04-05',
      'penalty': '240.00',
    },
    {
      'docId': tn2,
      'number': 'ПН-000002',
      'date': '2026-03-20',
      r'counterparty$': 'ТОВ «Гамма»',
      'status': 'REGISTERED',
      'deadline': '2026-04-18',
      'penalty': '55.50',
      'regNumber': '9300123456',
      'reason': 'Зареєстровано 20.04.2026',
    },
    {
      'docId': tn3,
      'number': 'ПН-000003',
      'date': '2026-03-25',
      r'counterparty$': 'ТОВ «Дельта»',
      'status': 'SUSPENDED',
      'deadline': '2026-04-18',
      'penalty': '0.00',
      'reason': 'Код УКТ ЗЕД 9403 відсутній у таблиці даних',
    },
    {
      'docId': tn4,
      'number': 'ПН-000004',
      'date': '2026-03-28',
      r'counterparty$': 'ТОВ «Альфа»',
      'status': 'REJECTED',
      'deadline': '2026-04-18',
      'penalty': '0.00',
      'reason': 'Не заповнено код УКТЗЕД',
    },
  ];

  final submitOutcomes = <String, JsonMap>{
    tn1: {
      'status': 'SUSPENDED',
      'reason': 'Сума ПН перевищує 1,5 середньої за 3 місяці',
      'deadline': '2026-04-05',
      'daysLate': 11,
      'penalty': '240.00',
    },
    tn4: {
      'status': 'REGISTERED',
      'deadline': '2026-04-18',
      'daysLate': 0,
      'penalty': '0.00',
    },
  };
}

FakeRpc vatRpc() {
  final rpc = standardRpc();
  VatServer(rpc);
  return rpc;
}

/// The VAT page at [location] and its harness.
Future<(TestApp, VatPageHarness)> _pumpVat(
  WidgetTester tester,
  FakeRpc rpc, {
  String location = '/vat',
  bool foldedMenu = false,
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: location,
    foldedMenu: foldedMenu,
  );
  return (app, app.harness(VatPageHarness.kind));
}

void main() {
  group('Реєстр ПН', () {
    testWidgets('loads the period registry with statuses, deadlines and '
        'penalties', (tester) async {
      final rpc = vatRpc();
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      expect(rpc.lastParams('vat.erpnStatus.list'), {
        'org': orgId,
        'period': '2026-03',
      });
      expect(registry, showsText('ПН-000001'));
      expect(registry, showsText('ТОВ «Гамма»'));
      expect(registry, showsText('Не подано'));
      expect(registry, showsText('Зареєстровано'));
      expect(registry, showsText('Зупинено'));
      expect(registry, showsText('Відмовлено'));
      // Penalties 240.00 + 55.50 = 295.50; zero penalties are not shown.
      expect(registry, showsText('240,00'));
      expect(registry, showsText('55,50'));
      expect(vat.screen, hidesText('0,00'));
      final summary = registry.summary;
      expect(summary, contains('Усього: 4'));
      expect(summary, contains('Не подано: 1'));
      expect(summary, contains('Зупинено: 1'));
      expect(summary, contains('Штрафи: 295,50 грн'));
      // ПН-000001 is due 05.04.2026 and today is 16.04.2026 → 11 days late.
      expect(registry, showsTooltip('Прострочено на 11 дн.'));
      // Unregistered ones due 18.04.2026 are two days away.
      expect(registry, showsTooltip('Залишилось 2 дн.', times: 2));
    });

    // On a phone held landscape the buttons of the registry took the height of
    // the tab, the table got no rows.
    testWidgets('on a phone held landscape the registry scrolls with its '
        'buttons, the table keeps its rows', (tester) async {
      final rpc = vatRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/vat',
        window: WindowSize.phoneLandscape,
      );
      final registry = app.harness(VatPageHarness.kind).registry;
      // The buttons scroll away: the table follows them.
      await registry.erpnDateField.ensureVisible();
      expect(registry.table.size.height, greaterThan(5 * DsSize.gridRow));
      await registry.table.ensureVisible();
      expect(registry, showsText('ПН-000001'));
    });

    testWidgets(
      'the registration number in ЄРПН has its column and every column fits the table at 1280×700',
      (tester) async {
        tester.view.physicalSize = const Size(1280, 700);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        final (_, vat) = await _pumpVat(tester, vatRpc(), foldedMenu: true);
        final table = vat.registry.table;
        const receipt = 'Рег. № / квитанція';
        expect(table.columns.last, receipt);
        // Registered: the number from the receipt, to check against M.E.Doc;
        // suspended or rejected: the reason.
        expect(
          table.columnTexts(receipt),
          containsAll([
            '9300123456',
            'Код УКТ ЗЕД 9403 відсутній у таблиці даних',
            'Не заповнено код УКТЗЕД',
          ]),
        );
        // The right edge of the table cuts off no column.
        expect(
          table.header(receipt).rect.right,
          lessThanOrEqualTo(table.rect.right + 0.5),
        );
      },
    );

    testWidgets('«Сформувати ПН за період» shows created and skipped items '
        'and opens a created invoice', (tester) async {
      final rpc = vatRpc()
        ..onValue('vat.taxInvoice.generate', {
          'created': [
            {
              'id': generatedId,
              'type': 'vat.tax_invoice',
              'org': orgId,
              'number': 'ПН-000005',
              'date': '2026-03-31',
              'status': 'DRAFT',
              'version': 1,
              'header': {r'counterparty$': 'ТОВ «Омега»'},
              'tables': const <String, Object?>{},
              'totals': {'total': '600.00', 'vat': '100.00'},
              'signedTotal': '600.00',
              'signedVat': '100.00',
            },
          ],
          'skipped': [
            {
              'reason': 'ПН за першою подією вже складено',
              r'contract$': 'Договір № 7',
            },
          ],
        })
        ..onValue('doc.get', invoiceJson());
      final (app, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      final before = rpc.count('vat.erpnStatus.list');

      await registry.generateButton.tap();
      expect(rpc.lastParams('vat.taxInvoice.generate'), {
        'org': orgId,
        'period': '2026-03',
      });
      expect(rpc.count('vat.erpnStatus.list'), before + 1);
      final result = registry.generateResultDialog;
      expect(result.title, 'Формування ПН: Березень 2026');
      expect(result, showsText('Створено податкових накладних: 1'));
      expect(result, showsText('ПН-000005 від 31.03.2026'));
      expect(result, showsText('ТОВ «Омега» • 600,00 грн • ПДВ 100,00'));
      expect(
        result,
        showsText('• Договір № 7: ПН за першою подією вже складено'),
      );

      await registry.openGeneratedButton(generatedId).tap();
      expect(app.location, '/documents/$generatedId');
    });

    // The month in the address is the month of the page (the working period the
    // top bar shows), not the working period before it (otherwise the link «ПН
    // за грудень» would form November).
    testWidgets('on the month of its address the page shows that month and '
        'forms invoices of it, as the working period', (tester) async {
      final rpc = vatRpc()
        ..onValue('vat.taxInvoice.generate', {
          'created': const <Object?>[],
          'skipped': const <Object?>[],
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/vat?tab=registry&period=2026-12',
        store: const {'session.period': '2026-11'},
      );
      final vat = app.harness(VatPageHarness.kind);
      // The month went to the working period, the address is the page alone.
      expect(app.location, '/vat?tab=registry');
      expect(app.harness(TopBarHarness.kind).period, showsText('Грудень 2026'));
      expect(vat.page.subtitle, endsWith('• Грудень 2026'));
      // The change is announced, since the journals and reports follow the
      // working period too.
      expect(
        app.screen.snack.message,
        'Робочий період — «Грудень 2026» (був «Листопад 2026»)',
      );
      expect(rpc.lastParams('vat.erpnStatus.list'), {
        'org': orgId,
        'period': '2026-12',
      });
      await vat.registry.generateButton.tap();
      expect(rpc.lastParams('vat.taxInvoice.generate'), {
        'org': orgId,
        'period': '2026-12',
      });
    });

    // The period stored in the database (ui.prefs) arrives after the month of
    // the address. It was read before that month was chosen, so the month of
    // the address wins, however the responses interleave.
    testWidgets('the month of the address wins over the period stored in the '
        'base that comes after it', (tester) async {
      final stored = Completer<Object?>();
      final rpc = vatRpc()..on('ui.prefs.get', (_) => stored.future);
      final app = await pumpApp(
        tester,
        rpc,
        location: '/vat?tab=registry&period=2026-12',
        store: const {'session.period': '2026-11'},
      );
      expect(app.harness(TopBarHarness.kind).period, showsText('Грудень 2026'));
      stored.complete({
        'values': {'workingPeriod': '2026-11'},
      });
      await tester.pumpAndSettle();
      expect(app.harness(TopBarHarness.kind).period, showsText('Грудень 2026'));
      expect(rpc.lastParams('vat.erpnStatus.list'), {
        'org': orgId,
        'period': '2026-12',
      });
      // The month was chosen, so it is stored: the next start of the database
      // opens December.
      expect(rpc.lastParams('ui.prefs.set'), {
        'values': {'workingPeriod': '2026-12'},
      });
    });

    testWidgets('the month of the address the browser already has wins over '
        'the period stored in the base', (tester) async {
      final rpc = vatRpc()
        ..onValue('ui.prefs.get', {
          'values': {'workingPeriod': '2026-11'},
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/vat?tab=registry&period=2026-12',
        store: const {'session.period': '2026-12'},
      );
      expect(app.location, '/vat?tab=registry');
      expect(app.harness(TopBarHarness.kind).period, showsText('Грудень 2026'));
      expect(rpc.lastParams('vat.erpnStatus.list'), {
        'org': orgId,
        'period': '2026-12',
      });
    });

    testWidgets('a link to «Сформувати ПН за період» on December opens the '
        'registry on December (a target on a month)', (tester) async {
      final rpc = vatRpc()
        ..on('ui.target.resolve', (p) {
          final target = asJsonMap(asJsonList(p['targets']).first);
          return {
            'items': [
              {
                'target': target,
                'exists': true,
                'available': true,
                'label': 'ПДВ → Сформувати ПН за період',
                'link': '/#/open?t=…',
                'shown': true,
              },
            ],
            'org': p['org'],
            'notes': <Object?>[],
          };
        })
        ..onValue('vat.taxInvoice.generate', {
          'created': const <Object?>[],
          'skipped': const <Object?>[],
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: openTargetLocation(
          const ProcessorTarget('vat.generate', period: '2026-12'),
        ),
        store: const {'session.period': '2026-11'},
      );
      expect(app.location, '/vat?tab=registry&action=generate');
      expect(app.harness(TopBarHarness.kind).period, showsText('Грудень 2026'));
      final vat = app.harness(VatPageHarness.kind);
      expect(rpc.lastParams('vat.erpnStatus.list'), {
        'org': orgId,
        'period': '2026-12',
      });
      await vat.registry.generateButton.tap();
      expect(rpc.lastParams('vat.taxInvoice.generate'), {
        'org': orgId,
        'period': '2026-12',
      });
    });

    testWidgets('Ins forms invoices from the keyboard', (tester) async {
      final rpc = vatRpc()
        ..onValue('vat.taxInvoice.generate', {
          'created': const <Object?>[],
          'skipped': const <Object?>[],
        });
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      await registry.selectRow('ПН-000002');
      await registry.generateWithKey();
      expect(rpc.count('vat.taxInvoice.generate'), 1);
      expect(
        registry.generateResultDialog,
        showsText(
          'Нових податкових накладних і розрахунків коригування не створено.',
        ),
      );
    });

    testWidgets('without the right «Сформувати» and «Надіслати» are disabled '
        'with the reason of the server; Ins and F7 say it', (tester) async {
      final noRun = refusalOf('Запуск', 'обробки «Реєстр ПН»');
      final rpc = vatRpc();
      refuseMethods(rpc, {
        'vat.taxInvoice.generate': noRun,
        'vat.erpn.submit': noRun,
      });
      final (app, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      expect(registry.generateButton.isEnabled, isFalse);
      expect(registry.generateButton.tooltip, contains(noRun));
      await registry.selectRow('ПН-000004'); // rejected: could be resent
      final submit = await registry.command('submit');
      expect(submit.enabled, isFalse);
      expect(submit.reason, contains(noRun));
      expect(registry.submitAllButton.isEnabled, isFalse);
      // The history reads only: not refused.
      expect((await registry.command('history')).enabled, isTrue);

      await registry.generateWithKey();
      expect(app.screen, showsText(noRun));
      await registry.submitWithKey();
      expect(rpc.count('vat.taxInvoice.generate'), 0);
      expect(rpc.count('vat.erpn.submit'), 0);
    });

    testWidgets('send to ЄРПН → suspended → explanation registers it', (
      tester,
    ) async {
      final rpc = vatRpc();
      final (app, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      await registry.selectRow('ПН-000001');
      await registry.choose('submit');
      expect(rpc.lastParams('vat.erpn.submit'), {'id': tn1});
      final result = registry.submitResultDialog;
      expect(result.title, 'ПН ПН-000001: результат реєстрації');
      expect(result, showsText('Сума ПН перевищує 1,5 середньої за 3 місяці'));
      expect(result, showsText('05.04.2026'));
      expect(result, showsText('11 дн.'));
      expect(result, showsText('240,00 грн'));

      await registry.submitResultExplainButton.tap();
      expect(
        registry.explainDialog.title,
        'Пояснення до зупиненої ПН ПН-000001',
      );

      // Too short explanations are refused locally.
      await registry.explainText.enterText('Поставка');
      await registry.explainSendButton.tap();
      expect(
        registry.explainDialog,
        showsText('Пояснення занадто коротке (щонайменше 20 символів)'),
      );
      expect(rpc.count('vat.erpn.explain'), 0);

      const text =
          'Поставка меблів за договором № 7, видаткова накладна РН-12, ТТН 45';
      await registry.explainText.enterText(text);
      await registry.explainSendButton.tap();
      expect(rpc.lastParams('vat.erpn.explain'), {'id': tn1, 'text': text});
      expect(
        app.screen,
        showsText('Пояснення до ПН ПН-000001 прийнято. Стан: Зареєстровано'),
      );
      // Both ПН-000001 and ПН-000002 are registered now.
      expect(registry, showsText('Зареєстровано', times: 2));
    });

    testWidgets('F8 named on «Пояснення (F8)» opens it from the date field '
        'of the registry too, for the row under the cursor', (tester) async {
      final rpc = vatRpc();
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      await registry.selectRow('ПН-000003'); // suspended
      // The keyboard moves to «Дата в ЄРПН»: the key of the button works from
      // any focus within its host.
      await registry.erpnDateField.focus();
      await registry.explainWithKey();
      expect(
        registry.explainDialog,
        showsText('Код УКТ ЗЕД 9403 відсутній у таблиці даних'),
      );
    });

    testWidgets('submit and explain follow the selected row state', (
      tester,
    ) async {
      final rpc = vatRpc();
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      await registry.selectRow('ПН-000002'); // registered
      expect((await registry.command('submit')).enabled, isFalse);
      expect((await registry.command('explain')).enabled, isFalse);

      await registry.selectRow('ПН-000003'); // suspended
      expect((await registry.command('submit')).enabled, isFalse);
      expect((await registry.command('explain')).enabled, isTrue);

      // F8 opens the explanation dialog with the suspension reason.
      await registry.explainWithKey();
      final explain = registry.explainDialog;
      expect(explain, showsText('Код УКТ ЗЕД 9403 відсутній у таблиці даних'));
      await explain.dismiss();

      await registry.selectRow('ПН-000004'); // rejected → can resend
      expect((await registry.command('submit')).enabled, isTrue);
      await registry.submitWithKey();
      expect(rpc.lastParams('vat.erpn.submit'), {'id': tn4});
      final result = registry.submitResultDialog;
      expect(result, showsText('Зареєстровано'));
      expect(result, showsText('немає'));
      expect(registry.submitResultExplainButton, isNotShown);
    });

    testWidgets('«Надіслати всі неподані» sends draft and rejected invoices '
        'and reports a failure per invoice', (tester) async {
      final rpc = vatRpc();
      final server = VatServer(rpc);
      rpc.on('vat.erpn.submit', (p) {
        if (p['id'] == tn1) {
          throw const RpcException(
            code: RpcErrorCode.businessRule,
            message: 'ПН не проведено',
          );
        }
        server.entries.firstWhere((e) => e['docId'] == tn4)['status'] =
            'REGISTERED';
        return server.submitOutcomes[tn4];
      });
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      await registry.submitAllButton.tap();
      expect(rpc.paramsOf('vat.erpn.submit'), [
        {'id': tn1},
        {'id': tn4},
      ]);
      final batch = registry.batchSubmitDialog;
      expect(batch.title, 'Надсилання ПН до ЄРПН');
      expect(batch, showsText('Надіслано'));
      expect(batch, showsText('• ПН-000001: ПН не проведено'));
    });

    testWidgets('a rejected РК sent again with all the unsent says why it is '
        'refused again', (tester) async {
      final rpc = vatRpc();
      final server = VatServer(rpc);
      server.submitOutcomes[tn1] = {
        'status': 'REGISTERED',
        'deadline': '2026-04-05',
        'registeredAt': '2026-04-16',
      };
      server.submitOutcomes[tn4] = {
        'status': 'REJECTED',
        'deadline': '2026-04-18',
        'reason': 'Не зазначено код УКТЗЕД / ДКПП (рядки 1)',
      };
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      await registry.submitAllButton.tap();
      final batch = registry.batchSubmitDialog;
      expect(
        batch.resultOf('ПН-000001'),
        'ПН-000001: Зареєстровано 16.04.2026',
      );
      expect(
        batch.resultOf('ПН-000004'),
        'ПН-000004: Відмовлено — Не зазначено код УКТЗЕД / ДКПП (рядки 1)',
      );
    });

    testWidgets('the rows of the registry are reached from the keyboard and '
        'a rejected one is sent again with F7', (tester) async {
      final rpc = vatRpc();
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      final table = registry.table;
      await table.focus();
      for (var i = 0; i < 4 && table.selectedIndex != 3; i++) {
        await registry.keys.arrowDown();
      }
      expect(table.selectedIndex, 3); // ПН-000004, rejected
      await registry.submitWithKey();
      expect(rpc.lastParams('vat.erpn.submit'), {'id': tn4});
    });

    testWidgets(
      '«Дата в ЄРПН» is the day of the simulated ЄРПН; a later invoice keeps its own date',
      (tester) async {
        final rpc = vatRpc();
        final (_, vat) = await _pumpVat(tester, rpc);
        final registry = vat.registry;
        expect(registry.erpnDateField.value, '2026-04-16');

        await registry.erpnDateField.commitText('02.04.2026');
        await registry.selectRow('ПН-000004');
        await registry.submitWithKey();
        expect(rpc.lastParams('vat.erpn.submit'), {
          'id': tn4,
          'date': '2026-04-02',
        });
        await registry.submitResultDialog.dismiss();

        // Then the batch sends every unsent one on the chosen day: here
        // ПН-000001 of 05.03 on 02.04.
        await registry.submitAllButton.tap();
        expect(rpc.lastParams('vat.erpn.submit'), {
          'id': tn1,
          'date': '2026-04-02',
        });
      },
    );

    testWidgets('a draft invoice is posted (after confirmation) before '
        'sending', (tester) async {
      final rpc = standardRpc();
      final server = VatServer(rpc);
      server.entries.first['posted'] = false;
      rpc.on('doc.post', (p) {
        server.entries.first['posted'] = true;
        return invoiceJson(status: 'POSTED');
      });
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      expect(registry, showsText('ПН-000001 (чернетка)'));

      await registry.selectRow('ПН-000001 (чернетка)');
      await registry.choose('submit');
      expect(registry.postBeforeSubmitDialog, isShown);
      expect(rpc.count('doc.post'), 0);

      // Cancel: nothing is sent.
      await registry.postBeforeSubmitDialog.cancel();
      expect(rpc.count('vat.erpn.submit'), 0);

      await registry.choose('submit');
      await registry.postBeforeSubmitOkButton.tap();
      expect(rpc.paramsOf('doc.post'), [
        {'id': tn1},
      ]);
      // Dated before the business date: submitted "today" (no date).
      expect(rpc.lastParams('vat.erpn.submit'), {'id': tn1});
    });

    testWidgets('«Надіслати всі неподані» in a locked period names the '
        'drafts it cannot post and sends only the rest', (tester) async {
      final rpc = standardRpc()
        ..onValue('period.lock.get', {'org': 'o', 'lockDate': '2026-03-10'});
      final server = VatServer(rpc);
      // РК-000001 of 05.03 is a draft in the period locked up to 10.03.
      server.entries.first
        ..['posted'] = false
        ..['number'] = 'РК-000001'
        ..['type'] = 'vat.tax_adjustment'
        ..['kind'] = 'DECREASE';
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      await registry.submitAllButton.tap();
      final dialog = registry.postBeforeSubmitDialog;
      expect(dialog.title, 'Надіслати решту?');
      expect(
        dialog,
        showsTextContaining(
          'Розрахунок коригування РК-000001 — у закритому періоді (дата '
          'заборони змін 10.03.2026): його не буде проведено й надіслано',
        ),
      );
      await registry.postBeforeSubmitOkButton.tap();
      expect(rpc.count('doc.post'), 0);
      expect(rpc.paramsOf('vat.erpn.submit'), [
        {'id': tn4},
      ]);
      expect(registry.batchSubmitDialog, isNot(showsText('PERIOD_LOCKED')));
    });

    testWidgets('an invoice dated after the business date is submitted on '
        'its own date', (tester) async {
      final rpc = standardRpc();
      final server = VatServer(rpc);
      server.entries.first['date'] = '2026-04-20';
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      await registry.selectRow('ПН-000001');
      await registry.choose('submit');
      expect(rpc.lastParams('vat.erpn.submit'), {
        'id': tn1,
        'date': '2026-04-20',
      });
    });

    testWidgets('Enter opens the tax invoice document', (tester) async {
      final rpc = vatRpc()..onValue('doc.get', invoiceJson());
      final (app, vat) = await _pumpVat(tester, rpc);
      await vat.registry.selectRow('ПН-000003');
      await vat.registry.openWithKey();
      expect(app.location, '/documents/$tn3');
    });

    testWidgets('server errors are shown with retry', (tester) async {
      final rpc = vatRpc()
        ..onError(
          'vat.erpnStatus.list',
          const RpcException(
            code: RpcErrorCode.internalError,
            message: 'Модуль ПДВ недоступний',
          ),
        );
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      expect(registry, showsText('Модуль ПДВ недоступний'));
      VatServer(rpc);
      await registry.error.retry();
      expect(registry, showsText('ПН-000001'));
    });
  });

  group('Реєстр ПН: РК, суми і квитанції', () {
    const rk1 = '0192f000-0000-7000-8000-000000000f11';
    const rk2 = '0192f000-0000-7000-8000-000000000f12';

    FakeRpc adjustmentsRpc() {
      final rpc = standardRpc();
      final entries = <JsonMap>[
        {
          'docId': tn1,
          'type': 'vat.tax_invoice',
          'typeLabel': 'Податкова накладна',
          'number': 'ПН-000001',
          'date': '2026-03-05',
          r'counterparty$': 'ТОВ «Альфа»',
          'status': 'REGISTERED',
          'deadline': '2026-04-05',
          'penalty': '0.00',
          'total': '1200.00',
          'vat': '200.00',
          'signedTotal': '1200.00',
          'signedVat': '200.00',
        },
        {
          'docId': rk1,
          'type': 'vat.tax_adjustment',
          'typeLabel': 'Розрахунок коригування',
          'kind': 'DECREASE',
          'number': 'РК-000001',
          'date': '2026-03-20',
          r'counterparty$': 'ТОВ «Альфа»',
          'status': 'AWAITING_BUYER',
          'deadline': '2026-04-18',
          'penalty': '0.00',
          'total': '240.00',
          'vat': '40.00',
          'signedTotal': '-240.00',
          'signedVat': '-40.00',
        },
        {
          'docId': rk2,
          'type': 'vat.tax_adjustment',
          'typeLabel': 'Розрахунок коригування',
          'kind': 'INCREASE',
          'number': 'РК-000002',
          'date': '2026-03-25',
          r'counterparty$': 'ТОВ «Альфа»',
          'status': 'NOT_SUBMITTED',
          'deadline': '2026-04-18',
          'penalty': '0.00',
          'total': '120.00',
          'vat': '20.00',
          'signedTotal': '120.00',
          'signedVat': '20.00',
        },
      ];
      rpc
        ..onValue('system.info.get', {
          'version': '0.1.0',
          'dbPath': 'demo.db',
          'modules': const <Object?>[],
          'today': '2026-04-16',
        })
        ..on('vat.erpnStatus.list', (_) => entries)
        // The server's totals: 1 200 − 240 + 120; 200 − 40 + 20.
        ..onValue('vat.erpnStatusTotals.get', {
          'count': 3,
          'total': '1080.00',
          'vat': '180.00',
          'penalties': '0.00',
        })
        ..on('vat.erpn.registerByBuyer', (p) {
          entries.firstWhere((e) => e['docId'] == p['id'])['status'] =
              'REGISTERED';
          return {
            'docId': p['id'],
            'status': 'REGISTERED',
            'statusLabel': 'Зареєстровано',
            'deadline': '2026-04-18',
            'daysLate': 0,
            'penalty': '0.00',
            'registeredAt': '2026-04-16',
            'warnings': const <Object?>[],
          };
        })
        ..on(
          'vat.erpnReceipt.list',
          (p) => p['id'] == rk1
              ? [
                  {
                    'date': '2026-03-21',
                    'action': 'SUBMIT',
                    'status': 'AWAITING_BUYER',
                    'statusLabel': 'Очікує реєстрації покупцем',
                    'reason': 'РК на зменшення надіслано покупцю «ТОВ «Альфа»» для реєстрації в ЄРПН',
                  },
                ]
              : const <Object?>[],
        );
      return rpc;
    }

    testWidgets('kind, amounts with VAT and the totals of the period', (
      tester,
    ) async {
      final (_, vat) = await _pumpVat(tester, adjustmentsRpc());
      final registry = vat.registry;
      expect(registry, showsText('ПН'));
      expect(registry, showsText('РК (зменш.)'));
      expect(registry, showsText('РК (збільш.)'));
      expect(registry, showsText('1${nbsp}200,00'));
      expect(registry, showsText('200,00'));
      // A decreasing РК reduces the totals.
      expect(registry, showsText('-240,00'));
      expect(registry, showsText('-40,00'));
      expect(registry, showsText('120,00'));
      expect(registry, showsText('20,00'));
      // 1 200 − 240 + 120 = 1 080; VAT 200 − 40 + 20 = 180
      expect(registry.totalWithVat, 'сума з ПДВ 1${nbsp}080,00 грн');
      expect(registry.totalVat, 'ПДВ 180,00 грн');
    });

    testWidgets('the buyer registers a decreasing РК (simulation)', (
      tester,
    ) async {
      final rpc = adjustmentsRpc();
      final (app, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;

      await registry.selectRow('ПН-000001');
      expect((await registry.command('buyerRegister')).enabled, isFalse);
      await registry.selectRow('РК-000002');
      expect((await registry.command('buyerRegister')).enabled, isFalse);
      await registry.selectRow('РК-000001');
      expect((await registry.command('buyerRegister')).enabled, isTrue);
      expect(registry, showsText('Очікує реєстрації покупцем'));

      await registry.choose('buyerRegister');
      expect(rpc.lastParams('vat.erpn.registerByBuyer'), {'id': rk1});
      expect(
        app.screen,
        showsText(
          'РК РК-000001 зареєстровано покупцем 16.04.2026: податкові '
          "зобов'язання зменшено на 40,00 грн",
        ),
      );
      // The registry is reloaded: nothing waits for the buyer any more.
      expect(app.screen, hidesText('Очікує реєстрації покупцем'));
      expect((await registry.command('buyerRegister')).enabled, isFalse);

      // F9 on a row that does not wait for the buyer only explains why
      await registry.selectRow('ПН-000001');
      await registry.buyerRegisterWithKey();
      expect(rpc.count('vat.erpn.registerByBuyer'), 1);
    });

    testWidgets('«Історія квитанцій» lists the receipts of ЄРПН', (
      tester,
    ) async {
      final rpc = adjustmentsRpc();
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      await registry.selectRow('РК-000001');
      await registry.choose('history');
      expect(rpc.lastParams('vat.erpnReceipt.list'), {'id': rk1});
      final history = registry.historyDialog;
      expect(history.title, 'Квитанції ЄРПН: РК РК-000001');
      expect(history, showsText('21.03.2026'));
      expect(
        history,
        showsText('Подання на реєстрацію: Очікує реєстрації покупцем'),
      );
      expect(
        history,
        showsText(
          'РК на зменшення надіслано покупцю «ТОВ «Альфа»» для реєстрації в ЄРПН',
        ),
      );
      await history.dismiss();

      // a document never submitted
      await registry.selectRow('РК-000002');
      await registry.choose('history');
      expect(
        registry.historyDialog,
        showsText('Документ ще не подавали до ЄРПН.'),
      );
    });

    testWidgets('a submission refused for the СЕА limit shows the shortage', (
      tester,
    ) async {
      final rpc = adjustmentsRpc()
        ..onValue('vat.erpn.submit', {
          'status': 'REJECTED',
          'reason':
              'Недостатня сума ліміту реєстрації в СЕА ПДВ: ΣНакл 0,00$nbspгрн на 16.04.2026, ПДВ документа 20,00$nbspгрн, не вистачає 20,00$nbspгрн. Поповніть електронний рахунок ПДВ і подайте документ повторно',
          'deadline': '2026-04-18',
          'daysLate': 0,
          'penalty': '0.00',
          'seaShortage': '20.00',
        });
      final (_, vat) = await _pumpVat(tester, rpc);
      final registry = vat.registry;
      await registry.selectRow('РК-000002');
      await registry.choose('submit');
      final result = registry.submitResultDialog;
      expect(result, showsText('Не вистачає ліміту СЕА ПДВ'));
      expect(result, showsText('20,00 грн'));
      expect(result, showsText('Відмовлено'));
    });
  });

  group('Строки реєстрації', () {
    testWidgets('most urgent first with counters, penalties and filter', (
      tester,
    ) async {
      final rpc = vatRpc();
      final (_, vat) = await _pumpVat(
        tester,
        rpc,
        location: '/vat?tab=deadlines',
      );
      final deadlines = vat.deadlines;
      expect(rpc.lastParams('vat.deadline.list'), {
        'org': orgId,
        'from': '2026-03-01',
        'to': '2026-03-31',
      });
      expect(deadlines, showsText('Прострочено: 1'));
      expect(deadlines, showsText('Строк сьогодні: 0'));
      expect(deadlines, showsText('До 3 днів: 2'));
      expect(deadlines, showsText('Штрафи: 295,50 грн'));
      expect(deadlines, showsText('Прострочено на 11 дн.'));

      // Order: overdue ПН-000001, then the two due on 18.04, then registered.
      expect(deadlines.table.columnTexts('Номер'), [
        'ПН-000001',
        'ПН-000003',
        'ПН-000004',
        'ПН-000002',
      ]);

      await deadlines.openOnly.toggle();
      expect(vat.screen, hidesText('ПН-000002'));
      expect(deadlines, showsText('ПН-000001'));
    });
  });

  group('СЕА ПДВ', () {
    testWidgets('shows the limit and its components on the period end', (
      tester,
    ) async {
      final rpc = vatRpc()
        ..onValue('vat.registrationLimit.get', {
          'balance': '1500.00',
          'components': {
            'incoming': '3000.00',
            'customs': '200.00',
            'topups': '500.00',
            'outgoing': '2200.00',
          },
        });
      final (_, vat) = await _pumpVat(tester, rpc, location: '/vat?tab=sea');
      final sea = vat.sea;
      expect(rpc.lastParams('vat.registrationLimit.get'), {
        'org': orgId,
        'date': '2026-03-31',
      });
      // 3000 + 200 + 500 − 2200 = 1500.
      expect(sea, showsText('1${nbsp}500,00 грн'));
      expect(sea, showsText('3${nbsp}000,00'));
      expect(sea, showsText('2${nbsp}200,00'));
      // A zero ΣОвердрафт, ΣВідшкод, ΣПеревищ is not listed.
      expect(sea, hidesText('ΣОвердрафт (середньомісячний сплачений ПДВ)'));
      expect(sea, hidesText('Заявлене бюджетне відшкодування (ΣВідшкод)'));
      expect(sea.exhaustedWarning, isNotShown);
    });

    testWidgets('warns when the limit is exhausted; lists every component '
        'the server gives, adds nothing up itself', (tester) async {
      final rpc = vatRpc()
        ..onValue('vat.registrationLimit.get', {
          'balance': '0.00',
          'components': {
            'opening': '0.00',
            'incoming': '100.00',
            'customs': '0.00',
            'topups': '0.00',
            'overdraft': '0.00',
            'outgoing': '40.00',
            'refund': '60.00',
            'excess': '0.00',
          },
        });
      final (_, vat) = await _pumpVat(tester, rpc, location: '/vat?tab=sea');
      final sea = vat.sea;
      expect(sea.exhaustedWarning, isShown);
      // 100 − 40 − ΣВідшкод 60 = 0: the server's balance, the refund shown
      expect(sea, showsText('Заявлене бюджетне відшкодування (ΣВідшкод)'));
      expect(sea, showsText('60,00'));
      expect(sea, hidesText('ΣОвердрафт (середньомісячний сплачений ПДВ)'));
      expect(sea, hidesTextContaining('Складові дають'));
    });
  });

  group('Декларація', () {
    const xml =
        '<?xml version="1.0" encoding="UTF-8"?><DECLAR><DECLARHEAD>'
        '<C_DOC>J02</C_DOC><PERIOD_MONTH>3</PERIOD_MONTH></DECLARHEAD>'
        '<DECLARBODY><R01G7>10000.00</R01G7><R01G9>2000.00</R01G9>'
        '</DECLARBODY></DECLAR>';

    FakeRpc declRpc() => vatRpc()
      ..onValue('vat.declaration.get', {
        'periodLabel': 'березень 2026 року',
        'reportPeriod': '2026-03',
        'filingDeadline': '2026-04-20',
        'paymentDeadline': '2026-04-30',
        'lines': [
          {
            'code': '1.1',
            'label': 'Операції за ставкою 20 %',
            'base': '10000.00',
            'vat': '2000.00',
          },
          {
            'code': '10.1',
            'label': 'Податковий кредит за ставкою 20 %',
            'base': '6000.00',
            'vat': '1200.00',
          },
        ],
        'payable': '800.00',
        'refundable': '0.00',
        'xml': xml,
      });

    testWidgets('lines and totals of the period', (tester) async {
      final rpc = declRpc();
      final (_, vat) = await _pumpVat(
        tester,
        rpc,
        location: '/vat?tab=declaration',
      );
      final declaration = vat.declaration;
      expect(rpc.lastParams('vat.declaration.get'), {
        'org': orgId,
        'period': '2026-03',
      });
      expect(declaration, showsText('Операції за ставкою 20 %'));
      expect(declaration, showsText('10${nbsp}000,00'));
      expect(declaration, showsText('1${nbsp}200,00'));
      // Payable 2000 − 1200 = 800.
      expect(declaration.payable, showsText('800,00 грн'));
    });

    testWidgets(
      'a quarterly return of a ФОП: the period, its deadlines and the file '
      'for the quarter',
      (tester) async {
        final rpc = vatRpc()
          ..onValue('vat.declaration.get', {
            'lines': const <Object>[],
            'payable': '700.00',
            'refundable': '0.00',
            'xml': xml,
            'periodLabel': 'II квартал 2027 року',
            'reportPeriod': '2027-Q2',
            'filingDeadline': '2027-08-09',
            'paymentDeadline': '2027-08-19',
            'dps': {
              'ok': true,
              'files': [
                {'form': 'F0200126', 'fileName': 'f.xml', 'xml': xml},
              ],
            },
          });
        final (app, vat) = await _pumpVat(
          tester,
          rpc,
          location: '/vat?tab=declaration',
        );
        final declaration = vat.declaration;
        // 30.06.2027 + 40 days = 09.08.2027; + 10 = 19.08.2027 (пп. 49.18.2,
        // п. 57.1 ПКУ). These are the server's dates, shown as they are.
        expect(
          declaration.periodLine,
          showsText(
            'II квартал 2027 року · подати до 09.08.2027 · '
            'сплатити до 19.08.2027',
          ),
        );
        await declaration.regformsButton.tap();
        expect(app.location, contains('form=F0200126'));
        expect(app.location, contains('period=2027-Q2'));
      },
    );

    testWidgets('XML viewer shows indented demo XML and copies it', (
      tester,
    ) async {
      final copied = <String>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied.add((call.arguments as Map)['text'] as String);
          }
          return null;
        },
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        ),
      );
      final (app, vat) = await _pumpVat(
        tester,
        declRpc(),
        location: '/vat?tab=declaration',
      );
      final viewer = await vat.declaration.openXml();
      expect(viewer.title, 'Декларація з ПДВ за березень 2026 року — XML');
      final shown = viewer.xml;
      expect(shown, contains('\n    <R01G7>10000.00</R01G7>\n'));

      await viewer.copy();
      expect(copied.single, shown);
      expect(app.screen, showsText('XML скопійовано в буфер обміну'));
    });
  });
}
