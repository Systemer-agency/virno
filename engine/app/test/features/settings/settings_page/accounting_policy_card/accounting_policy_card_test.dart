import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/print/print_actions.dart';
import 'package:oblik/features/settings/settings_page/accounting_policy_card/accounting_policy_card.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/choice_fixtures.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../settings_fixtures.dart';
import 'accounting_policy_card_harness.dart';

/// Options of modules that the fixture of the settings does not have.
final _moduleOptions = <JsonMap>[
  {
    'module': 'production',
    'moduleLabel': 'Виробництво',
    'field': {
      'name': 'defaultDivision',
      'label': 'Підрозділ за замовчуванням',
      'kind': 'REF',
      'refType': 'division',
    },
    'clause': {'number': '5.2', 'section': 'production', 'printed': false},
  },
  {
    'module': 'trade',
    'moduleLabel': 'Продаж і закупівля',
    'field': {
      'name': 'minBaseControl',
      'label': 'Контроль мінімальної бази',
      'kind': 'BOOL',
      'default': true,
    },
    'clause': {'number': '3.1', 'section': 'trade', 'printed': false},
  },
];

class _RecordingOpener implements PdfOpener {
  final targets = <PrintTarget>[];

  @override
  Future<String> open(PrintTarget target) async {
    targets.add(target);
    return 'Відкрито «Наказ про облікову політику.pdf»';
  }
}

/// The server of the card: the policy [saved] of the organization [org]
/// (`org2Id`, an entrepreneur, by default), the options of the fixture with
/// [extra] ones, the report of the order.
FakeRpc _rpc({
  JsonMap? saved,
  List<JsonMap> extra = const [],
  List<JsonMap> notices = const [draftNoticeJson],
  String org = org2Id,
}) {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [...catalogTypes, divisionType])
    ..onValue('meta.policyOptions', [
      ..._moduleOptions,
      ...extra,
      ...policyOptions,
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..onValue('period.lock.get', {'org': org, 'lockDate': null})
    ..onValue(
      'policy.get',
      saved ??
          {
            'org': org,
            'validFrom': '2026-01-01',
            'inventoryMethod': 'FIFO',
            'assets': {'assetThreshold': '20000.00', 'mnmaMethod': '100'},
            'closing': {'profitTaxPeriod': 'YEAR'},
            'production': {'defaultDivision': divisionMainId, 'maxLevel': 3},
          },
    )
    ..on('policy.set', (p) => {...asJsonMap(p['policy']), 'org': p['org']})
    ..on(
      'report.run',
      (p) => p['code'] == 'accounting_policy'
          ? policyOrderResult(notices: notices)
          : throw StateError('report ${p['code']}'),
    )
    ..on('catalog.get', (p) => divisions.firstWhere((d) => d['id'] == p['id']));
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] != 'division') return base(p);
    return page([
      for (final d in divisions)
        if (p['org'] == null || asJsonMap(d['data'])['org'] == p['org']) d,
    ]);
  });
  return rpc;
}

Future<AccountingPolicyCardHarness> _pump(
  WidgetTester tester,
  FakeRpc rpc, {
  PdfOpener? opener,
  Size size = const Size(1600, 2400),
  String org = org2Id,
  String? focusOption,
}) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(
          MemoryKeyValueStore({'session.period': '2026-03'}),
        ),
        if (opener != null) pdfOpenerProvider.overrideWithValue(opener),
      ],
      child: MaterialApp(
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        supportedLocales: const [Locale('uk', 'UA')],
        locale: const Locale('uk', 'UA'),
        home: Scaffold(
          body: SingleChildScrollView(
            child: AccountingPolicyCard(org: org, focusOption: focusOption),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(AccountingPolicyCardHarness.kind);
}

/// The note of 9.1 «ні» as the server gives it (mod-payroll policy).
const _noReserve =
    'забезпечення на оплату відпусток не створюється; за розд. I п. 7 '
    'НП(С)БО 25 таке право мають лише мікропідприємства й непідприємницькі '
    'товариства';

void main() {
  group('the form from the metadata of the server', () {
    testWidgets('the options of the core come with the modules (the policy '
        'options of the model of the build, meta.model), sections in the order '
        'of the order on the accounting policy', (tester) async {
      final rpc = _rpc();
      final card = await _pump(tester, rpc);
      expect(rpc.count('meta.model'), 1);
      expect(rpc.count('meta.policyOptions'), 0);
      expect(card.sectionTitles, [
        '1. Основні положення',
        '3. Продаж і закупівля',
        '5. Виробництво',
        '7. ПДВ',
        // The options that were once of the core section, in the sections of
        // their owners.
        '8. Необоротні активи',
        '9. Зарплата',
        '12. Закриття періоду',
      ]);
      // The names come from the server; the client defines none.
      final inventory = card.option('core', 'inventoryMethod');
      expect(inventory.label, 'Оцінка запасів при вибутті *');
      expect(inventory.text, 'ФІФО');
      expect(
        card.option('core', 'close79Monthly').checkbox.label,
        'Закривати рахунок 79 щомісяця',
      );
      // The requisites of the order are kept apart, in one row.
      expect(card.orderRequisites.has(FieldHarness.kind), isTrue);
      // The group name comes from the server.
      expect(card, showsText('Реквізити наказу'));
      expect(
        card.option('engine', 'orderPlace').label,
        'Наказ про облікову політику: місце складання',
      );
    });

    testWidgets('each option shows the number of its clause and its norm; an '
        'unchecked norm and a clause the order does not print have a status', (
      tester,
    ) async {
      final card = await _pump(tester, _rpc());
      final inventory = card.clause('core', 'inventoryMethod');
      expect(inventory.texts, [
        'п. 1.1',
        'НП(С)БО 9 «Запаси» п. 16, редакція від 01.01.2023',
      ]);
      expect(card.clauseStatuses('core', 'inventoryMethod'), isEmpty);
      // A program control: numbered but not printed.
      expect(card.clauseStatuses('core', 'allowNegativeStock'), [
        'у наказ не входить',
      ]);
      expect(card.clause('core', 'allowNegativeStock').texts.first, 'п. 1.2');
      // The norm is not checked against the primary source: a status, not a
      // «(перевірити)» in the text.
      expect(card.clauseStatuses('vat', 'exportBaseRate'), ['не звірено']);
      expect(card.clause('vat', 'exportBaseRate').texts, [
        'п. 7.2',
        'ПКУ п. 187.1',
        'не звірено',
      ]);
      // A clause of the appendix stays with its module, under its number.
      expect(card.clause('payroll', 'nightPercent').texts.first, 'п. 13.1');
      // The requisites of the order are not clauses.
      expect(card.hasId('status:policy-clause.engine.orderNumber'), isFalse);
    });

    testWidgets('the node of a clause says its number first, then its '
        'statuses — not the explanation of a status before the number (QA '
        'policy-client §3)', (tester) async {
      final card = await _pump(tester, _rpc());
      expect(
        card.semanticsTextOf('status:policy-clause.core.allowNegativeStock'),
        'п. 1.2\nу наказ не входить',
      );
      expect(
        card.semanticsTextOf('status:policy-clause.vat.exportBaseRate'),
        'п. 7.2\nПКУ п. 187.1\nне звірено',
      );
      // The explanation remains available to the mouse.
      expect(
        card.clauseTooltips('core', 'allowNegativeStock'),
        contains(
          'Номер пункту сталий, але наказ цього пункту не друкує: це не '
          'елемент облікової політики',
        ),
      );
    });

    testWidgets('a flat option is a top-level key, a module option a key of '
        'its section; unknown keys are kept', (tester) async {
      final rpc = _rpc();
      final card = await _pump(tester, rpc);
      await card
          .option('core', 'inventoryMethod')
          .choose('Середньозважена собівартість');
      await card.option('payroll', 'vacationReserve').toggle();
      await card.save();
      final sent = rpc.lastParams('policy.set');
      expect(sent['validFrom'], '2026-03-01');
      final policy = asJsonMap(sent['policy']);
      expect(policy['inventoryMethod'], 'AVERAGE');
      expect(policy['payroll'], {'vacationReserve': true});
      expect(policy.containsKey('core'), isFalse);
      expect(policy['production'], {
        'defaultDivision': divisionMainId,
        'maxLevel': 3,
      });
    });

    testWidgets('without the model there is no form, but an error with '
        '«Повторити», which asks for the model again', (tester) async {
      var fail = true;
      final rpc = _rpc();
      final options = rpc.handlerOf('meta.policyOptions')!;
      rpc.on('meta.policyOptions', (p) {
        if (fail) throw StateError('немає');
        return options(p);
      });
      final card = await _pump(tester, rpc);
      expect(card.modules, isNotShown);
      expect(card.loadError.canRetry, isTrue);
      fail = false;
      await card.loadError.retry();
      expect(card.modules, isShown);
      expect(card.option('core', 'inventoryMethod').text, 'ФІФО');
    });
  });

  group('what the order says about a value', () {
    testWidgets('«резерв відпусток — ні»: the ground the order prints, from '
        'the report; gone once the value changes', (tester) async {
      final card = await _pump(tester, _rpc());
      expect(
        card.note('payroll', 'vacationReserve').text,
        'У наказі: забезпечення на оплату відпусток не створюється; за '
        'розд. I п. 7 НП(С)БО 25 таке право мають лише мікропідприємства й '
        'непідприємницькі товариства',
      );
      await card.option('payroll', 'vacationReserve').toggle();
      expect(card.hasId('status:policy-note.payroll.vacationReserve'), isFalse);
    });

    testWidgets('notes of the metadata follow the value at once; a warning '
        'has its tone', (tester) async {
      final options = [
        for (final o in policyOptions)
          if (asJsonMap(o['field'])['name'] == 'inventoryMethod')
            {
              ...o,
              'clause': {
                ...asJsonMap(o['clause']),
                'valueNotes': [
                  {
                    'value': 'AVERAGE',
                    'note': 'на дату кожної операції з вибуття запасів',
                  },
                ],
              },
            }
          else if (asJsonMap(o['field'])['name'] == 'vacationReserve')
            {
              ...o,
              'clause': {
                ...asJsonMap(o['clause']),
                'valueNotes': [
                  {
                    'value': 'false',
                    'note': 'лише для мікропідприємств',
                    'tone': 'WARNING',
                  },
                ],
              },
            }
          else
            o,
      ];
      final rpc = _rpc()..onValue('meta.policyOptions', options);
      final card = await _pump(tester, rpc);
      expect(card.hasId('status:policy-note.core.inventoryMethod'), isFalse);
      await card
          .option('core', 'inventoryMethod')
          .choose('Середньозважена собівартість');
      expect(
        card.note('core', 'inventoryMethod').text,
        'У наказі: на дату кожної операції з вибуття запасів',
      );
      // The metadata wins over the text of the report.
      final reserve = card.note('payroll', 'vacationReserve');
      expect(reserve.text, 'У наказі: лише для мікропідприємств');
      expect(
        card.noteIcon('payroll', 'vacationReserve'),
        noticeIconOf(StatusTone.warning),
      );
      expect(
        card.noteIcon('core', 'inventoryMethod'),
        noticeIconOf(StatusTone.info),
      );
    });
  });

  group('the notes of the metadata (`clause.valueNotes`, server-small '
      '14.11.2026)', () {
    /// [policyOptions] with the notes the server gives: a warning for 9.1 «ні»,
    /// a note for 1.1 «середньозважена»; [unprinted] adds a clause that the
    /// order does not print, with its own note.
    List<JsonMap> withNotes({bool unprinted = false}) => [
      for (final o in policyOptions)
        switch (asJsonMap(o['field'])['name']) {
          'vacationReserve' => {
            ...o,
            'clause': {
              ...asJsonMap(o['clause']),
              'valueNotes': [
                {'value': 'false', 'note': _noReserve, 'tone': 'WARNING'},
              ],
            },
          },
          'allowNegativeStock' when unprinted => {
            ...o,
            'clause': {
              ...asJsonMap(o['clause']),
              'valueNotes': [
                {'value': 'true', 'note': 'списання в мінус дозволено'},
              ],
            },
          },
          _ => o,
        },
    ];

    testWidgets('«Резерв відпусток» set to «ні»: the warning shows at once, '
        'before Ctrl+S, with the tone of a warning; «так» drops it', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('meta.policyOptions', withNotes());
      final card = await _pump(tester, rpc);
      final reserve = card.option('payroll', 'vacationReserve');
      // saved «ні»
      expect(
        card.note('payroll', 'vacationReserve').text,
        'У наказі: $_noReserve',
      );
      await reserve.toggle();
      expect(card.hasId('status:policy-note.payroll.vacationReserve'), isFalse);
      await reserve.toggle();
      expect(
        card.note('payroll', 'vacationReserve').text,
        'У наказі: $_noReserve',
      );
      expect(
        card.noteIcon('payroll', 'vacationReserve'),
        noticeIconOf(StatusTone.warning),
      );
      expect(rpc.count('policy.set'), 0, reason: 'not saved: the metadata');
    });

    testWidgets('a note of a clause the order does not print is no «У '
        'наказі: …»', (tester) async {
      final rpc = _rpc()
        ..onValue('meta.policyOptions', withNotes(unprinted: true));
      final card = await _pump(tester, rpc);
      await card.option('core', 'allowNegativeStock').toggle();
      expect(
        card.note('core', 'allowNegativeStock').text,
        'Списання в мінус дозволено',
      );
    });
  });

  group('«Друк наказу»', () {
    testWidgets('Ctrl+P prints the order of the saved edition on the date of '
        'the card; the notice says it is a draft before printing', (
      tester,
    ) async {
      final opener = _RecordingOpener();
      final rpc = _rpc();
      final card = await _pump(tester, rpc, opener: opener);
      expect(rpc.lastParams('report.run'), {
        'code': 'accounting_policy',
        'params': {'org': org2Id, 'date': '2026-03-31'},
      });
      expect(card.notice(0).message, draftNotice);
      expect(card.notice(0).tone, StatusTone.warning);
      // What to do: the action of the catalogue under the notice.
      expect(card.notice(0).details, [
        'Вкажіть номер і дату наказу в реквізитах наказу облікової політики',
      ]);
      expect(card.printButton.label, 'Друк наказу');
      expect(card.printButton.tooltip, contains('(Ctrl+P)'));
      await card.option('core', 'inventoryMethod').focus();
      await card.keys.ctrl(LogicalKeyboardKey.keyP);
      expect(opener.targets, hasLength(1));
      final target = opener.targets.single as ReportPrint;
      expect(target.code, 'accounting_policy');
      expect(target.params, {'org': org2Id, 'date': '2026-03-31'});
    });

    testWidgets('unsaved changes are saved first: printing waits for Ctrl+S', (
      tester,
    ) async {
      final opener = _RecordingOpener();
      final rpc = _rpc();
      final card = await _pump(tester, rpc, opener: opener);
      final close79 = card.option('core', 'close79Monthly');
      await close79.toggle();
      expect(card.printButton.isEnabled, isFalse);
      await close79.focus();
      await card.keys.ctrl(LogicalKeyboardKey.keyP);
      expect(opener.targets, isEmpty);
      expect(
        card.screen,
        showsText(
          'Спершу запишіть зміни (Ctrl+S): друкується записана редакція',
        ),
      );
      await card.keys.save();
      expect(rpc.count('policy.set'), 1);
      // The order is requested again for the saved edition.
      expect(rpc.count('report.run'), 2);
      expect(card.printButton.isEnabled, isTrue);
      await card.printButton.tap();
      expect(opener.targets, hasLength(1));
    });

    testWidgets('an organization without an order (an entrepreneur): nothing '
        'to print, the notice says why', (tester) async {
      const fop =
          'Облікову політику визначає юридична особа: фізична особа — '
          'підприємець наказу про облікову політику не складає (Закон № '
          '996-XIV, ст. 2)';
      final rpc = _rpc()
        ..on(
          'report.run',
          (_) => {
            'title': 'Наказ про облікову політику',
            'columns': <Object?>[],
            'rows': <Object?>[],
            'notices': [
              {
                'field': '',
                'message': fop,
                'code': 'engine.policy_order_not_for_fop',
              },
            ],
          },
        );
      final card = await _pump(tester, rpc);
      expect(card.notice(0).message, fop);
      expect(card.notice(0).tone, StatusTone.info);
      expect(card.printButton.isEnabled, isFalse);
    });
  });

  group('a refused order is in sight', () {
    testWidgets('the refusal of the report of the order is a banner with '
        'its reason; «Повторити» asks it again', (tester) async {
      var refuse = true;
      final rpc = _rpc(notices: const [])
        ..on('report.run', (p) {
          if (refuse) {
            throw const RpcException(
              code: RpcErrorCode.validation,
              message: 'Не заповнено поле «Дата»',
            );
          }
          return policyOrderResult(notices: const []);
        });
      final card = await _pump(tester, rpc);
      expect(card.orderError.tone, StatusTone.error);
      expect(
        card.orderError.message,
        'Наказ про облікову політику не сформовано: Не заповнено поле «Дата»',
      );
      // The form is still there.
      expect(card.validFrom, isShown);

      refuse = false;
      final asked = rpc.count('report.run');
      await card.orderRetry.tap();
      expect(rpc.count('report.run'), greaterThan(asked));
      expect(card.has(NoticeBannerHarness.kind), isFalse);
    });

    testWidgets('a formed order: no banner of a refusal', (tester) async {
      final card = await _pump(tester, _rpc(notices: const []));
      expect(card.has(NoticeBannerHarness.kind), isFalse);
    });
  });

  group('the requisites of the order', () {
    JsonMap approved() => {
      'org': org2Id,
      'validFrom': '2026-01-01',
      'inventoryMethod': 'FIFO',
      'engine': {
        'orderNumber': '1-ОП',
        'orderDate': '2026-01-02',
        'orderPlace': 'м. Київ',
        'changeGround': 'Перехід на НП(С)БО',
      },
    };

    testWidgets('a new edition is a new order: its number, date and ground '
        'are cleared, the place stays; «Діє з» of the edition in force '
        'gives them back', (tester) async {
      final rpc = _rpc(saved: approved(), notices: const []);
      final card = await _pump(tester, rpc);
      expect(card.option('engine', 'orderNumber').text, '1-ОП');
      await card.option('core', 'close79Monthly').toggle();
      expect(card.option('engine', 'orderNumber').text, isEmpty);
      expect(card.option('engine', 'orderDate').text, isEmpty);
      expect(card.option('engine', 'changeGround').text, isEmpty);
      expect(card.option('engine', 'orderPlace').text, 'м. Київ');
      expect(
        card.newEditionHint.message,
        'Нова редакція з 01.03.2026 затверджується новим наказом: вкажіть '
        'його номер, дату й підставу зміни, інакше наказ друкується з '
        'позначкою «ПРОЄКТ». Щоб внести реквізити наказу чинної редакції, '
        'вкажіть «Діє з» 01.01.2026.',
      );

      // The edition in force changed in place keeps its order.
      await card.validFrom.commitText('01.01.2026');
      expect(card.option('engine', 'orderNumber').text, '1-ОП');
      expect(card.has(NoticeBannerHarness.kind), isFalse);
      await card.validFrom.commitText('01.03.2026');
      await card.save();
      expect(asJsonMap(rpc.lastParams('policy.set')['policy'])['engine'], {
        'orderPlace': 'м. Київ',
      });
    });

    testWidgets('the number and the date typed for the new edition are kept; '
        'Enter goes from one requisite to the next', (tester) async {
      final rpc = _rpc(saved: approved(), notices: const []);
      final card = await _pump(tester, rpc);
      final number = card.option('engine', 'orderNumber');
      await number.commitText('7-ОП');
      expect(card.screen.focusedFieldName, 'orderDate');
      await card.option('engine', 'orderDate').commitText('25.02.2026');
      expect(card.screen.focusedFieldName, 'orderPlace');
      await card
          .option('engine', 'changeGround')
          .enterText('Достовірніше відображення подій');
      await card.keys.save();
      final sent = asJsonMap(rpc.lastParams('policy.set')['policy']);
      expect(sent['engine'], {
        'orderNumber': '7-ОП',
        'orderDate': '2026-02-25',
        'orderPlace': 'м. Київ',
        'changeGround': 'Достовірніше відображення подій',
      });
    });

    testWidgets(
      'Enter from «Діє з» goes to the number of the order, past the buttons; Tab too, the buttons come after the options',
      (tester) async {
        final rpc = _rpc(saved: approved(), notices: const []);
        final card = await _pump(tester, rpc);
        // Nothing has changed, so «Записати політику» is disabled and «Друк
        // наказу» is the next focusable after «Діє з» in reading order.
        await card.validFrom.commitText('01.01.2026');
        expect(card.screen.focusedFieldName, 'orderNumber');
        // With a new edition «Записати політику» is enabled, but it is still
        // skipped.
        await card.validFrom.commitText('01.03.2026');
        expect(card.screen.focusedFieldName, 'orderNumber');
        await card.validFrom.focus();
        await card.keys.tab();
        expect(card.screen.focusedFieldName, 'orderNumber');
      },
    );

    FakeRpc refusing() => _rpc(saved: approved(), notices: const [])
      ..on(
        'policy.set',
        (_) => throw const RpcException(
          code: RpcErrorCode.periodLocked,
          message:
              'Період закрито: дата заборони змін 31.10.2026. Документи з '
              'датою 01.01.2026 змінювати не можна',
        ),
      );
    const refusal =
        'Період закрито: дата заборони змін 31.10.2026. Документи з датою '
        '01.01.2026 змінювати не можна';

    testWidgets('a save the server refuses (1002, closed period) keeps the '
        'focus in the text field Ctrl+S was pressed in («Що '
        'лишилося»)', (tester) async {
      final rpc = refusing();
      final card = await _pump(tester, rpc);
      final number = card.option('engine', 'orderNumber');
      await number.focus();
      await number.enterText('2-ОП');
      await card.keys.ctrl(LogicalKeyboardKey.keyS);
      expect(rpc.paramsOf('policy.set'), hasLength(1));
      expect(card.screen, showsText(refusal));
      expect(card.screen.focusedFieldName, 'orderNumber');
      expect(number.text, '2-ОП');
    });

    testWidgets('a refusal that names a field (1001 «policy.<option>», a '
        'module option «policy.<module>.<option>») puts the focus there', (
      tester,
    ) async {
      for (final (path, module, name) in [
        ('policy.inventoryMethod', 'core', 'inventoryMethod'),
        ('policy.assets.assetThreshold', 'assets', 'assetThreshold'),
        ('policy.production.defaultDivision', 'production', 'defaultDivision'),
      ]) {
        final rpc = _rpc(saved: approved(), notices: const [])
          ..on(
            'policy.set',
            (_) => throw RpcException(
              code: RpcErrorCode.validation,
              message: 'Помилка перевірки даних',
              data: {
                'kind': 'VALIDATION',
                'messages': [
                  {'field': path, 'message': 'Значення не підходить'},
                ],
              },
            ),
          );
        final card = await _pump(tester, rpc);
        final number = card.option('engine', 'orderNumber');
        await number.focus();
        await number.enterText('2-ОП');
        await card.keys.ctrl(LogicalKeyboardKey.keyS);
        expect(rpc.paramsOf('policy.set'), hasLength(1));
        expect(card.screen.focusedFieldName, name, reason: path);
        expect(card.option(module, name).hasFocus, isTrue, reason: path);
      }
    });

    testWidgets('an empty required option stops the save with the focus on '
        'it', (tester) async {
      final rpc = _rpc(saved: approved(), notices: const []);
      final card = await _pump(tester, rpc);
      final threshold = card.option('assets', 'assetThreshold');
      await threshold.focus();
      await threshold.enterText('');
      await card.option('engine', 'orderNumber').focus();
      await card.keys.ctrl(LogicalKeyboardKey.keyS);
      expect(rpc.paramsOf('policy.set'), isEmpty);
      expect(card.screen.focusedFieldName, 'assetThreshold');
    });

    testWidgets('… and in the option (a list) Ctrl+S was pressed in', (
      tester,
    ) async {
      final rpc = refusing();
      final card = await _pump(tester, rpc);
      final inventory = card.option('core', 'inventoryMethod');
      await inventory.choose('Середньозважена собівартість');
      expect(card.screen.focusedFieldName, 'inventoryMethod');
      await card.keys.ctrl(LogicalKeyboardKey.keyS);
      expect(rpc.paramsOf('policy.set'), hasLength(1));
      expect(card.screen, showsText(refusal));
      expect(card.screen.focusedFieldName, 'inventoryMethod');
    });

    testWidgets('… and on «Записати політику» when it was pressed with '
        'Enter', (tester) async {
      final rpc = refusing();
      final card = await _pump(tester, rpc);
      await card.option('engine', 'orderNumber').commitText('2-ОП');
      await card.saveButton.ensureVisible();
      await card.saveButton.focus();
      await card.keys.enter();
      expect(rpc.paramsOf('policy.set'), hasLength(1));
      expect(card.screen, showsText(refusal));
      expect(card.saveButton.hasFocus, isTrue);
    });

    testWidgets('a new edition after the date of the card (the period ends '
        'on a locked day) says where it is seen', (tester) async {
      final rpc = _rpc()
        ..onValue('period.lock.get', {'org': org2Id, 'lockDate': '2026-03-31'});
      final card = await _pump(tester, rpc);
      expect(card.validFrom.text, '01.04.2026');
      await card.option('core', 'close79Monthly').toggle();
      await card.save();
      expect(rpc.lastParams('policy.set')['validFrom'], '2026-04-01');
      expect(
        card.screen,
        showsText(
          'Облікову політику збережено з 01.04.2026. На 31.03.2026 діє '
          'попередня редакція: нову видно й друкується з робочого періоду, '
          'що містить 01.04.2026',
        ),
      );
    });

    testWidgets('a long save says that the books are recalculated, in the '
        'place of the edition in force', (tester) async {
      final answer = Completer<Object?>();
      final rpc = _rpc()..on('policy.set', (_) => answer.future);
      final card = await _pump(tester, rpc);
      expect(card.inForceLine, 'Чинна редакція з 01.01.2026');
      await card.option('core', 'close79Monthly').toggle();
      await card.startSave();
      // A quick response causes no flicker.
      expect(card.savingLine, isEmpty);
      await card.pump(DsDuration.loadingDelay);
      expect(
        card.savingLine,
        'Перераховуємо облік з 01.03.2026: на великій базі це триває кілька '
        'хвилин',
      );
      expect(card.inForceLine, isEmpty);
      answer.complete({
        ...asJsonMap(rpc.lastParams('policy.set')['policy']),
        'org': org2Id,
      });
      await card.settle();
      expect(card.savingLine, isEmpty);
      expect(card.inForceLine, 'Чинна редакція з 01.01.2026');
    });

    testWidgets('the warnings of policy.set stay on the card', (tester) async {
      final rpc = _rpc()
        ..on(
          'policy.set',
          (p) => {
            ...asJsonMap(p['policy']),
            'org': p['org'],
            'warnings': [
              {
                'field': 'policy.engine.changeGround',
                'message':
                    'Облікову політику змінено з 01.03.2026 — не з початку '
                    'року: вкажіть підставу зміни (НП(С)БО 6 п. 9)',
              },
            ],
          },
        );
      final card = await _pump(tester, rpc);
      await card.option('core', 'close79Monthly').toggle();
      await card.save();
      expect(card.savedWarnings.messages, [
        'Облікову політику змінено з 01.03.2026 — не з початку року: вкажіть '
            'підставу зміни (НП(С)БО 6 п. 9)',
      ]);
    });
  });

  // All keys of the policy are options of the form, among them a list of
  // accounts and a set of named values.
  group('a list of accounts and a set of values', () {
    final extra = <JsonMap>[
      {
        'module': 'core',
        'moduleLabel': 'Основні положення',
        'flat': true,
        'field': {
          'name': 'fxNonOperatingAccounts',
          'label': 'Рахунки неопераційних монетарних статей',
          'kind': 'ACCOUNT',
          'multiple': true,
        },
        'clause': {'number': '1.6', 'section': 'core', 'printed': false},
      },
      {
        'module': 'statements',
        'moduleLabel': 'Фінансова звітність',
        'field': {
          'name': 'editionOverride',
          'label': 'Видання форм фінансової звітності',
          'kind': 'COMPOSITE',
          'parts': [
            {
              'name': '1-м',
              'label': 'Форма № 1-м',
              'kind': 'ENUM',
              'enumValues': [
                {'value': '2026.1', 'label': '№ 1-м — видання 2026.1'},
                {'value': '2027.1', 'label': '№ 1-м — видання 2027.1'},
              ],
            },
          ],
        },
        'clause': {'number': '14.5', 'section': 'statements', 'printed': false},
      },
    ];

    testWidgets('are fields of the form, saved under their keys', (
      tester,
    ) async {
      final rpc = _rpc(extra: extra);
      final card = await _pump(tester, rpc);
      final list = card.option('core', 'fxNonOperatingAccounts');
      expect(list, isShown);
      await list.enterText('14, 60');
      final editions = card
          .option('statements', 'editionOverride')
          .first(DsCompositeFieldHarness.kind);
      await editions.openParts();
      await editions.partsDialog.form
          .field('1-м')
          .choose('№ 1-м — видання 2027.1');
      await card.screen.keys.submit();
      expect(editions.partsDialog.exists, isFalse);
      expect(editions.text, '№ 1-м — видання 2027.1');
      await card.save();
      final sent = asJsonMap(rpc.lastParams('policy.set')['policy']);
      // A top-level key of the record (a flat option), a list of codes.
      expect(sent['fxNonOperatingAccounts'], ['14', '60']);
      expect(asJsonMap(sent['statements'])['editionOverride'], {
        '1-м': '2027.1',
      });
    });

    testWidgets('a saved list and a saved set are shown in one line', (
      tester,
    ) async {
      final rpc = _rpc(
        extra: extra,
        saved: {
          'org': org2Id,
          'validFrom': '2026-01-01',
          'inventoryMethod': 'FIFO',
          'fxNonOperatingAccounts': ['14', '35'],
          'statements': {
            'editionOverride': {'1-м': '2026.1'},
          },
        },
      );
      final card = await _pump(tester, rpc);
      expect(card.option('core', 'fxNonOperatingAccounts').text, '14, 35');
      expect(
        card
            .option('statements', 'editionOverride')
            .first(DsCompositeFieldHarness.kind)
            .text,
        '№ 1-м — видання 2026.1',
      );
    });
  });

  testWidgets('module options are shown with names and the policy '
      'organization (A16)', (tester) async {
    final rpc = _rpc();
    final card = await _pump(tester, rpc);
    // The stored id is shown by its name, not as an id.
    final division = card.option('production', 'defaultDivision');
    expect(division.text, 'Основний цех');
    expect(card, hidesText(divisionMainId));
    // An unset option shows its default.
    expect(card.option('trade', 'minBaseControl').isChecked, isTrue);

    // F4: the picker (a click opens the list under the field).
    await division.openPicker();
    // The page asks only for the divisions of the policy's organization, not of
    // every one.
    expect(rpc.lastParams('catalog.list')['org'], org2Id);
    // The server filters by the policy form (`policy:<module>`).
    final choice = asJsonMap(rpc.lastParams('catalog.list')['choice']);
    expect(choice['form'], 'policy:production');
    expect(choice['field'], 'defaultDivision');
    expect(choice['org'], org2Id);
    expect(asJsonMap(choice['values'])['defaultDivision'], divisionMainId);
    final picker = card.screen.picker;
    expect(picker, showsText('Цех ФОП'));
    expect(picker, hidesText('Основний цех'));
    await picker.table.rowWithText('Цех ФОП').select();
    await picker.chooseSelected();
    await card.save();

    final sent = asJsonMap(rpc.lastParams('policy.set')['policy']);
    // The section keeps its other keys.
    expect(sent['production'], {
      'defaultDivision': divisionOtherOrgId,
      'maxLevel': 3,
    });
    expect(sent.containsKey('trade'), isFalse);
  });

  testWidgets('the share of the previous year in the «ПДВ» section: a percent '
      'and its year, Enter goes from one to the other', (tester) async {
    final rpc = _rpc(
      extra: [
        {
          'module': 'vat',
          'moduleLabel': 'ПДВ',
          'field': {
            'name': 'previousYearShare',
            'label': 'Частка оподатковуваних операцій за попередній рік, %',
            'kind': 'DECIMAL',
            'constraints': {'min': 0, 'max': 100},
          },
          'clause': {'number': '7.6', 'section': 'vat', 'printed': false},
        },
        {
          'module': 'vat',
          'moduleLabel': 'ПДВ',
          'field': {
            'name': 'previousYearShareYear',
            'label': 'Рік, за який розраховано частку',
            'kind': 'INT',
            'constraints': {'min': 2000, 'max': 2100},
          },
          'clause': {'number': '7.7', 'section': 'vat', 'printed': false},
        },
      ],
    );
    final card = await _pump(tester, rpc);
    final share = card.option('vat', 'previousYearShare');
    expect(share.label, 'Частка оподатковуваних операцій за попередній рік, %');
    await share.commitText('30,5');
    // Enter = the next field: the year
    expect(card.screen.focusedFieldName, 'previousYearShareYear');
    await card.option('vat', 'previousYearShareYear').commitText('2025');
    await card.save();

    final sent = asJsonMap(rpc.lastParams('policy.set')['policy']);
    final vat = asJsonMap(sent['vat']);
    expect(
      Decimal.parse(vat['previousYearShare'].toString()).normalize(),
      Decimal.parse('30.5'),
    );
    expect(vat['previousYearShareYear'].toString(), '2025');
  });

  group('the section «Податки» (tax): the same for a legal entity and an '
      'entrepreneur', () {
    /// `tax.paymentDueFromMovedDeadline` as `meta.policyOptions` gives it
    /// (engine `register_tax_section`).
    const movedDeadline = <String, Object?>{
      'module': 'tax',
      'moduleLabel': 'Податки',
      'field': {
        'name': 'paymentDueFromMovedDeadline',
        'label':
            'Строк сплати — від граничного строку подання декларації, '
            'перенесеного з вихідного',
        'kind': 'BOOL',
        'default': false,
        'hint':
            'Для всіх строків сплати від граничного строку подання '
            'декларації: єдиний податок і ВЗ ФОП, податки з невиплаченого '
            'доходу (пп. 168.1.5 ПКУ), податок на виведений капітал, '
            'екоподаток і рента. Типово — від неперенесеного дня, як календар '
            'ДПС (п. 57.1, 49.20 ПКУ)',
      },
      'clause': {
        'number': '16.1',
        'section': 'tax',
        'printed': false,
        'norm': {
          'act': 'ПКУ',
          'article': 'п. 57.1 абз. 1, п. 49.20',
          'verified': false,
        },
      },
    };

    for (final (org, who) in [(orgId, 'ТОВ'), (org2Id, 'ФОП')]) {
      testWidgets('$who: the option is in «16. Податки», off by default, and '
          'is saved as tax.paymentDueFromMovedDeadline', (tester) async {
        final rpc = _rpc(org: org, extra: [movedDeadline]);
        final card = await _pump(tester, rpc, org: org);
        expect(card.sectionTitles.last, '16. Податки');
        final option = card.option('tax', 'paymentDueFromMovedDeadline');
        expect(
          option.checkbox.label,
          'Строк сплати — від граничного строку подання декларації, '
          'перенесеного з вихідного',
        );
        expect(option.checkbox.isChecked, isFalse);
        expect(
          card.clause('tax', 'paymentDueFromMovedDeadline').texts.first,
          'п. 16.1',
        );
        expect(card.clauseStatuses('tax', 'paymentDueFromMovedDeadline'), [
          'не звірено',
          'у наказ не входить',
        ]);
        await option.toggle();
        await card.save();
        final sent = asJsonMap(rpc.lastParams('policy.set')['policy']);
        expect(rpc.lastParams('policy.set')['org'], org);
        expect(sent['tax'], {'paymentDueFromMovedDeadline': true});
        expect(sent.containsKey('fop'), isFalse);
      });
    }

    testWidgets('the open build does not say whether the norm was checked '
        '(no `verified`): the clause has no status «не звірено»', (
      tester,
    ) async {
      final open = <String, Object?>{
        ...movedDeadline,
        'clause': {
          ...asJsonMap(movedDeadline['clause']),
          'norm': {'act': 'ПКУ', 'article': 'п. 57.1 абз. 1, п. 49.20'},
        },
      };
      final card = await _pump(
        tester,
        _rpc(org: orgId, extra: [open]),
        org: orgId,
      );
      expect(card.clause('tax', 'paymentDueFromMovedDeadline').texts, [
        'п. 16.1',
        'ПКУ п. 57.1 абз. 1, п. 49.20',
        'у наказ не входить',
      ]);
      expect(card.clauseStatuses('tax', 'paymentDueFromMovedDeadline'), [
        'у наказ не входить',
      ]);
    });
  });

  group('the reserve for doubtful debts: a group of options of the section '
      '«Закриття періоду» (12.4), the classes of the options (A4)', () {
    const method = 'closing.doubtfulDebts.method';
    final doubtful = <JsonMap>[
      // The server sends the parts of a group in the order of its struct, the
      // period before the method here: the form puts 12.4 first.
      {
        'module': 'closing',
        'moduleLabel': 'Закриття періоду',
        'class': 'ELEMENT',
        'setup': true,
        'group': 'doubtfulDebts',
        'field': {
          'name': 'period',
          'label': 'Періодичність визначення резерву',
          'kind': 'ENUM',
          'default': 'YEAR',
          'enumValues': [
            {'value': 'YEAR', 'label': 'На річну дату балансу'},
            {'value': 'QUARTER', 'label': 'На кожну квартальну дату балансу'},
          ],
        },
      },
      {
        'module': 'closing',
        'moduleLabel': 'Закриття періоду',
        'class': 'ELEMENT',
        'setup': true,
        'group': 'doubtfulDebts',
        'field': {
          'name': 'method',
          'label': 'Резерв сумнівних боргів: метод',
          'kind': 'ENUM',
          'enumValues': [
            {'value': 'NONE', 'label': 'Не створювати'},
            {'value': 'ABSOLUTE', 'label': 'За абсолютною сумою'},
            {'value': 'AGING', 'label': 'За коефіцієнтом сумнівності'},
          ],
        },
        'clause': {
          'number': '12.4',
          'section': 'closing',
          'norm': {
            'act': 'НП(С)БО 10 «Дебіторська заборгованість»',
            'article': 'п. 7, 8',
            'redaction': '2025-01-01',
            'verified': true,
          },
          'valueNotes': [
            {
              'value': 'NONE',
              'note': 'не створювати — лише мікропідприємства',
              'tone': 'WARNING',
            },
            {
              'value': 'null',
              'note': 'метод не обрано — резерв не нараховується',
              'tone': 'WARNING',
            },
          ],
        },
      },
      {
        'module': 'closing',
        'moduleLabel': 'Закриття періоду',
        'class': 'ELEMENT',
        'setup': true,
        'group': 'doubtfulDebts',
        'field': {
          'name': 'agingBuckets',
          'label': 'Групи заборгованості за строками непогашення',
          'kind': 'COMPOSITE',
          'multiple': true,
          'visibleWhen': {
            'field': 'method',
            'in': ['AGING'],
          },
          'parts': [
            {'name': 'overDays', 'label': 'Понад днів', 'kind': 'INT'},
            {
              'name': 'rate',
              'label': 'Коефіцієнт сумнівності',
              'kind': 'DECIMAL',
            },
          ],
        },
      },
      {
        'module': 'closing',
        'moduleLabel': 'Закриття періоду',
        'class': 'ELEMENT',
        'setup': true,
        'group': 'doubtfulDebts',
        'field': {
          'name': 'accounts',
          'label': 'Рахунки дебіторської заборгованості',
          'kind': 'ACCOUNT',
          'multiple': true,
        },
      },
      {
        'module': 'closing',
        'moduleLabel': 'Закриття періоду',
        'class': 'ORG_SETTING',
        'field': {
          'name': 'largeTaxpayer',
          'label': 'Великий платник податків',
          'kind': 'BOOL',
          'default': false,
        },
        'clause': {'number': '12.20', 'section': 'closing', 'printed': false},
      },
    ];

    testWidgets('the method is on the form with its clause 12.4, the parts '
        'of the group follow it; an unchosen method and «не створювати» '
        'warn', (tester) async {
      final card = await _pump(tester, _rpc(extra: doubtful));
      final m = card.option('closing', 'method', group: 'doubtfulDebts');
      expect(m.label, 'Резерв сумнівних боргів: метод');
      expect(card.clause('closing', 'method', group: 'doubtfulDebts').texts, [
        'п. 12.4',
        'НП(С)БО 10 «Дебіторська заборгованість» п. 7, 8, редакція від '
            '01.01.2025',
      ]);
      // The table waits for «за коефіцієнтом сумнівності».
      expect(
        card.optionIds('closing'),
        containsAllInOrder([
          method,
          'closing.doubtfulDebts.period',
          'closing.doubtfulDebts.accounts',
        ]),
      );
      expect(
        card.optionIds('closing'),
        isNot(contains('$method.agingBuckets')),
      );
      expect(
        card.note('closing', 'method', group: 'doubtfulDebts').text,
        'У наказі: метод не обрано — резерв не нараховується',
      );
      await m.choose('Не створювати');
      expect(
        card.note('closing', 'method', group: 'doubtfulDebts').text,
        'У наказі: не створювати — лише мікропідприємства',
      );
      expect(
        card.noteIcon('closing', 'method', group: 'doubtfulDebts'),
        noticeIconOf(StatusTone.warning),
      );
    });

    testWidgets('«за коефіцієнтом сумнівності» shows the table; two rows typed '
        'from the keyboard (Ins, Enter) are saved in the group of the '
        'section, the other keys of the section kept', (tester) async {
      final rpc = _rpc(extra: doubtful);
      final card = await _pump(tester, rpc);
      await card
          .option('closing', 'method', group: 'doubtfulDebts')
          .choose('За коефіцієнтом сумнівності');
      expect(
        card.optionIds('closing'),
        containsAllInOrder([
          method,
          'closing.doubtfulDebts.period',
          'closing.doubtfulDebts.agingBuckets',
          'closing.doubtfulDebts.accounts',
        ]),
      );
      final table = card.table(
        'closing',
        'agingBuckets',
        group: 'doubtfulDebts',
      );
      expect(table.rowCount, 0);
      expect(card, showsText('Рядків немає. Натисніть Ins, щоб додати рядок.'));
      await table.addButton.tap();
      expect(table.rowCount, 1);
      expect(table.focusedRow, 0);
      await card.keys.typeText('90');
      await card.keys.enterAsTheBrowser();
      await card.keys.typeText('0,2');
      await card.keys.enterAsTheBrowser();
      // The last cell moves on to «Додати рядок», and Ins there adds a row.
      expect(table.addButton.hasFocus, isTrue);
      await table.insertRow();
      expect(table.rowCount, 2);
      expect(table.focusedRow, 1);
      await card.keys.typeText('365');
      await card.keys.enterAsTheBrowser();
      await card.keys.typeText('1');
      await card.keys.enterAsTheBrowser();
      // An empty row is not a part of the value.
      await table.insertRow();
      expect(table.rowCount, 3);
      await card.save();
      final sent = asJsonMap(rpc.lastParams('policy.set')['policy']);
      expect(sent['closing'], {
        'profitTaxPeriod': 'YEAR',
        'doubtfulDebts': {
          'method': 'AGING',
          'agingBuckets': [
            {'overDays': 90, 'rate': 0.2},
            {'overDays': 365, 'rate': 1},
          ],
        },
      });
    });

    testWidgets('Del on a row of the table deletes it after a question', (
      tester,
    ) async {
      final rpc = _rpc(
        extra: doubtful,
        saved: {
          'org': org2Id,
          'validFrom': '2026-01-01',
          'inventoryMethod': 'FIFO',
          'closing': {
            'doubtfulDebts': {
              'method': 'AGING',
              'agingBuckets': [
                {'overDays': 90, 'rate': 0.2},
                {'overDays': 365, 'rate': 1},
              ],
            },
          },
        },
      );
      final card = await _pump(tester, rpc);
      final table = card.table(
        'closing',
        'agingBuckets',
        group: 'doubtfulDebts',
      );
      expect(table.rowCount, 2);
      expect(
        card
            .tableCell('closing', 'agingBuckets', 0, 0, group: 'doubtfulDebts')
            .text,
        '90',
      );
      await card
          .tableCell('closing', 'agingBuckets', 0, 1, group: 'doubtfulDebts')
          .focus();
      await card.keys.end();
      await table.deleteRow();
      final ask = card.screen.first(ConfirmDialogHarness.kind);
      expect(ask.title, 'Видалити рядок?');
      await ask.confirmButton.tap();
      expect(table.rowCount, 1);
      await card.save();
      final sent = asJsonMap(rpc.lastParams('policy.set')['policy']);
      expect(asJsonMap(asJsonMap(sent['closing'])['doubtfulDebts']), {
        'method': 'AGING',
        'agingBuckets': [
          {'overDays': 365, 'rate': 1},
        ],
      });
    });

    testWidgets('a section with options of two classes shows each class under '
        'its caption, elements first; a section of one class has none', (
      tester,
    ) async {
      final card = await _pump(tester, _rpc(extra: doubtful));
      expect(
        card.classCaption('closing', 'ELEMENT').text,
        'Елементи облікової політики',
      );
      expect(
        card.classCaption('closing', 'ORG_SETTING').text,
        'Налаштування організації',
      );
      expect(card.classCaption('closing', 'TAX_CHOICE').exists, isFalse);
      expect(
        card.classCaption('closing', 'ELEMENT').rect.top,
        lessThan(card.classCaption('closing', 'ORG_SETTING').rect.top),
      );
      expect(
        card.option('closing', 'largeTaxpayer').rect.top,
        greaterThan(card.classCaption('closing', 'ORG_SETTING').rect.top),
      );
      expect(card.classCaption('payroll', 'ELEMENT').exists, isFalse);
    });

    testWidgets('a link to the method (a step of the closing, `link.option`) '
        'opens the card on it; a refusal of the method puts the focus there', (
      tester,
    ) async {
      final card = await _pump(
        tester,
        _rpc(extra: doubtful),
        focusOption: method,
      );
      expect(card.screen.focusedFieldName, 'method');
      expect(
        card.option('closing', 'method', group: 'doubtfulDebts').hasFocus,
        isTrue,
      );

      final rpc =
          _rpc(
            extra: doubtful,
            saved: {
              'org': org2Id,
              'validFrom': '2026-01-01',
              'inventoryMethod': 'FIFO',
              'engine': {'orderNumber': '1-ОП', 'orderDate': '2026-01-02'},
            },
            notices: const [],
          )..on(
            'policy.set',
            (_) => throw RpcException(
              code: RpcErrorCode.validation,
              message: 'Помилка перевірки даних',
              data: {
                'kind': 'VALIDATION',
                'messages': [
                  {'field': 'policy.$method', 'message': 'Оберіть метод'},
                ],
              },
            ),
          );
      final refused = await _pump(tester, rpc);
      final number = refused.option('engine', 'orderNumber');
      await number.focus();
      await number.enterText('2-ОП');
      await refused.keys.ctrl(LogicalKeyboardKey.keyS);
      expect(rpc.paramsOf('policy.set'), hasLength(1));
      expect(
        refused.option('closing', 'method', group: 'doubtfulDebts').hasFocus,
        isTrue,
      );
    });
  });

  testWidgets('the options fill the width of the card: more columns in a '
      'wider window', (tester) async {
    var card = await _pump(tester, _rpc(), size: const Size(1280, 2400));
    final narrow = card.option('core', 'inventoryMethod').size.width;
    card = await _pump(tester, _rpc(), size: const Size(2560, 2400));
    final wide = card.option('core', 'inventoryMethod').size.width;
    expect(wide, lessThan(narrow * 1.2));
    expect(card.modules.size.width, greaterThan(2400));
  });
}
