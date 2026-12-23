// Checks «Нумерація документів»: the document types of the organization in a
// year with the last number, «Початковий номер» and the next number; F2 sets
// the starting number (an accountant who moves from BAS in the middle of a year
// continues its numbering), a server rejection stays under the field; the
// search and the year; a user without the right to set up accounting can only
// read.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'numbering_page_harness.dart';

const _receipts = 'Прибуткові касові ордери';
const _expenses = 'Видаткові касові ордери';
const _invoices = 'Видаткові накладні';

/// A server of the numbering: three kinds, `numbering.start.set` checked
/// as the server does (the start above the numbers held).
FakeRpc _rpc({bool canWrite = true}) {
  final rows = <String, Map<String, Object?>>{
    'cash.receipt': {
      'type': 'cash.receipt',
      'label': _receipts,
      'prefix': 'ПКО-',
      'last': 3,
      'start': null,
      'next': 'ПКО-000004',
    },
    'cash.expense': {
      'type': 'cash.expense',
      'label': _expenses,
      'prefix': 'ВКО-',
      'last': null,
      'start': null,
      'next': 'ВКО-000001',
    },
    'trade.sales_invoice': {
      'type': 'trade.sales_invoice',
      'label': _invoices,
      'prefix': 'РН-',
      'last': 12,
      'start': null,
      'next': 'РН-000013',
    },
  };
  return standardRpc()
    ..on(
      'numbering.list',
      (p) => {
        'org': p['org'],
        'year': p['year'],
        'rows': [
          for (final r in rows.values)
            if (p['year'] == 2026)
              r
            else
              {...r, 'last': null, 'next': '${r['prefix']}000001'},
        ],
      },
    )
    ..on('numbering.start.set', (p) {
      final r = rows[p['type']]!;
      final start = p['start']! as int;
      final last = r['last'] as int?;
      if (last != null && start <= last) {
        throw RpcException(
          code: RpcErrorCode.validation,
          message: 'Початковий номер не змінено',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'code': 'BUSINESS_RULE',
                'pointer': '/start',
                'message':
                    'Номер ПКО-000003 уже має документ «Прибутковий касовий '
                    'ордер» за 2026 рік. Початковий номер має бути більшим '
                    'за 3: програма не дає номер двічі',
              },
            ],
          },
        );
      }
      // The last number stays the largest one a document holds: the counter
      // just below the starting number is not a number the program gave.
      r['start'] = start;
      r['next'] = '${r['prefix']}${start.toString().padLeft(6, '0')}';
      return r;
    })
    ..on(
      'api.method',
      (p) => p['name'] == 'numbering.start.set' && !canWrite
          ? {
              'name': 'numbering.start.set',
              'available': false,
              'reason': 'Немає права «Налаштування обліку»',
            }
          : {'name': p['name'], 'available': true},
    );
}

Future<(TestApp, NumberingPageHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  String location = '/settings/numbering',
}) async {
  final app = await pumpApp(tester, rpc, location: location);
  return (app, app.harness(NumberingPageHarness.kind));
}

void main() {
  group('Нумерація документів', () {
    testWidgets('lists the kinds of the organization in the year of the '
        'working period: last, start, next', (tester) async {
      final rpc = _rpc();
      final (_, page) = await _open(tester, rpc);
      expect(page.table.columns, [
        'Вид документа',
        'Останній номер',
        'Початковий номер',
        'Наступний номер',
      ]);
      expect(rpc.lastParams('numbering.list'), {'org': orgId, 'year': 2026});
      expect(page.cell(_receipts, 'Останній номер').text, 'ПКО-000003');
      expect(page.cell(_receipts, 'Початковий номер').text, '');
      expect(page.cell(_receipts, 'Наступний номер').text, 'ПКО-000004');
      expect(page.cell(_expenses, 'Останній номер').text, '');
      expect(page.year.value, '2026');
      expect(page.readOnlyBadge, isNotShown);
    });

    testWidgets('F2 sets the start from the keyboard: the dialog says what it '
        'does, Ctrl+Enter writes, the row shows the next number', (
      tester,
    ) async {
      final rpc = _rpc();
      final (app, page) = await _open(tester, rpc);
      await page.focusRow(_expenses);
      final dialog = await page.edit();
      expect(dialog.title, 'Початковий номер: $_expenses');
      expect(dialog, showsTextContaining('Перевірка пропусків'));
      expect(dialog.field('start').text, '1');
      await dialog.field('start').enterText('458');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(rpc.lastParams('numbering.start.set'), {
        'org': orgId,
        'type': 'cash.expense',
        'year': 2026,
        'start': 458,
      });
      expect(app.screen.has(FormDialogHarness.kind), isFalse);
      expect(
        app.screen.snack.message,
        '«$_expenses» за 2026 рік: наступний номер ВКО-000458',
      );
      expect(page.cell(_expenses, 'Початковий номер').text, 'ВКО-000458');
      expect(page.cell(_expenses, 'Наступний номер').text, 'ВКО-000458');
      // The counter is below the starting number, so the program has given no
      // number.
      expect(page.cell(_expenses, 'Останній номер').text, '');
    });

    testWidgets('a start above the numbers the program gave: «Останній '
        'номер» still shows the last of them', (tester) async {
      final rpc = _rpc();
      final (_, page) = await _open(tester, rpc);
      await page.focusRow(_receipts);
      final dialog = await page.edit();
      await dialog.field('start').enterText('10');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(page.cell(_receipts, 'Останній номер').text, 'ПКО-000003');
      expect(page.cell(_receipts, 'Початковий номер').text, 'ПКО-000010');
      expect(page.cell(_receipts, 'Наступний номер').text, 'ПКО-000010');
    });

    testWidgets('a start not above the numbers held: the refusal of the '
        'server under the field, the dialog stays', (tester) async {
      final rpc = _rpc();
      final (app, page) = await _open(tester, rpc);
      await page.focusRow(_receipts);
      final dialog = await page.edit();
      expect(dialog, showsTextContaining('останній — ПКО-000003'));
      await dialog.field('start').enterText('2');
      await dialog.ctrl(LogicalKeyboardKey.enter);
      expect(app.screen.has(FormDialogHarness.kind), isTrue);
      expect(dialog, showsTextContaining('має бути більшим за 3'));
      expect(page.cell(_receipts, 'Початковий номер').text, '');
    });

    testWidgets('typing in the table searches; another year asks the server '
        'again', (tester) async {
      final rpc = _rpc();
      final (_, page) = await _open(tester, rpc);
      await page.focusRow(_receipts);
      await page.keys.typeKeys('касов');
      // In the order of the server.
      expect(page.table.columnTexts('Вид документа'), [_receipts, _expenses]);
      await page.press(LogicalKeyboardKey.escape);
      expect(page.table.rowCount, 3);
      await page.year.choose('2027');
      expect(rpc.lastParams('numbering.list'), {'org': orgId, 'year': 2027});
      expect(page.cell(_receipts, 'Наступний номер').text, 'ПКО-000001');
    });

    testWidgets('without the right of the accounting setup: «Лише перегляд», '
        'the change is off with the reason', (tester) async {
      final (_, page) = await _open(tester, _rpc(canWrite: false));
      await page.focusRow(_receipts);
      expect(page.readOnlyBadge.label, 'Лише перегляд');
      expect(page.changeButton.isEnabled, isFalse);
      expect(page.changeButton.tooltip, 'Немає права «Налаштування обліку»');
    });
  });
}
