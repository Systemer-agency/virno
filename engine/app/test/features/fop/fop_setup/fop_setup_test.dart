// Tests the `fop` part of the «Нова організація» wizard (`fop_setup.dart`): the
// single tax of `draft.modules.fop` and the tab «Дохід з початку року» of
// «Залишки»; without the module there is neither.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../setup/setup_wizard_page/setup_wizard_fixtures.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/fop/fop_module.dart';
import 'package:oblik/features/fop/fop_setup/fop_setup.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';

import 'fop_setup_harness.dart';

/// The setup parts of every module, as the program's wizard has them.
final parts = setupPartsOf(ActiveModules(clientModules));

/// Amounts are grouped with a no-break space.
String _sp(String? s) =>
    (s ?? '').replaceAll('\u00a0', ' ').replaceAll('\u202f', ' ');

/// A draft for a ФОП of the 3rd group at 5 % whose accounting starts on
/// [start], at the step «Залишки».
JsonMap _fopDraft(String start) => {
  'version': 2,
  'legalForm': 'fop',
  'step': '4',
  'requisites': {
    'fullName': 'Фізична особа — підприємець Вступна',
    'shortName': 'ФОП Вступна',
    'code': '3111111116',
    'address': 'м. Львів',
    'activities': [
      {
        'kved': 'k1',
        'kved\$': '74.10 Спеціалізована діяльність із дизайну',
        'main': true,
      },
    ],
  },
  'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': '5'},
  'start': {'date': start},
};

/// The accounts of «Залишки» by the server (`setup.balanceTables.get`).
final _tables = SetupBalanceTables.fromJson(setupBalanceTables());

/// The fake server with the type «Вступні дані єдиного податку»: its fields
/// give the texts of the tab.
FakeRpc _rpc() =>
    standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, fopOpeningMeta]);

/// Opens the wizard with [draft] on the tab «Дохід з початку року».
Future<(TestApp, SetupWizardPageHarness)> _openingTab(
  WidgetTester tester,
  JsonMap draft,
) async {
  final rpc = _rpc()
    ..onValue('setup.draft.get', {'draft': draft})
    ..onValue('setup.draft.set', {});
  final app = await pumpApp(tester, rpc, location: '/setup');
  final w = app.harness(SetupWizardPageHarness.kind);
  await w.step('balances').tap();
  await w.openFopOpeningTab();
  return (app, w);
}

/// All the field hints that the wizard shows.
String _hints(SetupWizardPageHarness w) =>
    [for (final f in w.fields) f.meta.hint ?? ''].join('\n');

void main() {
  testWidgets('ФОП 3 групи з 01.07: вкладка «Дохід з початку року» на '
      'кроці «Залишки» — дохід I–II кварталів і ЄП/ВЗ за останню декларацію '
      'ідуть в org.create', (tester) async {
    JsonMap fopDraft(String start) => {
      'version': 2,
      'legalForm': 'fop',
      'step': '4',
      'requisites': {
        'fullName': 'Фізична особа — підприємець Вступна',
        'shortName': 'ФОП Вступна',
        'code': '3111111116',
        'address': 'м. Львів',
        'activities': [
          {
            'kved': 'k1',
            'kved\$': '74.10 Спеціалізована діяльність із дизайну',
            'main': true,
          },
        ],
      },
      'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': '5'},
      'start': {'date': start},
    };
    final rpc = _rpc()
      ..onValue('setup.draft.get', {'draft': fopDraft('2026-07-01')})
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 5 з 6: Залишки');
    await w.openFopOpeningTab();
    expect(w.fopIncome(1), isShown);
    expect(
      w.input('fopOpening.q3.income'),
      isNotShown,
      reason: 'III — з 01.07',
    );
    await w.type('fopOpening.q1.income', '550000');
    await w.type('fopOpening.q2.income', '650000');
    await w.type('fopOpening.singleTax', '60000');
    await w.type('fopOpening.militaryLevy', '12000');
    // The name and the menu path of the document as the server has them.
    expect(
      app.screen,
      showsTextContaining(
        'проведе документ «Вступні дані єдиного податку»; змінити — '
        'Звітність → Вступні дані єдиного податку.',
      ),
    );
    await w.step('summary').tap();
    // The summary names the income of the year
    expect(
      w.summary.value('Дохід з початку року'),
      matches(
        RegExp(
          r'^1 квартал 550.000,00; 2 квартал 650.000,00; з декларації за '
          r'попередній період: ЄП 60.000,00, ВЗ 12.000,00 — документ '
          r'«Вступні дані єдиного податку»$',
        ),
      ),
    );
    expect(app.screen.hasTextContaining('Перевірте капітал'), isFalse);
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    final fop = asJsonMap(asJsonMap(draft['modules'])['fop']);
    expect(fop['opening'], {
      'quarters': [
        {'quarter': '1', 'income': '550000.00'},
        {'quarter': '2', 'income': '650000.00'},
      ],
      'singleTax': '60000.00',
      'militaryLevy': '12000.00',
    });
  });

  testWidgets('a ТОВ of the 3rd group reads its own declaration J0103509 '
      'and the double rate, not the income book of a ФОП', (tester) async {
    final (app, w) = await _openingTab(tester, {
      ...llcSetupDraft('6'),
      'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': 'WITHOUT_VAT'},
      'start': {'date': '2026-07-01', 'setLockDate': true},
    });
    expect(w.field('fopOpening.q1.income').label, 'Ставка групи');
    expect(w.field('fopOpening.q1.incomeExcess').label, 'Подвійна ставка');
    expect(w.field('fopOpening.singleTax').meta.hint, contains('J0103509'));
    expect(w.field('fopOpening.militaryLevy').meta.hint, contains('J0103509'));
    for (final ofFop in ['F0103309', 'книги обліку доходів', '15 %']) {
      expect(_hints(w), isNot(contains(ofFop)));
      expect(app.screen.hasTextContaining(ofFop), isFalse, reason: ofFop);
    }
  });

  testWidgets('a ФОП of the 3rd group reads F0103309 and the rate of 15 %', (
    tester,
  ) async {
    final (_, w) = await _openingTab(tester, _fopDraft('2026-07-01'));
    expect(w.field('fopOpening.q1.incomeExcess').label, 'Ставка 15 %');
    expect(w.field('fopOpening.singleTax').meta.hint, contains('F0103309'));
    expect(
      w.field('fopOpening.q1.income').meta.hint,
      contains('з книги обліку доходів'),
    );
    expect(_hints(w), isNot(contains('J0103509')));
  });

  testWidgets('a ФОП of the 2nd group enters the income within and '
      'over the limit, no tax of a quarterly declaration', (tester) async {
    final (_, w) = await _openingTab(tester, {
      ..._fopDraft('2026-07-01'),
      'tax': {'taxSystem': 'SINGLE_2'},
    });
    expect(w.field('fopOpening.q1.income').label, 'Дохід');
    expect(w.field('fopOpening.q1.incomeExcess').label, 'Понад ліміт');
    expect(w.field('fopOpening.singleTax').exists, isFalse);
    expect(w.field('fopOpening.militaryLevy').exists, isFalse);
  });

  group('the single tax', () {
    test('ФОП 3 групи з 01.08: дохід кварталів до початку обліку і податок '
        'останньої декларації — у draft.modules.fop.opening', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3')
        ..set('start.date', '2026-08-01')
        ..normalize();
      // Quarters I and II are over, and quarter III started on 01.07, so July
      // is also before the start of accounting.
      expect(fopOpeningQuarters(d), [1, 2, 3]);
      expect(asksFopOpening(d), isTrue);
      expect(fopOpeningRequest(d), isNull, reason: 'nothing entered');
      // A typed 0 is a value, so «no income in the 1st quarter» is sent.
      d.set('$fopOpeningPath.q1.income', '0');
      expect(asJsonList(fopOpeningRequest(d)?['quarters']), [
        {'quarter': '1', 'income': '0.00'},
      ]);
      d.set('$fopOpeningPath.q1.income', null);
      d
        ..set('$fopOpeningPath.q1.income', '550000.00')
        ..set('$fopOpeningPath.q2.income', '650000.00')
        ..set('$fopOpeningPath.q3.incomeExcess', '1000.00')
        ..set('$fopOpeningPath.singleTax', '60000.00')
        ..set('$fopOpeningPath.militaryLevy', '12000.00');
      final fop = asJsonMap(
        asJsonMap(setupRequest(tables: _tables, d)['modules'])['fop'],
      );
      expect(fop['opening'], {
        'quarters': [
          {'quarter': '1', 'income': '550000.00'},
          {'quarter': '2', 'income': '650000.00'},
          {'quarter': '3', 'incomeExcess': '1000.00'},
        ],
        'singleTax': '60000.00',
        'militaryLevy': '12000.00',
      });
      // A server error is shown on the balances step.
      expect(
        setupStepOfPath('draft.modules.fop.opening.quarters[0].income', d),
        SetupStep.balances,
      );
      // With a start on 01.07 only quarters I and II are asked for; with 01.01
      // nothing is asked.
      d.set('start.date', '2026-07-01');
      expect(fopOpeningQuarters(d), [1, 2]);
      d.set('start.date', '2026-01-01');
      expect(asksFopOpening(d), isFalse);
      expect(
        asJsonMap(
          asJsonMap(setupRequest(tables: _tables, d)['modules'])['fop'],
        )['opening'],
        isNull,
      );
    });

    test('«Дата державної реєстрації» goes as '
        'draft.modules.fop.registrationDate on the single tax only; an error '
        'of it is shown on the field of the step «Система оподаткування»', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3')
        ..set('start.date', '2026-03-01')
        ..normalize();
      JsonMap? fop() =>
          asJsonMap(
                setupRequest(tables: _tables, d)['modules'] ??
                    const <String, Object?>{},
              )['fop']
              as JsonMap?;
      expect(fop()!.containsKey('registrationDate'), isFalse);
      d.set(registrationDatePath, '2026-03-16');
      expect(fop()!['registrationDate'], '2026-03-16');
      expect(setupFieldOfPath('draft.modules.fop.registrationDate', d), (
        step: SetupStep.tax,
        field: registrationDatePath,
      ));
      // Not on the single tax: no status of the single tax, no date.
      d.set('tax.taxSystem', 'GENERAL');
      expect(d.registrationDate, isNull);
    });

    // The difference of the balances of a ФОП is own funds of the ФОП (Кт 401)
    // in the same «Введення залишків»: this is the server's line of
    // `setup.preview`.
    test('ФОП: no warning about the capital 40, 44 of a company; the income of the year before the start', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3')
        ..set('start.date', '2026-07-01')
        ..normalize();
      d.setRows('balances.cash', [
        {'uid': 'c1', 'kind': 'CASH', 'amount': '5000.00'},
      ]);
      d.setRows('balances.taxes', [
        {'uid': 't1', 'tax': 'single_tax_fop', 'amount': '1200.00'},
      ]);
      expect(
        checkStep(
          SetupStep.summary,
          d,
        ).warnings.where((w) => w.contains('Перевірте капітал')),
        isEmpty,
      );
      // With nothing entered on «Дохід з початку року», the summary says so.
      expect(fopOpeningSummary(d), startsWith('не введено: ліміт доходу'));
      // A typed 0 goes to the document as typed, so the summary shows it, not
      // «не введено».
      d.set('$fopOpeningPath.q1.income', '0');
      expect(
        _sp(fopOpeningSummary(d)),
        '1 квартал 0,00 — документ «Вступні дані єдиного податку»',
      );
      d
        ..set('$fopOpeningPath.q1.income', '1800000.00')
        ..set('$fopOpeningPath.q2.income', '2400000.00')
        ..set('$fopOpeningPath.q2.incomeExcess', '1000.00')
        ..set('$fopOpeningPath.singleTax', '210000.00')
        ..set('$fopOpeningPath.militaryLevy', '42000.00');
      expect(
        _sp(fopOpeningSummary(d)),
        '1 квартал 1 800 000,00; 2 квартал 2 400 000,00 (за підвищеною '
        'ставкою 1 000,00); з декларації за попередній період: ЄП '
        '210 000,00, ВЗ 42 000,00 — документ «Вступні дані єдиного '
        'податку»',
      );
    });
  });

  testWidgets('without the module `fop`: no tab «Дохід з початку року», no '
      'part of the single tax in org.create', (tester) async {
    final rpc = _rpc()
      ..onValue('setup.draft.get', {'draft': _fopDraft('2026-07-01')})
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/setup',
      modules: [
        for (final m in clientModules)
          if (!identical(m, fopModule)) m,
      ],
    );
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 5 з 6: Залишки');
    expect(w.balanceTabs.labels, isNot(contains(fopOpeningTab.label)));
    await w.step('summary').tap();
    expect(w.summary.ids, isNot(contains('fopOpening')));
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(draft.containsKey('modules'), isFalse);
  });
}
