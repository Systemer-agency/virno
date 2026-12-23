// «Журнал серверних дій» (`ServerJournalDialog`):
// the actions of the server read with the password of its
// administrator, the newest first; «Старіші» brings the next page.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/bases/server_journal_dialog/server_journal_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import 'server_journal_dialog_harness.dart';

JsonMap _row(int id, String action, {String outcome = 'DONE'}) => {
  if (outcome == 'REFUSED') ...{
    'details': {'reason': 'SERVER_PASSWORD', 'failures': 1},
  } else
    'details': {'serverAdmin': true},
  'id': id,
  'at': '2026-11-24T08:0$id:00Z',
  'action': action,
  'outcome': outcome,
  'via': 'RPC',
  'peer': 'local',
  'baseId': 'b1',
  'baseName': 'Демо: Торгівля',
  'user': null,
};

void main() {
  testWidgets('the journal of the server: its rows in words, the refusals '
      'marked, «Старіші» appends the older page', (tester) async {
    final rpc = FakeRpc()
      ..on('server.journal.list', (p) {
        if (p['before'] == null) {
          return {
            'items': [
              _row(3, 'BASE_CREATED'),
              _row(2, 'JOURNAL_READ', outcome: 'REFUSED'),
            ],
            'nextBefore': 2,
          };
        }
        return {
          'items': [_row(1, 'ADMIN_PASSWORD_SET')],
          'nextBefore': null,
        };
      });
    await openDialog<void>(
      tester,
      (c) => showAppDialog<void>(
        c,
        builder: (_) => const ServerJournalDialog(password: 'admin123'),
      ),
      rpc: rpc,
    );
    final dialog = ServerJournalDialogHarness.on(ScreenHarness(tester));
    expect(dialog.title, 'Журнал серверних дій');
    expect(rpc.lastParams('server.journal.list'), {
      'serverPassword': 'admin123',
      'limit': serverJournalPageSize,
    });
    expect(dialog.table.columnTexts('Дія'), [
      'Створено базу',
      'Перегляд журналу серверних дій — неправильний пароль адміністратора '
          'програми',
    ]);
    // ↑ ↓ move over the rows immediately.
    expect(dialog.table.hasFocus, isTrue);
    expect(dialog.table.columnTexts('Результат'), ['Виконано', 'Відмовлено']);
    expect(dialog.table.columnTexts('База').first, 'Демо: Торгівля');
    expect(
      dialog.table.columnTexts('Хто й звідки').first,
      'адміністратор програми · цей комп\'ютер',
    );
    expect(dialog.olderButton.isEnabled, isTrue);

    await dialog.olderButton.tap();
    expect(rpc.lastParams('server.journal.list')['before'], 2);
    expect(dialog.table.rowCount, 3);
    expect(
      dialog.table.columnTexts('Дія').last,
      'Задано пароль адміністратора програми',
    );
    expect(dialog.olderButton.isEnabled, isFalse);
  });

  testWidgets('the start of the server after an update: the bases upgraded '
      'and the months closed again, the months left with why (UPG2)', (
    tester,
  ) async {
    JsonMap start(int id, String action, String outcome, JsonMap details) => {
      'id': id,
      'at': '2026-11-25T08:0$id:00Z',
      'action': action,
      'outcome': outcome,
      'via': 'START',
      'peer': null,
      'baseId': 'b1',
      'baseName': 'Демо: Торгівля',
      'user': null,
      'details': details,
    };
    final rpc = FakeRpc()
      ..on(
        'server.journal.list',
        (p) => {
          'items': [
            // A row of 0.16.0: the months left were recorded as a refusal.
            start(5, 'BASE_RECLOSED', 'REFUSED', {
              'orgName': 'ТОВ «Альфа»',
              'months': <Object?>[],
              'period': '2025-05',
              'reason': 'дані за травень 2025 змінено після закриття',
            }),
            start(4, 'BASE_RECLOSED', 'DONE', {
              'orgName': 'ТОВ «Бета»',
              'months': ['2026-07', '2026-08', '2026-09'],
              'period': '2026-10',
              'reason':
                  'норма «Мінімальна заробітна плата (місячна)», яку брали '
                  'розрахунки за жовтень 2026, має власні версії бухгалтера. '
                  'Програма перезакрила місяці по вересень 2026 включно, а '
                  'жовтень 2026 і пізніші лишила відкритими: перевірте їх і '
                  'закрийте в «Закритті періоду»',
              'did': 'LEFT',
            }),
            start(3, 'BASE_RECLOSED', 'REFUSED', {
              'orgName': 'ТОВ «Гама»',
              'months': <Object?>[],
              'period': '2025-02',
              'reason': 'Не закрито: є помилки кроків',
              'did': 'FAILED',
            }),
            start(2, 'BASE_RECLOSED', 'DONE', {
              'orgName': 'ТОВ «Приклад Трейд»',
              'months': ['2025-04', '2025-05'],
            }),
            start(1, 'BASE_UPGRADED', 'DONE', {'seconds': 36.4}),
          ],
          'nextBefore': null,
        },
      );
    await openDialog<void>(
      tester,
      (c) => showAppDialog<void>(
        c,
        builder: (_) => const ServerJournalDialog(password: 'admin123'),
      ),
      rpc: rpc,
    );
    final dialog = ServerJournalDialogHarness.on(ScreenHarness(tester));
    const partial =
        'Перезакрито місяці після оновлення програми: 3 місяці; решту '
        'лишено бухгалтерові — ТОВ «Бета», норма «Мінімальна заробітна плата '
        '(місячна)», яку брали розрахунки за жовтень 2026, має власні версії '
        'бухгалтера. Програма перезакрила місяці по вересень 2026 включно, а '
        'жовтень 2026 і пізніші лишила відкритими: перевірте їх і закрийте в '
        '«Закритті періоду»';
    expect(dialog.table.columnTexts('Дія'), [
      'Місяці лишено бухгалтерові — ТОВ «Альфа», дані за травень 2025 змінено '
          'після закриття',
      partial,
      'Місяці не перезакрито — ТОВ «Гама», Не закрито: є помилки кроків',
      'Перезакрито місяці після оновлення програми: 2 місяці',
      'Оновлено базу до версії програми',
    ]);
    expect(dialog.table.columnTexts('Хто й звідки').first, 'запуск сервера');
    // The months left to the accountant are the usual course of things, so they
    // get a warning, not the red «Відмовлено»; a month that did not close is
    // shown as «Відмовлено».
    expect(dialog.table.columnTexts('Результат'), [
      'Лишено бухгалтерові',
      'Лишено бухгалтерові',
      'Відмовлено',
      'Виконано',
      'Виконано',
    ]);
    expect(dialog.outcome(0).tone, StatusTone.warning);
    expect(dialog.outcome(1).tone, StatusTone.warning);
    expect(dialog.outcome(2).tone, StatusTone.error);
    expect(dialog.outcome(3).tone, StatusTone.success);
    // The whole text of the selected row is shown under the table, wrapped.
    expect(dialog.details.message, startsWith('Місяці лишено бухгалтерові'));
    await dialog.table.select(1);
    expect(dialog.details.message, partial);
    expect(dialog.details.tone, StatusTone.warning);
    expect(dialog.details.messageCut, isFalse);
    expect(dialog.details.messageLineCount, greaterThan(1));
    expect(
      dialog.details.details.single,
      contains('Лишено бухгалтерові · база «Демо: Торгівля» · запуск сервера'),
    );
  });

  testWidgets('the signing keys replaced from the console (L1k): the action '
      'in words, the console as who', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'server.journal.list',
        (p) => {
          'items': [
            {
              'id': 1,
              'at': '2026-11-27T08:01:00Z',
              'action': 'SIGNING_KEYS_ROTATED',
              'outcome': 'DONE',
              'via': 'CONSOLE',
              'peer': null,
              'baseId': null,
              'baseName': null,
              'user': null,
              'details': {
                'dropOld': true,
                'kid': 'k20261127080100-abcdef',
                'retired': <Object?>[],
                'dropped': ['k20261120080100-123456'],
                'continued': false,
              },
            },
          ],
          'nextBefore': null,
        },
      );
    await openDialog<void>(
      tester,
      (c) => showAppDialog<void>(
        c,
        builder: (_) => const ServerJournalDialog(password: 'admin123'),
      ),
      rpc: rpc,
    );
    final dialog = ServerJournalDialogHarness.on(ScreenHarness(tester));
    expect(dialog.table.columnTexts('Дія'), ['Замінено ключі підпису']);
    expect(dialog.table.columnTexts('Результат'), ['Виконано']);
    expect(dialog.table.columnTexts('Хто й звідки'), ['консоль сервера']);
  });
}
