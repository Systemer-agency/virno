// Checks the setup wizard from the keyboard: every step opens with the focus in
// its first field and can be completed without a mouse, also against a server
// that responds later than the next frame, as a real one does.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/setup/setup_logic.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'setup_wizard_fixtures.dart';
import 'setup_wizard_page_harness.dart';

SetupWizardPageHarness _wizard(TestApp app) =>
    app.harness(SetupWizardPageHarness.kind);

/// A filled draft of a ТОВ on the step [step] (from 0).
JsonMap _llcDraft(String step, {String legalForm = 'llc', String? start}) => {
  'version': 2,
  'legalForm': legalForm,
  'step': step,
  'requisites': {
    'fullName': 'Товариство «Рахунки»',
    'shortName': 'ТОВ «Рахунки»',
    'code': '34554325',
    'address': 'м. Київ',
    'directorName': 'Олена ТЕСТОВА',
    'accountantName': 'Оксана СИДОРЕНКО',
  },
  'tax': {'taxSystem': 'GENERAL', 'profitTaxPeriod': 'QUARTER'},
  'vat': {'vatPayer': false},
  'policy': {'inventoryMethod': 'FIFO', 'assetThreshold': '20000.00'},
  'start': {'date': start, 'setLockDate': false},
};

/// The wizard's server; saving the draft takes [saveDelay], longer than a
/// frame, so «Далі» is still busy when the next step is shown.
FakeRpc _server(
  JsonMap? draft, {
  Duration saveDelay = const Duration(milliseconds: 50),
}) => standardRpc()
  ..onValue('meta.policyOptions', setupPolicyOptions)
  ..onValue('setup.draft.get', {'draft': draft})
  ..on('setup.draft.set', (_) async {
    await Future<void>.delayed(saveDelay);
    return <String, Object?>{};
  })
  ..onValue('org.create', {
    'org': {'id': orgId},
    'documents': const <Object?>[],
    'warnings': const <Object?>[],
  });

void main() {
  testWidgets('every step opens with the focus in its first field and the '
      'wizard is passed with the keyboard alone, the server answering later '
      'than the frame', (tester) async {
    // The server: money without its source leaves 45 000,00 on 00.
    final rpc = _server(null)
      ..onValue(
        'setup.preview',
        setupAnswer(
          entries: [
            ['301', '00', '45000.00'],
          ],
          dr: '45000.00',
          cr: '0.00',
          difference: '45000.00',
          warnings: [
            (
              'draft.balances',
              'Залишки не збалансовані: дебет більше на 45 000,00. Перевірте '
                  'капітал (40, 44)',
            ),
          ],
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    // Frames come as in a real build: one immediately, the responses later.
    HarnessSettle.framesOnly();

    // 1. «Вид суб'єкта»: the chosen kind; ↓ / ↑ change it.
    expect(w.stepTitle, 'Крок 1 з 9: Вид суб\'єкта');
    expect(w.kinds.focusedValue, 'llc');
    await w.keys.arrowDown();
    expect((w.kinds.value, w.kinds.focusedValue), ('pe', 'pe'));
    await w.keys.arrowUp();
    expect((w.kinds.value, w.kinds.focusedValue), ('llc', 'llc'));
    await w.keys.submit();

    // 2. «Реквізити»: the full name; Enter goes from field to field.
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    expect(w.input('requisites.fullName').hasFocus, isTrue);
    // (the Enter of a text field is the action of the input method)
    await w.keys.typeText('Товариство з обмеженою відповідальністю «Клавіша»');
    await w.input('requisites.fullName').commit();
    expect(w.input('requisites.shortName').hasFocus, isTrue);
    expect(w.input('requisites.shortName').text, 'ТОВ «Клавіша»');
    await w.input('requisites.shortName').commit();
    expect(w.input('requisites.code').hasFocus, isTrue);
    await w.keys.typeText('34554325');
    await w.input('requisites.address').focus();
    await w.keys.typeText('м. Київ, вул. Прикладна, 1');
    await w.input('requisites.directorName').focus();
    await w.keys.typeText('Олена ТЕСТОВА');
    await w.input('requisites.accountantName').focus();
    await w.keys.typeText('Ірина ПРИКЛАДНА');
    await w.keys.submit();

    // 3. «Система оподаткування»: its first list.
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    expect(w.field('tax.taxSystem').hasFocus, isTrue);
    await w.keys.submit();

    // 4. «ПДВ»: the flag.
    expect(w.stepTitle, 'Крок 4 з 9: ПДВ');
    expect(w.field('vat.vatPayer').hasFocus, isTrue);
    await w.keys.submit();

    // 5. «Облікова політика»: its first list.
    expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
    expect(w.field('policy.inventoryMethod').hasFocus, isTrue);
    // An employer that is not a micro-enterprise is asked for the vacation
    // reserve percent; Enter in its field moves on.
    await w.type('policy.payroll.vacationReservePercent', '8,5');
    await w.keys.submit();

    // 6. «План рахунків»: there are no rows yet, only «Додати субрахунок».
    expect(w.stepTitle, 'Крок 6 з 9: План рахунків');
    expect(w.rows('subaccounts').addButton.hasFocus, isTrue);
    await w.keys.submit();

    // 7. «Дата початку обліку»: the month is typed, as in a document.
    expect(w.stepTitle, 'Крок 7 з 9: Дата початку обліку');
    expect(w.startMonth.hasFocus, isTrue);
    await w.keys.typeText('10.2026');
    await w.keys.submit();

    // 8. «Залишки»: the tab strip; Ins adds a row to the open tab and its first
    //    field takes the focus.
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(app.screen, showsTextContaining('30.09.2026', times: null));
    expect(w.balanceTabs.hasFocus, isTrue);
    await w.keys.insertRow();
    expect(w.rows('cash').focusedRow, 0);
    // «Вид» is «Каса», so Enter goes on to the amount.
    await w.keys.enter();
    expect(w.rowField('cash', 0, 'amount').hasFocus, isTrue);
    await w.keys.typeText('45000');
    expect(w.rowField('cash', 0, 'amount').text, '45000');
    await w.keys.submit();

    // 9. «Підсумок»: there are no fields, so the focus is on «Створити» once
    //    «Далі» has saved the draft; Ctrl+Enter acts at the first press.
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    expect(w.createButton.hasFocus, isTrue);
    expect(rpc.count('org.create'), 0);
    await w.keys.submit();
    // Money without its source is not balanced, so the wizard asks first.
    final ask = app.screen.dialogWithId('confirm');
    expect(ask.title, 'Залишки не збалансовані');
    await ask.dismiss();
    expect(rpc.count('org.create'), 0);
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
  });

  testWidgets(
    '«Вид суб\'єкта» opens on the chosen kind, not on the first one; Tab leaves the group (one stop) for «Далі», Shift+Tab comes back; Enter goes to «Далі» and the next Enter opens step 2',
    (tester) async {
      final app = await pumpApp(
        tester,
        _server(_llcDraft('0', legalForm: 'fop'), saveDelay: Duration.zero),
        location: '/setup',
      );
      final w = _wizard(app);
      // A ФОП has no general system (`setup.taxOption.list`): the draft takes
      // the 3rd group at the rate of a non-payer, so there is no «ПДВ» step.
      expect(w.stepTitle, 'Крок 1 з 6: Вид суб\'єкта');
      expect(w.hasId('field:legalForm'), isTrue);
      expect(w.kinds.optionIds, [
        'option:llc',
        'option:pe',
        'option:jsc',
        'option:other_legal',
        'option:fop',
      ]);
      expect((w.kinds.value, w.kinds.focusedValue), ('fop', 'fop'));
      await w.keys.tab();
      expect(w.nextButton.hasFocus, isTrue);
      await w.keys.shiftTab();
      expect(w.kinds.focusedValue, 'fop');
      await w.keys.arrowUp();
      expect(
        (w.kinds.value, w.kinds.focusedValue),
        ('other_legal', 'other_legal'),
      );
      expect(w.stepTitle, 'Крок 1 з 8: Вид суб\'єкта');
      await w.keys.enter();
      expect(w.nextButton.hasFocus, isTrue);
      await w.keys.enter();
      expect(w.stepTitle, 'Крок 2 з 8: Реквізити');
    },
  );

  testWidgets(
    '«Підсумок» gets the focus on «Створити» although «Далі» is still saving the draft when the step is shown: Ctrl+Enter from the strip of the tabs of «Залишки», then Ctrl+Enter creates at once',
    (tester) async {
      final rpc = _server(_llcDraft('7', start: '2026-02-01'));
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      HarnessSettle.framesOnly();
      expect(w.stepTitle, 'Крок 8 з 9: Залишки');
      expect(w.balanceTabs.hasFocus, isTrue);
      await w.keys.submit();
      expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
      expect(w.createButton.hasFocus, isTrue);
      await w.keys.tab();
      expect(w.backButton.hasFocus, isTrue);
      await w.keys.shiftTab();
      await w.keys.submit();
      expect(rpc.count('org.create'), 1);
    },
  );

  // A key pressed before the focus is there: the second Ctrl+Enter of a quick
  // double press comes while «Далі» is still saving the draft and «Створити» is
  // disabled. The running action takes it; it is neither typed into a field nor
  // queued, because a double press must not create the enterprise unseen. The
  // summary is shown and «Створити» gets the focus.
  testWidgets('a second Ctrl+Enter while «Далі» saves the draft does not '
      'create: «Підсумок» is shown with the focus on «Створити»', (
    tester,
  ) async {
    final rpc = _server(
      _llcDraft('7', start: '2026-02-01'),
      saveDelay: const Duration(seconds: 2),
    );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    HarnessSettle.framesOnly();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.keys.submit();
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    expect(w.createButton.isEnabled, isFalse);
    await w.keys.submit();
    await w.pump(const Duration(seconds: 2));
    await w.settle();
    expect(rpc.count('org.create'), 0);
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    expect(w.createButton.hasFocus, isTrue);
    // «Створити» saves the draft first
    await w.keys.submit();
    await w.pump(const Duration(seconds: 2));
    await w.settle();
    expect(rpc.count('org.create'), 1);
    // The draft is cleared by a slow server too.
    await w.pump(const Duration(seconds: 2));
    await w.settle();
  });

  testWidgets('«Підсумок»: Ctrl+Enter pressed with the focus on «Назад» '
      'opens it on «Створити» too, not on the disabled «Назад»', (
    tester,
  ) async {
    final rpc = _server(_llcDraft('7', start: '2026-02-01'));
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    HarnessSettle.framesOnly();
    await w.backButton.focus();
    await w.keys.submit();
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    expect(w.createButton.hasFocus, isTrue);
    await w.keys.submit();
    expect(rpc.count('org.create'), 1);
  });

  testWidgets('«Дата початку обліку»: the month is typed as in a document '
      '(`10.2026`), F4 opens the choice of a month; the field is '
      '`field:start.date`', (tester) async {
    final rpc = _server(_llcDraft('6'), saveDelay: Duration.zero);
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 7 з 9: Дата початку обліку');
    expect(w.hasId('field:start.date'), isTrue);
    expect(w.startMonth.hasFocus, isTrue);
    // With nothing chosen, «Далі» says why.
    await w.keys.submit();
    expect(w.stepTitle, 'Крок 7 з 9: Дата початку обліку');
    expect(w.messages('setup-errors'), ['Вкажіть місяць початку обліку']);

    await w.startMonth.focus();
    await w.keys.typeText('10.2026');
    await w.startMonth.commit();
    expect(w.startMonth.text, '10.2026');
    expect(app.screen, showsTextContaining('01.10.2026', times: null));
    expect(app.screen, showsTextContaining('30.09.2026', times: null));
    // Enter went on to the flag of the lock date
    expect(w.field('start.setLockDate').hasFocus, isTrue);

    // F4: the choice of a month, as in «За місяць» of a document
    await w.pickStart(3);
    expect(w.startMonth.text, '03.2026');
    await w.keys.submit();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(
      (rpc.lastParams('setup.draft.set')['draft'] as JsonMap)['start'],
      containsPair('date', '2026-03-01'),
    );
  });

  testWidgets('the identifiers of the wizard: the rows of the balances are a '
      'table part, the balance and the summary are read by their addresses', (
    tester,
  ) async {
    final draft = _llcDraft('7', start: '2026-10-01')
      ..['balances'] = {
        'cash': [
          {'uid': '1', 'kind': 'CASH', 'amount': '45000.00'},
          {'uid': '2', 'kind': 'CASH', 'amount': '5000.00'},
        ],
        'equity': [
          {
            'uid': '3',
            'account': '401',
            'side': 'CREDIT',
            'amount': '50000.00',
          },
        ],
      };
    // The server's entries of the draft: one per row of the balances.
    final rpc = _server(draft, saveDelay: Duration.zero)
      ..onValue(
        'setup.preview',
        setupAnswer(
          entries: [
            ['301', '00', '45000.00'],
            ['301', '00', '5000.00'],
            ['00', '401', '50000.00'],
          ],
          dr: '50000.00',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.previewed();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(w.semanticsIds.where((id) => id.startsWith('table:')).toList(), [
      'table:cash',
      'table:cash/0/field:kind',
      'table:cash/0/field:amount',
      'table:cash/1/field:kind',
      'table:cash/1/field:amount',
    ]);
    expect(
      w.semanticsIds,
      containsAll([
        'page:/setup',
        'tab:setup-step-balances',
        'tab:setup-balances-cash',
        'field:$cashDeskLimitPath',
        'action:cash-remove-0',
        'action:cash-remove-1',
        'action:setup-add-cash',
        'action:back',
        'action:next',
      ]),
    );
    expect(w.rowField('cash', 1, 'amount').text, Fmt.amount('5000'));
    final total = Fmt.amount('50000.00');
    expect(w.balanceFigure('debit'), 'Дт 00: $total');
    expect(w.balanceFigure('credit'), 'Кт 00: $total');
    expect(w.balanceFigure('state'), 'збалансовано');

    await w.keys.submit();
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    expect(w.summaryValue('fullName'), 'Товариство «Рахунки»');
    expect(w.summaryValue('start'), 'Жовтень 2026');
    expect(w.summaryValue('vatPayer'), 'ні');
    // One entry per row of the balances.
    List<String> entry(int row) => [
      for (final c in ['dr', 'cr', 'amount']) w.entryCell(row, c),
    ];
    expect(w.entries.rowCount, 3);
    expect(entry(0), ['301', '00', Fmt.amount('45000.00')]);
    expect(entry(1), ['301', '00', Fmt.amount('5000.00')]);
    expect(entry(2), ['00', '401', total]);
    expect(
      w.semanticsIds,
      containsAll([
        'status:setup-summary',
        'status:setup-summary.legalForm',
        'status:setup-summary.code',
        'grid:setup-entries',
        'grid:setup-entries/0/amount',
        'action:create',
      ]),
    );
  });

  // A text field does not take Ins:
  // from the limit of the cash desk Ins adds a row to the open tab, as Ins
  // from a header field of a document does.
  testWidgets('Ins in the limit of the cash desk of «Залишки» adds a row to '
      'the open tab: a text field does not take Ins', (tester) async {
    final app = await pumpApp(
      tester,
      _server(_llcDraft('7', start: '2026-02-01'), saveDelay: Duration.zero),
      location: '/setup',
    );
    final w = _wizard(app);
    await w.input(cashDeskLimitPath).focus();
    await w.keys.press(LogicalKeyboardKey.insert);
    expect(w.rows('cash').rowCount, 1);
    // The new row starts the autosave of the draft.
    await tester.pump(const Duration(seconds: 5));
  });

  // Ctrl+Enter pressed on «Далі» opened the next step with the focus on a node
  // of the page, 18 Tabs from its first field.
  testWidgets('every move to another step puts the focus in the first field '
      'of the step: Ctrl+Enter on «Далі», Enter on it, a click, «Назад» '
      '(QA driver-ids §3.5)', (tester) async {
    final rpc = _server(_llcDraft('0'));
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    HarnessSettle.framesOnly();
    expect(w.kinds.focusedValue, 'llc');
    await w.keys.tab();
    expect(w.nextButton.hasFocus, isTrue);

    await w.keys.submit();
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    expect(w.input('requisites.fullName').hasFocus, isTrue);

    await w.nextButton.focus();
    await w.keys.enter();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    expect(w.field('tax.taxSystem').hasFocus, isTrue);

    await w.next();
    expect(w.stepTitle, 'Крок 4 з 9: ПДВ');
    expect(w.field('vat.vatPayer').hasFocus, isTrue);

    await w.backButton.focus();
    await w.keys.enter();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    expect(w.field('tax.taxSystem').hasFocus, isTrue);
    await w.pump(const Duration(milliseconds: 100));
    await w.settle();
  });

  // Otherwise after a rejected «Створити» the focus would be nowhere,
  // Ctrl+Enter would do nothing, and the steps would lose `tab:setup-step-*` in
  // the page until a reload.
  testWidgets('a refusal of org.create: the step of the error opens with '
      'the focus on the table it names, Ctrl+Enter acts again, the steps '
      'stay buttons with their identifiers (QA driver-ids §3.4)', (
    tester,
  ) async {
    const message =
        'Вкажіть основний вид діяльності (КВЕД): дохід від діяльності, не '
        'зазначеної в реєстрі платників єдиного податку, оподатковується за '
        'ставкою 15 % (п. 293.4 ПКУ)';
    final draft = _llcDraft('8', start: '2026-10-01')
      ..['tax'] = {'taxSystem': 'SINGLE_3', 'singleTaxRate': '5'};
    final rpc = _server(draft)
      ..onError(
        'org.create',
        const RpcException(
          code: RpcErrorCode.validation,
          message: message,
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'draft.organization.kved', 'message': message},
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    HarnessSettle.framesOnly();
    final steps = [
      for (final id in w.semanticsIds)
        if (id.startsWith('tab:setup-step-')) id,
    ];
    expect(steps, hasLength(8));
    expect(w.createButton.hasFocus, isTrue);

    await w.keys.submit();
    await w.pump(const Duration(milliseconds: 100));
    await w.settle();
    expect(rpc.count('org.create'), 1);
    expect(w.stepTitle, 'Крок 2 з 8: Реквізити');
    expect(w.messages('setup-server-errors'), ['Реквізити: $message']);
    // The table of activity types is shown and has the keyboard: Ins adds the
    // row the server asks for.
    expect(w.tables.grid.tableName, 'activities');
    expect(w.tables.grid.hasFocus, isTrue);
    // A step is a button all the time, even while an action runs: the web
    // engine drops the identifier of a node whose role comes back.
    for (final id in steps) {
      expect(w.semanticsIsButton(id), isTrue, reason: id);
    }

    // Ctrl+Enter acts again: «Далі» of «Реквізити» checks the step
    await w.keys.submit();
    await w.pump(const Duration(milliseconds: 100));
    await w.settle();
    expect(w.stepTitle, isNot('Крок 2 з 8: Реквізити'));
  });

  testWidgets('the steps stay buttons while «Далі» runs', (tester) async {
    final rpc = _server(_llcDraft('0'), saveDelay: const Duration(seconds: 2));
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    HarnessSettle.framesOnly();
    await w.keys.submit();
    // «Далі» still saves the draft
    expect(w.nextButton.isEnabled, isFalse);
    expect(w.semanticsIsButton('tab:setup-step-kind'), isTrue);
    expect(w.semanticsIsButton('tab:setup-step-summary'), isTrue);
    await w.pump(const Duration(seconds: 2));
    await w.settle();
  });
}
