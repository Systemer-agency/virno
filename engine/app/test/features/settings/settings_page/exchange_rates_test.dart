import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/settings/settings_page/exchange_rates_view.dart';

import '../../../core/ui/unsaved_guard/unsaved_guard_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'exchange_rates_harness.dart';

JsonMap _currency(String id, String code, String name) => {
  'id': id,
  'code': code,
  'name': name,
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'data': <String, Object?>{},
};

final _currencies = [
  _currency('0192f000-0000-7000-8000-00000000c0a1', 'UAH', 'Гривня'),
  _currency('0192f000-0000-7000-8000-00000000c0a2', 'USD', 'Долар США'),
  _currency('0192f000-0000-7000-8000-00000000c0a3', 'EUR', 'Євро'),
];

/// An engine stand-in for `rates.*`, with business date 20.03.2026.
/// `rates.check` names the rate recorded from the date and, for a date up to
/// [lockDate], the closed period, as the engine does (`ReadCtx::rate_change`).
FakeRpc _rpc(Map<String, List<JsonMap>> rates, {String? lockDate}) {
  final rpc = standardRpc()
    ..on(
      'catalog.list',
      (p) => page(switch (p['type']) {
        'organization' => organizations,
        'currency' => _currencies,
        _ => <JsonMap>[],
      }),
    )
    ..on('rates.list', (p) => rates[p['currency']] ?? <JsonMap>[])
    ..on('rates.check', (p) {
      final before = (rates[p['currency']] ?? <JsonMap>[])
          .where((r) => r['date'] == p['date'])
          .map((r) => r['rate'])
          .lastOrNull;
      final date = p['date'] as String;
      final closed = lockDate != null && date.compareTo(lockDate) <= 0;
      return {
        'currency': p['currency'],
        'date': date,
        'before': before,
        'warnings': [
          if (closed)
            {
              'field': 'date',
              'message':
                  'Курс ${p['currency']} діє в закритому періоді '
                  'організації «ТОВ «Тест»»: закриті місяці потребуватимуть '
                  'перезакриття',
            },
        ],
      };
    })
    ..on('rates.set', (p) {
      (rates[p['currency'] as String] ??= []).add({
        'currency': p['currency'],
        'date': p['date'],
        'rate': p['rate'],
      });
      return p;
    });
  return rpc;
}

ExchangeRate _r(String date, String rate) =>
    ExchangeRate(currency: 'USD', date: date, rate: rate);

void main() {
  group('rate in force', () {
    final rates = [
      _r('2026-01-01', '41.0000'),
      _r('2026-02-01', '41.1000'),
      _r('2026-03-01', '41.2000'),
    ];

    test('the latest rate dated on or before the date applies', () {
      expect(rateOn(rates, '2026-02-15')?.rate, '41.1000');
      expect(rateOn(rates, '2026-03-01')?.rate, '41.2000');
      expect(rateOn(rates, '2025-12-31'), isNull);
    });

    test('a rate older than the month of the date is reported as stale', () {
      expect(staleRateWarning(rates, 'USD', '2026-03-20'), isNull);
      expect(
        staleRateWarning(rates, 'USD', '2027-01-15'),
        'Останній курс USD встановлено з 01.03.2026: документи та '
        'переоцінка після цієї дати використовують його. Додайте актуальний '
        'курс НБУ.',
      );
      expect(
        staleRateWarning(const [], 'EUR', '2026-03-20'),
        contains('немає'),
      );
    });
  });

  // «Налаштування» builds its shown tab only, so a rate typed and not set went
  // with the tab without a question.
  testWidgets('a rate typed and not set: another tab of «Налаштування» asks '
      'first, «Продовжити редагування» keeps the rate', (tester) async {
    final rpc = _rpc({'USD': <JsonMap>[]});
    final app = await pumpApp(tester, rpc, location: '/settings?tab=rates');
    final view = app.harness(ExchangeRatesViewHarness.kind);
    await view.rate.enterText('41,5');
    final tabs = app.harness(AppTabBarHarness.kind);
    await tabs.select('Інтерфейс');
    final guard = app.harness(UnsavedGuardHarness.kind);
    expect(guard.question, isShown);
    await guard.question.stay();
    expect(tabs.selectedLabel, 'Курси валют');
    expect(view.rate.text, '41,5000');
    expect(rpc.count('rates.set'), 0);
  });

  // go_router does not treat opening the same page with another `?tab=` (from
  // the side menu, Ctrl+K, a link or the address bar) as leaving it, yet the
  // page is rebuilt, so the app router asks first (`LeaveGuards.redirect`).
  testWidgets('a rate typed and not set: the address of another tab of '
      '«Налаштування» asks first, «Продовжити редагування» keeps the rate', (
    tester,
  ) async {
    final rpc = _rpc({'USD': <JsonMap>[]});
    final app = await pumpApp(tester, rpc, location: '/settings?tab=rates');
    final view = app.harness(ExchangeRatesViewHarness.kind);
    await view.rate.enterText('41,5');
    await app.typeAddress('/settings?tab=interface');
    final guard = app.harness(UnsavedGuardHarness.kind);
    expect(guard.question, isShown);
    await guard.question.stay();
    expect(app.location, '/settings?tab=rates');
    expect(view.rate.text, '41,5000');
    expect(rpc.count('rates.set'), 0);
  });

  testWidgets('a rate of a low-value currency is sent and shown in full', (
    tester,
  ) async {
    final rates = <String, List<JsonMap>>{
      'USD': <JsonMap>[],
      'EUR': <JsonMap>[],
    };
    final rpc = _rpc(rates);
    final app = await pumpApp(tester, rpc, location: '/settings?tab=rates');
    final view = app.harness(ExchangeRatesViewHarness.kind);
    await view.setRate('0,0017576');
    expect(rpc.lastParams('rates.set')['rate'], '0.0017576');
    expect(view, showsText('0,0017576'));
    expect(view.table.columnTexts('Курс, грн'), ['0,0017576']);
  });

  // With January as the working period, a new rate must not take the server
  // date; otherwise January's rate has to be retyped every time.
  testWidgets('a new rate is dated by the working period, not the server', (
    tester,
  ) async {
    final rpc = _rpc({'USD': <JsonMap>[]});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/settings?tab=rates',
      store: {'session.period': '2026-01'},
    );
    final view = app.harness(ExchangeRatesViewHarness.kind);
    await view.setRate('42,5');
    expect(rpc.lastParams('rates.set')['date'], '2026-01-31');
  });

  // The EUR field showed «41,9000» (a dollar rate) and nine
  // rates entered in a row queued nine snack bars.
  testWidgets('the hint is the format, not a rate of another currency; a '
      'new message replaces the previous one', (tester) async {
    final rates = <String, List<JsonMap>>{
      'USD': [
        {'currency': 'USD', 'date': '2026-03-01', 'rate': '41.1000'},
      ],
      'EUR': <JsonMap>[],
    };
    final app = await pumpApp(
      tester,
      _rpc(rates),
      location: '/settings?tab=rates',
    );
    final view = app.harness(ExchangeRatesViewHarness.kind);
    expect(view.rate.hintText, '0,0000');
    await view.setRate('41,5');
    await view.setRate('41,6');
    // A second rate for the same day replaces the first one, after a
    // confirmation.
    await app.harness(ConfirmDialogHarness.kind).confirmButton.tap();
    expect(app.screen, showsTextContaining('Курс USD з 20.03.2026: 41,6000'));
    expect(app.screen, hidesTextContaining('Курс USD з 20.03.2026: 41,5000'));
    await view.currency.select('EUR');
    expect(view.rate.hintText, '0,0000');
  });

  testWidgets('lists the rates by currency, newest first, and adds a rate', (
    tester,
  ) async {
    final rates = <String, List<JsonMap>>{
      'USD': [
        {'currency': 'USD', 'date': '2026-01-01', 'rate': '41.0000'},
        {'currency': 'USD', 'date': '2026-02-01', 'rate': '41.1000'},
      ],
      'EUR': <JsonMap>[],
    };
    final rpc = _rpc(rates);
    final app = await pumpApp(tester, rpc, location: '/settings?tab=rates');
    final view = app.harness(ExchangeRatesViewHarness.kind);
    expect(rpc.lastParams('rates.list'), {'currency': 'USD'});
    expect(app.screen, showsText('USD'));
    // The national currency has no rate.
    expect(app.screen, hidesText('UAH'));
    expect(view.currency.labels, ['USD', 'EUR']);
    expect(app.screen, showsText('41,1000'));
    expect(app.screen, showsText('01.02.2026'));
    // On 20.03.2026 the February rate still applies: a stale-rate warning.
    expect(
      view.current.value,
      'Курс на 20.03.2026: 41,1000 грн (діє з 01.02.2026)',
    );
    expect(
      app.screen,
      showsText('Курс на 20.03.2026: 41,1000 грн (діє з 01.02.2026)'),
    );
    expect(view.warning, isShown);

    // Invalid input is rejected locally (letters never get into the
    // number field: a second comma is the wrong number).
    await view.setRate('41,1,1');
    expect(rpc.count('rates.set'), 0);
    expect(view.rate.errorText, 'Введіть число');
    expect(app.screen, showsText('Введіть число'));
    await view.setRate('0');
    expect(app.screen, showsText('Курс має бути більшим за нуль'));

    await view.date.commitText('01.03.2026');
    await view.rate.enterText('41,2');
    await view.keys.submit();
    expect(rpc.lastParams('rates.set'), {
      'currency': 'USD',
      'date': '2026-03-01',
      'rate': '41.2000',
    });
    expect(app.screen, showsText('Курс USD з 01.03.2026: 41,2000 грн'));
    expect(
      app.screen,
      showsText('Курс на 20.03.2026: 41,2000 грн (діє з 01.03.2026)'),
    );
    expect(view.warning, isNotShown);

    // Another currency.
    await view.currency.select('EUR');
    expect(rpc.lastParams('rates.list'), {'currency': 'EUR'});
    expect(app.screen, showsText('Курсів EUR ще немає'));
  });

  testWidgets('a server error of rates.set is shown', (tester) async {
    final rpc = _rpc({'USD': <JsonMap>[]})
      ..onError(
        'rates.set',
        const RpcException(
          code: RpcErrorCode.invalidParams,
          message: 'Некоректні параметри: некоректне значення параметра',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/settings?tab=rates');
    await app.harness(ExchangeRatesViewHarness.kind).setRate('41,5');
    expect(
      app.screen,
      showsText('Некоректні параметри: некоректне значення параметра'),
    );
  });

  // Otherwise «Курси валют» from the card of «Євро» would show the dollar.
  testWidgets('the currency of the address is shown first', (tester) async {
    final rates = <String, List<JsonMap>>{
      'USD': [
        {'currency': 'USD', 'date': '2026-03-01', 'rate': '41.1000'},
      ],
      'EUR': [
        {'currency': 'EUR', 'date': '2026-03-01', 'rate': '48.2000'},
      ],
    };
    final rpc = _rpc(rates);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/settings?tab=rates&currency=EUR',
    );
    final view = app.harness(ExchangeRatesViewHarness.kind);
    expect(view.currency.selectedLabel, 'EUR');
    expect(rpc.lastParams('rates.list'), {'currency': 'EUR'});
    expect(view.rate.meta.label, 'Курс, грн за 1 EUR');
    expect(
      view.current.value,
      'Курс на 20.03.2026: 48,2000 грн (діє з 01.03.2026)',
    );
    await view.date.commitText('01.03.2026');
    await view.setRate('48,3');
    await app.harness(ConfirmDialogHarness.kind).confirmButton.tap();
    expect(rpc.lastParams('rates.set')['currency'], 'EUR');
    expect(rates['USD']!.single['rate'], '41.1000');
  });

  // A rate typed for a date that had one replaced it without a
  // word.
  testWidgets('a rate of a date that has one: the old and the new rate, '
      'Esc keeps the old one, Enter replaces it', (tester) async {
    final rates = <String, List<JsonMap>>{
      'USD': [
        {'currency': 'USD', 'date': '2026-03-01', 'rate': '41.1000'},
      ],
    };
    final rpc = _rpc(rates);
    final app = await pumpApp(tester, rpc, location: '/settings?tab=rates');
    final view = app.harness(ExchangeRatesViewHarness.kind);
    await view.date.commitText('01.03.2026');
    await view.rate.enterText('41,5');
    await view.keys.submit();
    final ask = app.harness(ConfirmDialogHarness.kind);
    expect(ask, isShown);
    expect(ask.title, 'Замінити курс USD з 01.03.2026?');
    expect(
      ask,
      showsText(
        'Курс USD з 01.03.2026 уже є: 41,1000 грн. Новий курс: 41,5000 грн '
        '— він замінить наявний.',
      ),
    );
    expect(ask.isDestructive, isFalse);
    expect(ask.confirmButton.label, 'Замінити');
    await ask.keys.escape();
    expect(ask, isNotShown);
    expect(rpc.count('rates.set'), 0);

    await view.keys.submit();
    await app.harness(ConfirmDialogHarness.kind).keys.enter();
    expect(rpc.lastParams('rates.set'), {
      'currency': 'USD',
      'date': '2026-03-01',
      'rate': '41.5000',
    });
    expect(app.screen, showsText('Курс USD з 01.03.2026: 41,5000 грн'));

    // The same rate again changes nothing, so there is no question.
    await view.date.commitText('01.03.2026');
    await view.rate.enterText('41,5');
    await view.keys.submit();
    expect(app.harness(ConfirmDialogHarness.kind), isNotShown);
    expect(rpc.count('rates.set'), 2);
  });

  // 31.10.2026 in the closed period took the new rate without
  // a word; the closed months need a reclosing then.
  testWidgets('a rate in a closed period: the consequence is named, Enter '
      'cancels, the confirm button sets it', (tester) async {
    final rpc = _rpc({'USD': <JsonMap>[]}, lockDate: '2026-02-28');
    final app = await pumpApp(tester, rpc, location: '/settings?tab=rates');
    final view = app.harness(ExchangeRatesViewHarness.kind);
    await view.date.commitText('15.02.2026');
    await view.rate.enterText('41,5');
    await view.keys.submit();
    final ask = app.harness(ConfirmDialogHarness.kind);
    expect(ask.title, 'Встановити курс USD у закритому періоді?');
    expect(ask, showsTextContaining('потребуватимуть перезакриття'));
    expect(ask.isDestructive, isTrue);
    await ask.keys.enter();
    expect(rpc.count('rates.set'), 0);
    await view.keys.submit();
    await app.harness(ConfirmDialogHarness.kind).confirmButton.tap();
    expect(rpc.lastParams('rates.set')['date'], '2026-02-15');
  });

  group('rates of the НБУ from a file', () {
    final file = Uint8List.fromList(utf8.encode('[{"cc":"EUR"}]'));
    JsonMap result({
      int added = 2,
      int replaced = 1,
      List<JsonMap>? warnings,
    }) => {
      'currencies': [
        {
          'currency': 'EUR',
          'from': '2026-03-01',
          'to': '2026-03-04',
          'added': added,
          'replaced': replaced,
          'unchanged': 1,
        },
      ],
      'added': added,
      'replaced': replaced,
      'unchanged': 1,
      'skipped': ['DZD'],
      'warnings': warnings ?? <JsonMap>[],
    };
    FakeRpc importRpc(JsonMap plan) => _rpc({'USD': <JsonMap>[]})
      ..on(
        'rates.import',
        (p) => p['dryRun'] == true ? {'dryRun': true, 'result': plan} : plan,
      );
    Future<TestApp> pump(WidgetTester tester, FakeRpc rpc) => pumpApp(
      tester,
      rpc,
      location: '/settings?tab=rates',
      overrides: [
        ratesFilePickerProvider.overrideWithValue(
          () async => (name: 'exchange_site.json', bytes: file),
        ),
      ],
    );

    testWidgets('the dry run is shown, the confirm button imports the file', (
      tester,
    ) async {
      final rpc = importRpc(result());
      final app = await pump(tester, rpc);
      await app.harness(ExchangeRatesViewHarness.kind).importButton.tap();
      final ask = app.harness(ConfirmDialogHarness.kind);
      expect(ask.title, 'Завантажити курси НБУ з файлу?');
      expect(
        ask,
        showsTextContaining(
          'EUR: 01.03.2026 – 04.03.2026, нових курсів 2, замінить 1',
        ),
      );
      expect(ask, showsTextContaining('Валют DZD немає в довіднику «Валюти»'));
      expect(rpc.count('rates.import'), 1);
      expect(rpc.lastParams('rates.import'), {
        'fileName': 'exchange_site.json',
        'base64': base64Encode(file),
        'dryRun': true,
      });
      await ask.confirmButton.tap();
      expect(rpc.count('rates.import'), 2);
      expect(rpc.lastParams('rates.import'), {
        'fileName': 'exchange_site.json',
        'base64': base64Encode(file),
      });
      expect(
        app.screen,
        showsTextContaining('Курси НБУ з файлу: додано 2, замінено 1'),
      );
    });

    testWidgets('a closed period is a dangerous change: Enter cancels', (
      tester,
    ) async {
      final rpc = importRpc(
        result(
          warnings: [
            {
              'field': 'date',
              'message': 'Курс EUR з 02.03.2026 діє в закритому періоді',
            },
          ],
        ),
      );
      final app = await pump(tester, rpc);
      await app.harness(ExchangeRatesViewHarness.kind).importButton.tap();
      final ask = app.harness(ConfirmDialogHarness.kind);
      expect(ask, showsTextContaining('діє в закритому періоді'));
      expect(ask.isDestructive, isTrue);
      await ask.keys.enter();
      expect(rpc.count('rates.import'), 1);
    });

    testWidgets('a file with nothing new asks nothing', (tester) async {
      final rpc = importRpc(result(added: 0, replaced: 0));
      final app = await pump(tester, rpc);
      await app.harness(ExchangeRatesViewHarness.kind).importButton.tap();
      expect(app.harness(ConfirmDialogHarness.kind), isNotShown);
      expect(rpc.count('rates.import'), 1);
      expect(app.screen, showsTextContaining('змін немає'));
    });
  });
}
