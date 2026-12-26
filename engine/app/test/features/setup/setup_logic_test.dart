import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/currency.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';
import 'package:oblik/features/setup/setup_tax_options.dart';
import 'package:oblik/features/vat/vat_setup/vat_setup.dart';
import 'package:oblik/modules.dart';

import '../../support/fixtures.dart';

/// The setup parts of every module, as the program's wizard has them.
final parts = setupPartsOf(ActiveModules(clientModules));

/// The `organization` card of the metadata: its fields give the details their
/// wording for the draft's kind.
final _organization = CatalogTypeMeta.fromJson(catalogTypes.first);

/// A draft: ТОВ, general system, VAT payer, start
/// 01.01.2026, balances on 31.12.2025.
SetupDraft p3({String retained = '70000.00'}) {
  final d = SetupDraft(parts)
    ..set('legalForm', 'llc')
    ..set('vat.vatPayer', true)
    ..set('start.date', '2026-01-01')
    ..setRows('requisites.bankAccounts', [
      {
        'uid': 'b1',
        'iban': 'UA17 3000 0100 0002 6007 0000 0000 1',
        'kind': 'CURRENT',
      },
    ])
    ..setRows('balances.cash', [
      {'uid': '1', 'kind': 'CASH', 'amount': '5000.00'},
      {'uid': '2', 'kind': 'BANK', 'account': 'b1', 'amount': '120000.00'},
    ])
    ..setRows('balances.customers', [
      {'uid': '3', 'counterparty': 'ТОВ «Альфа»', 'debt': '30000.00'},
      {
        'uid': '4',
        'counterparty': 'ТОВ «Гамма»',
        'advance': '12000.00',
        'advanceVat': '2000.00',
      },
    ])
    ..setRows('balances.suppliers', [
      {'uid': '5', 'counterparty': 'ТОВ «Бета»', 'debt': '25000.00'},
    ])
    ..setRows('balances.stock', [
      {
        'uid': '6',
        'account': '281',
        'item': 'Цукор білий',
        'unit': 'kg',
        'qty': '1000.000',
        'amount': '50000.00',
      },
    ])
    ..setRows('balances.equity', [
      {'uid': '7', 'account': '401', 'side': 'CREDIT', 'amount': '100000.00'},
      {'uid': '8', 'account': '441', 'side': 'CREDIT', 'amount': retained},
    ]);
  return d;
}

/// The rows of table [tab] in the `org.create` request.
List<Object?> _sent(SetupDraft d, String tab) =>
    ((setupRequest(tables: _tables, d)['balances']! as Map)[tab] as List?) ??
    const [];

/// The accounts of «Залишки» by the server (`setup.balanceTables.get`).
final _tables = SetupBalanceTables.fromJson(setupBalanceTables());

void main() {
  // The code of the national currency the server names (`meta.model`
  // `nationalCurrency`), installed as reading the model installs it.
  setUpAll(() => installNationalCurrency('UAH'));

  group('П3: opening balances', () {
    // The client keeps no copy of the «Введення залишків» entries:
    // `setup.preview` shows the server's. What the client owes the server is
    // the rows as entered: a typed 0 is a value, and an empty field is not
    // entered. If a typed 0 of «ПДВ з авансу (643)» were not sent, the server
    // would post Дт 643 Кт 00 3 000,00.
    test('a typed 0 goes as typed, an empty field does not go', () {
      final d = p3()
        ..setRows('balances.customers', [
          {
            'uid': '3',
            'counterparty': 'Петренко Олена Іванівна',
            'advance': '18000.00',
            'advanceVat': '0',
          },
          {'uid': '4', 'counterparty': 'ТОВ «Фінтех»', 'advance': '72000.00'},
          {
            'uid': '5',
            'counterparty': 'ТОВ «Альфа»',
            'debt': '0',
            'advance': '',
          },
        ]);
      expect(_sent(d, 'customers'), [
        {
          'counterparty': {'name': 'Петренко Олена Іванівна'},
          'advance': '18000.00',
          'advanceVat': '0.00',
        },
        {
          'counterparty': {'name': 'ТОВ «Фінтех»'},
          'advance': '72000.00',
        },
        {
          'counterparty': {'name': 'ТОВ «Альфа»'},
          'debt': '0.00',
        },
      ]);
      // Text that is not a number is sent as typed, and the server names the
      // field.
      d.rows('balances.customers').first['advanceVat'] = 'нуль';
      expect((_sent(d, 'customers').first! as Map)['advanceVat'], 'нуль');
    });

    test('«ПДВ» of a row (з ПДВ / звільнено / без ПДВ) goes to the '
        'server, which takes the VAT not entered by it', () {
      final d = p3()
        ..setRows('balances.customers', [
          {
            'uid': '3',
            'counterparty': 'Петренко Олена Іванівна',
            'advance': '18000.00',
            'vatRegime': 'EXEMPT',
          },
        ]);
      expect(_sent(d, 'customers'), [
        {
          'counterparty': {'name': 'Петренко Олена Іванівна'},
          'advance': '18000.00',
          'vatRegime': 'EXEMPT',
        },
      ]);
    });

    test('the rows of «Запаси» send no account of their own — the '
        'kind of the item and the warehouse by its name', () {
      final d = p3()
        ..setRows('balances.stock', [
          {
            'uid': '6',
            'item': 'Кромка ПВХ',
            'kind': 'MATERIAL',
            'warehouse': 'Склад сировини',
            'unit': 'pcs',
            'qty': '5000',
            'amount': '32500',
          },
          {'uid': '7', 'item': 'Цукор', 'unit': 'kg', 'qty': '1'},
        ]);
      expect(_sent(d, 'stock'), [
        {
          'item': {'name': 'Кромка ПВХ', 'unit': 'pcs', 'kind': 'MATERIAL'},
          'qty': '5000.000',
          'amount': '32500.00',
          'warehouse': 'Склад сировини',
        },
        {
          'item': {'name': 'Цукор', 'unit': 'kg'},
          'qty': '1.000',
        },
      ]);
    });

    test('a draft of version 2 keeps only the VAT typed by hand', () {
      final d = SetupDraft(parts, {
        ...p3().toJson(),
        'version': 2,
        'balances': {
          'customers': [
            // What the wizard of version 2 put itself.
            {
              'uid': '3',
              'counterparty': 'ТОВ «Гамма»',
              'advance': '12000.00',
              'advanceVat': '2000.00',
            },
            // typed over: kept
            {
              'uid': '4',
              'counterparty': 'Петренко Олена Іванівна',
              'advance': '18000.00',
              'advanceVat': '0.00',
              'advanceVatManual': true,
            },
          ],
          'suppliers': [
            // In an older draft, a credit typed by hand set the mark, and it is
            // kept.
            {
              'uid': '5',
              'counterparty': 'ТОВ «Олійний Край»',
              'advance': '6000.00',
              'vatRegistered': true,
              'advanceVat': '1000.00',
            },
          ],
        },
      });
      expect(d.rows('balances.customers').map((r) => r['advanceVat']), [
        null,
        '0.00',
      ]);
      expect(
        [
          ...d.rows('balances.customers'),
          ...d.rows('balances.suppliers'),
        ].where((r) => r.containsKey('advanceVatManual')),
        isEmpty,
      );
      expect(d.rows('balances.suppliers').single['advanceVat'], '1000.00');
      expect(d.toJson()['version'], setupDraftVersion);
      // A typed amount survives a re-read.
      final again = SetupDraft(parts, d.toJson());
      expect(again.rows('balances.customers')[1]['advanceVat'], '0.00');
    });

    test('rows of the balances with an amount are seen on any tab', () {
      expect(hasBalanceRows(p3()), isTrue);
      expect(hasBalanceRows(SetupDraft(parts)), isFalse);
      final reserve = SetupDraft(parts)
        ..setRows('balances.equity', [
          {'uid': '1', 'account': '471', 'side': 'CREDIT'},
        ]);
      expect(hasBalanceRows(reserve), isFalse);
    });

    // «у т. ч. ЄСВ» of 471 is sent as typed (0 too), and a blank stays blank:
    // the server asks for it and splits 471 into pay and ЄСВ; the client
    // computes no part of it. The rows of «Інші залишки» keep their order in
    // the request, and an error on `draft.balances.accounts[i]` belongs to the
    // field of its row.
    test('471: «у т. ч. ЄСВ» goes as typed, blank is not 0; an error of '
        'accounts[i] is the field of its row of «Податки» / «Капітал і '
        'інше»', () {
      final d = SetupDraft(parts)
        ..setRows('balances.taxes', [
          {'uid': 't', 'tax': 'pdfo', 'side': 'DEBT', 'amount': '1800.00'},
          {'uid': 'n', 'tax': 'pdfo', 'side': 'DEBT'},
        ])
        ..setRows('balances.equity', [
          {'uid': 'c', 'account': '401', 'side': 'CREDIT', 'amount': '5000'},
          {'uid': 'r', 'account': '471', 'side': 'CREDIT', 'amount': '24400'},
          {'uid': 'z', 'account': '471', 'side': 'CREDIT', 'amount': '600'},
        ]);
      d.rows('balances.equity')[2]['esv'] = '0';
      List<Object?> accounts() => asJsonList(
        asJsonMap(setupRequest(tables: _tables, d)['balances'])['accounts'],
      );
      final rows = accounts();
      expect(rows, hasLength(4));
      expect(asJsonMap(rows[1]), {'account': '401', 'cr': '5000.00'});
      // A blank is not sent: the server rejects the field, and the wizard does
      // not guess the part for the accountant.
      expect(asJsonMap(rows[2]), {'account': '471', 'cr': '24400.00'});
      expect(asJsonMap(rows[3]), {
        'account': '471',
        'cr': '600.00',
        'esv': '0.00',
      });
      d.rows('balances.equity')[1]['esv'] = '4400';
      expect(asJsonMap(accounts()[2])['esv'], '4400.00');
      // The row without an amount is not sent: accounts[2] is the row «r».
      expect(setupFieldOfPath('draft.balances.accounts[2].esv', d), (
        step: SetupStep.balances,
        field: 'balances.equity.r.esv',
      ));
      expect(setupFieldOfPath('draft.balances.accounts[1].cr', d), (
        step: SetupStep.balances,
        field: 'balances.equity.c.amount',
      ));
      expect(setupFieldOfPath('draft.balances.accounts[0].sub1', d), (
        step: SetupStep.balances,
        field: 'balances.taxes.t.tax',
      ));
    });

    // «Обороти до початку обліку» from the wizard: for an organization that
    // starts after 1 January, the turnovers of classes 7–9 from 1 January go to
    // `balances.preStart` of org.create, and a row's error leads to its cell.
    test('the turnovers from 1 January — asked after January, '
        'sent as entered, an error leads to the cell', () {
      final october = SetupDraft(parts)
        ..set('start.date', '2026-10-01')
        ..setRows('balances.preStart', [
          {
            'uid': '1',
            'account': '703',
            'side': 'CREDIT',
            'amount': '600000.00',
          },
          {
            'uid': '2',
            'account': '903',
            'side': 'DEBIT',
            'amount': '450000.00',
          },
          // A row without an amount is not entered.
          {'uid': '3', 'account': '92', 'side': 'DEBIT'},
        ]);
      expect(asksPreStart(october), isTrue);
      expect(asksPreStart(p3()), isFalse);
      final fop = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('start.date', '2026-10-01');
      expect(asksPreStart(fop), isFalse);
      expect(_sent(october, 'preStart'), [
        {'account': '703', 'cr': '600000.00'},
        {'account': '903', 'dr': '450000.00'},
      ]);
      // The turnovers are no balances of the accounts: the BAS tab does not
      // warn that they would be doubled.
      expect(hasBalanceRows(october), isFalse);
      // A start on 1 January sends none.
      final january = p3()
        ..setRows('balances.preStart', [
          {'uid': '9', 'account': '703', 'side': 'CREDIT', 'amount': '1.00'},
        ]);
      expect(
        (setupRequest(tables: _tables, january)['balances']! as Map)
            .containsKey('preStart'),
        isFalse,
      );
      expect(setupFieldOfPath('draft.balances.preStart[1].account', october), (
        step: SetupStep.balances,
        field: 'balances.preStart.2.account',
      ));
      expect(
        setupStepOfPath('draft.balances.preStart', october),
        SetupStep.balances,
      );
    });

    test('balances date is the last day of the previous month', () {
      expect(p3().balancesDate, '2025-12-31');
      expect(checkStep(SetupStep.start, p3()).ok, isTrue);
    });

    // The subaccount follows the counterparty, as the server posts it
    // (`engine::settlements::foreign_party`): a nonresident is on 362 / 632
    // even with a debt in hryvnias, and the server makes a counterparty from
    // another country a nonresident.
    test('the country of a party goes to the server, which makes a '
        'nonresident of it (362 / 632)', () {
      SetupDraft draft(String table, JsonMap row) =>
          SetupDraft(parts)..setRows('balances.$table', [
            {'uid': '1', 'counterparty': 'Northwind Apps LLC', ...row},
          ]);
      // The server gets the country so that it can make the counterparty a
      // nonresident.
      final customers = asJsonList(
        asJsonMap(
          setupRequest(
            tables: _tables,
            draft('customers', {'country': 'us', 'debt': '1000.00'}),
          )['balances'],
        )['customers'],
      );
      expect(asJsonMap(asJsonMap(customers.single)['counterparty']), {
        'name': 'Northwind Apps LLC',
        'country': 'US',
      });
    });

    // The mark is sent with every advance, and the server computes the credit;
    // a typed amount is sent (0 too). 6 000,00 × 20/120 = 1 000,00, Дт 00 Кт
    // 644.
    test('the mark «Вхідну ПН зареєстровано» goes to org.create, the '
        'amount only when typed', () {
      final d = p3()
        ..setRows('balances.suppliers', [
          {
            'uid': '5',
            'counterparty': 'ТОВ «Олійний Край»',
            'advance': '6000.00',
            'vatRegistered': true,
          },
          {'uid': '9', 'counterparty': 'ТОВ «Агроцукор»', 'advance': '600.00'},
          {'uid': '10', 'counterparty': 'ТОВ «Бета»', 'debt': '25000.00'},
        ]);
      List<Object?> suppliers() =>
          (setupRequest(tables: _tables, d)['balances']! as Map)['suppliers']!
              as List;
      expect(suppliers(), [
        {
          'counterparty': {'name': 'ТОВ «Олійний Край»'},
          'advance': '6000.00',
          'vatRegistered': true,
        },
        {
          'counterparty': {'name': 'ТОВ «Агроцукор»'},
          'advance': '600.00',
          'vatRegistered': false,
        },
        {
          'counterparty': {'name': 'ТОВ «Бета»'},
          'debt': '25000.00',
        },
      ]);
      // A typed amount (a partial invoice) is sent, and the server warns if it
      // differs.
      d.rows('balances.suppliers').first['advanceVat'] = '900.00';
      expect((suppliers().first! as Map)['advanceVat'], '900.00');
      // An organization that does not pay VAT has no credit, so no mark is
      // sent.
      d.set('vat.vatPayer', false);
      expect((suppliers().first! as Map).containsKey('vatRegistered'), isFalse);
    });

    // Without ІПН and «Платник ПДВ» in the wizard, all the counterparties of
    // the balances would be VAT non-payers; the server keeps both in the card
    // it creates (`counterparty.ipn`, `counterparty.vatPayer`).
    test('ІПН and «Платник ПДВ» of a party go into its new card', () {
      final d = p3()
        ..setRows('balances.suppliers', [
          {
            'uid': '5',
            'counterparty': 'ТОВ «Агроцукор»',
            'edrpou': '42000008',
            'ipn': ' 420000080001 ',
            'vatPayer': true,
            'debt': '24000.00',
          },
        ])
        ..setRows('balances.customers', [
          {
            'uid': '3',
            'counterparty': 'ФОП Іваненко',
            'ipn': '',
            'vatPayer': false,
            'debt': '1000.00',
          },
        ]);
      final b = setupRequest(tables: _tables, d)['balances']! as Map;
      expect(((b['suppliers']! as List).single as Map)['counterparty'], {
        'name': 'ТОВ «Агроцукор»',
        'edrpou': '42000008',
        'ipn': '420000080001',
        'vatPayer': true,
      });
      expect(((b['customers']! as List).single as Map)['counterparty'], {
        'name': 'ФОП Іваненко',
      });
      // The server's error of the card is shown under the row field.
      expect(
        setupFieldOfPath('draft.balances.suppliers[0].counterparty.ipn', d),
        (step: SetupStep.balances, field: 'balances.suppliers.5.ipn'),
      );
      expect(
        setupFieldOfPath('draft.balances.suppliers[0].counterparty.name', d),
        (step: SetupStep.balances, field: 'balances.suppliers.5.counterparty'),
      );
    });
  });

  test('the card gets the director, the accountant and the headcount '
      '(it-diia2-17)', () {
    final d = p3()
      ..set('requisites.directorName', 'Тарас КОВАЛЕНКО')
      ..set('requisites.accountantName', 'Ірина ГОЛОВБУХ')
      ..set('policy.categoryEmployees', '9');
    final org = setupRequest(tables: _tables, d)['organization']! as Map;
    expect(org['director'], 'Тарас КОВАЛЕНКО');
    expect(org['accountant'], 'Ірина ГОЛОВБУХ');
    expect(org['employees'], 9);
  });

  // Without the limit, every closing warns «ліміт каси не встановлено» on each
  // day.
  test('the limit of the cash desk goes to «Основна каса»; a ФОП has none', () {
    final d = p3();
    expect(setupRequest(tables: _tables, d).containsKey('cashDesk'), isFalse);
    d.set(cashDeskLimitPath, '20000');
    expect(setupRequest(tables: _tables, d)['cashDesk'], {'limit': '20000.00'});
    d.set('legalForm', 'fop');
    expect(setupRequest(tables: _tables, d).containsKey('cashDesk'), isFalse);
    expect(setupFieldOfPath('draft.cashDesk.limit', d), (
      step: SetupStep.balances,
      field: cashDeskLimitPath,
    ));
  });

  test('the draft as the org.create draft of the engine', () {
    final d = p3()
      ..set('requisites.shortName', 'ТОВ «Моя тестова»')
      ..set('requisites.code', '34554325')
      ..set('vat.ipn', '345543226543')
      ..set('vat.registrationDate', '2020-01-01')
      ..set('start.setLockDate', true);
    final r = setupRequest(tables: _tables, d);
    expect(r['kind'], 'LEGAL');
    expect(r['accountingStartDate'], '2026-01-01');
    expect(r['lockOpening'], isTrue);
    final org = r['organization']! as Map;
    expect(org['name'], 'ТОВ «Моя тестова»');
    expect(org['edrpou'], '34554325');
    expect(org['vatPayer'], isTrue);
    expect(org['ipn'], '345543226543');
    // The table of bank accounts; the money row refers to its row 0.
    expect(r['bankAccounts'], [
      {'iban': 'UA173000010000026007000000001', 'kind': 'CURRENT'},
    ]);
    final b = r['balances']! as Map;
    expect(b['cash'], [
      {'kind': 'CASH', 'amount': '5000.00'},
      {'kind': 'BANK', 'bankAccount': 0, 'amount': '120000.00'},
    ]);
    expect(b['customers'], [
      {
        'counterparty': {'name': 'ТОВ «Альфа»'},
        'debt': '30000.00',
      },
      {
        'counterparty': {'name': 'ТОВ «Гамма»'},
        'advance': '12000.00',
        'advanceVat': '2000.00',
      },
    ]);
    expect(b['suppliers'], [
      {
        'counterparty': {'name': 'ТОВ «Бета»'},
        'debt': '25000.00',
      },
    ]);
    expect(b['stock'], [
      {
        'item': {'name': 'Цукор білий', 'unit': 'kg'},
        'qty': '1000.000',
        'amount': '50000.00',
        'account': '281',
      },
    ]);
    expect(b['accounts'], [
      {'account': '401', 'cr': '100000.00'},
      {'account': '441', 'cr': '70000.00'},
    ]);
    // A profit tax period that was not chosen is not sent: the server takes the
    // typical value of its option (`setup.profileDefault.get`).
    expect(
      ((r['policy']! as Map)['closing']! as Map).containsKey('profitTaxPeriod'),
      isFalse,
    );
    expect((r['modules']! as Map)['vat'], {'registrationDate': '2020-01-01'});
  });

  group('steps and checks', () {
    test('ФОП skips the accounting policy and the chart of accounts', () {
      final fop = SetupDraft(parts)..set('legalForm', 'fop');
      expect(setupStepsOf(fop), isNot(contains(SetupStep.policy)));
      expect(setupStepsOf(fop), isNot(contains(SetupStep.chart)));
      expect(setupStepsOf(SetupDraft(parts)), hasLength(9));
    });

    test('requisites: required fields, warnings for check digits', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'llc')
        ..organizationType = _organization;
      final empty = checkStep(SetupStep.requisites, d);
      // The card labels for a legal entity.
      expect(empty.errors, contains('Код ЄДРПОУ має містити 8 цифр'));
      expect(empty.errors, contains('Не заповнено поле «Місцезнаходження»'));
      d
        ..set('requisites.fullName', 'Товариство «Моя тестова»')
        ..set('requisites.shortName', 'ТОВ «Моя тестова»')
        ..set('requisites.code', '34554321')
        ..set('requisites.address', 'м. Київ')
        ..set('requisites.directorName', 'Олена ТЕСТОВА')
        ..set('requisites.accountantName', 'Ірина ПРИКЛАДНА');
      final r = checkStep(SetupStep.requisites, d);
      expect(r.ok, isTrue);
      expect(r.warnings, [
        'Код ЄДРПОУ: Контрольний розряд не збігається — перевірте код',
      ]);
      // A wrong IBAN is not a warning: the single IBAN policy applies.
      d.setRows('requisites.bankAccounts', [
        {'uid': 'b1', 'iban': 'UA183000010000026007000000001'},
      ]);
      expect(checkStep(SetupStep.requisites, d).errors, [
        'Банківські рахунки, рядок 1: IBAN «UA18 3000 0100 0002 6007 0000 0000 '
            '1»: контрольна сума не збігається (ISO 13616, mod 97) — перевірте '
            'цифри',
      ]);
      d.setRows('requisites.bankAccounts', const []);
      // Two kinds of activity, none main.
      d.setRows('requisites.activities', [
        {'kved': 'k1', 'kved\$': '46.37 Оптова торгівля кавою'},
        {'kved': 'k2', 'kved\$': '62.01 Комп\'ютерне програмування'},
      ]);
      expect(checkStep(SetupStep.requisites, d).errors, [
        'Види діяльності: позначте основний вид діяльності',
      ]);
    });

    test('ФОП: РНОКПП, no director required', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('requisites.fullName', 'Фізична особа — підприємець Тестова')
        ..set('requisites.shortName', 'ФОП Тестова')
        ..set('requisites.code', '3000000008')
        ..set('requisites.address', 'м. Львів');
      expect(checkStep(SetupStep.requisites, d).errors, isEmpty);
      expect(checkStep(SetupStep.requisites, d).warnings, isEmpty);
    });

    test('Дія Сіті: the status record in the draft, the date required '
        '(scenario engine-core/org-setup-diia-city)', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'llc')
        ..set('tax.diiaCityResident', true);
      // The server offers the flag on the system (`setup.taxOption.list`).
      d.taxOptions = SetupTaxOptions.fromJson(
        OrgKind.legal,
        setupTaxOptions(false),
      );
      expect(checkStep(SetupStep.tax, d).errors, [
        'Вкажіть дату внесення до реєстру резидентів Дія Сіті',
      ]);
      expect(setupRequest(tables: _tables, d)['diiaCity'], {
        'resident': true,
        'statusDate': null,
        'profitRegime': 'GENERAL',
        'qualifiedIncomeOk': true,
        'startup': false,
        'defenceCity': false,
      });
      d
        ..set('tax.diiaCityStatusDate', '2025-03-14')
        ..set('tax.diiaCityProfitRegime', 'SPECIAL');
      expect(checkStep(SetupStep.tax, d).errors, isEmpty);
      expect(setupRequest(tables: _tables, d)['diiaCity'], {
        'resident': true,
        'statusDate': '2025-03-14',
        'profitRegime': 'SPECIAL',
        'qualifiedIncomeOk': true,
        'startup': false,
        'defenceCity': false,
      });
      // The flags that determine the payroll tax rates.
      d
        ..set('tax.diiaCityStartup', true)
        ..set('tax.diiaCityDefenceCity', true);
      expect(
        setupRequest(tables: _tables, d)['diiaCity'],
        allOf(containsPair('startup', true), containsPair('defenceCity', true)),
      );
      expect(
        setupRequest(tables: _tables, d)['organization'],
        containsPair('taxSystem', 'GENERAL'),
      );
      // A ТОВ on the single tax may be a resident (the server offers the flag,
      // and the draft check warns); a ФОП cannot be one (ст. 5 Закону
      // № 1667-IX): the switch stays in the draft but is not sent.
      d.set('tax.taxSystem', 'SINGLE_3');
      expect(diiaCityResident(d), isTrue);
      expect(setupRequest(tables: _tables, d).containsKey('diiaCity'), isTrue);
      d
        ..set('tax.taxSystem', 'GENERAL')
        ..set('legalForm', 'fop');
      expect(setupRequest(tables: _tables, d).containsKey('diiaCity'), isFalse);
      expect(
        setupStepOfPath('draft.diiaCity.statusDate', SetupDraft(parts)),
        SetupStep.tax,
      );
    });

    test('normalize fills the КОПФГ of the legal form', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'llc')
        ..normalize();
      expect(d.str('requisites.kopfg'), '240');
      d
        ..set('legalForm', 'fop')
        ..normalize();
      expect(d.str('requisites.kopfg'), isEmpty);
      expect(d.toJson()['kind'], OrgKind.fop.wire);
    });

    // The modules follow the law, not the kind of person: the client has no
    // rule by kind for any flag.
    test('a ФОП keeps «Є виробництво» and «Є основні засоби»: normalize does '
        'not switch them off', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3')
        ..set('profile.hasProduction', true)
        ..set('profile.hasFixedAssets', true);
      d.defaults = _defaultsOf(d);
      d.normalize();
      expect(d.flag('profile.hasProduction'), isTrue);
      expect(d.flag('profile.hasFixedAssets'), isTrue);
      expect(d.asksFlag('hasProduction'), isTrue);
      expect(d.asksFlag('hasFixedAssets'), isTrue);
    });

    test('a main КВЕД of manufacturing proposes «Є виробництво» to a ФОП too '
        '(fop3_production: 10.71)', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3')
        ..setRows('requisites.activities', [
          {'kved': 'k1', 'kved\$': '10.71 Виробництво хліба', 'main': true},
        ])
        ..normalize();
      expect(d.flag('profile.hasProduction'), isTrue);
    });

    test('the flags the server says switch nothing on are not asked and keep '
        'no «так»: a ФОП of the 1st group has no «Є наймані працівники» '
        '(пп. 1 п. 291.4 ПКУ)', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_1')
        ..set('profile.hasEmployees', true)
        ..set('profile.hasFixedAssets', true);
      // Nothing is known yet, so every flag is asked and none is touched.
      expect(d.asksFlag('hasEmployees'), isTrue);
      expect(d.fitProfileFlags(), isFalse);
      d.defaults = _defaultsOf(d);
      expect(d.asksFlag('hasEmployees'), isFalse);
      expect(d.asksFlag('hasFixedAssets'), isTrue);
      d.normalize();
      expect(d.flag('profile.hasEmployees'), isFalse);
      expect(d.flag('profile.hasFixedAssets'), isTrue);
    });

    test('a main КВЕД of manufacturing (section C) proposes «Є виробництво» '
        'once; the answer of the accountant stays', () {
      final d = SetupDraft(parts)..normalize();
      expect(d.flag('profile.hasProduction'), isFalse);
      d
        ..setRows('requisites.activities', [
          {
            'kved': 'k1',
            'kved\$': '31.09 Виробництво інших меблів',
            'main': true,
          },
        ])
        ..normalize();
      expect(d.flag('profile.hasProduction'), isTrue);
      // Switched off by the accountant: another change keeps it off.
      d
        ..set('profile.hasProduction', false)
        ..normalize();
      expect(d.flag('profile.hasProduction'), isFalse);
      // A draft loaded with the same КВЕД also keeps the answer.
      final loaded = SetupDraft(parts, d.toJson())..normalize();
      expect(loaded.flag('profile.hasProduction'), isFalse);
      // Trade (46.37) does not turn it on.
      final trade = SetupDraft(parts)
        ..setRows('requisites.activities', [
          {'kved': 'k2', 'kved\$': '46.37 Оптова торгівля кавою', 'main': true},
        ])
        ..normalize();
      expect(trade.flag('profile.hasProduction'), isFalse);
      expect(isManufacturingKved('10.71'), isTrue);
      expect(isManufacturingKved('33.12'), isTrue);
      expect(isManufacturingKved('35.11'), isFalse);
    });

    test('subaccounts start with the parent code', () {
      final d = SetupDraft(parts)
        ..setRows('subaccounts', [
          {'parent': '311', 'code': '3111', 'name': 'Рахунок у банку А'},
          {'parent': '311', 'code': '3121', 'name': 'Помилка'},
        ]);
      expect(checkStep(SetupStep.chart, d).errors, [
        'Субрахунок 3121 має починатися з коду рахунку вищого рівня',
      ]);
    });
  });

  group('enterprise category (Закон 996-XIV ст. 2)', () {
    Decimal e(int v) => Decimal.fromInt(v);

    test('two of three criteria', () {
      expect(
        enterpriseCategory(
          assetsEur: e(300000),
          revenueEur: e(900000),
          employees: 5,
        ),
        StatementsCategory.micro,
      );
      expect(
        enterpriseCategory(
          assetsEur: e(3000000),
          revenueEur: e(900000),
          employees: 60,
        ),
        StatementsCategory.small,
      );
      expect(
        enterpriseCategory(
          assetsEur: e(30000000),
          revenueEur: e(50000000),
          employees: 100,
        ),
        StatementsCategory.large,
      );
      expect(
        enterpriseCategory(
          assetsEur: e(10000000),
          revenueEur: e(30000000),
          employees: 300,
        ),
        StatementsCategory.medium,
      );
      expect(
        enterpriseCategory(assetsEur: null, revenueEur: e(1), employees: 1),
        isNull,
      );
      expect(
        frameworkForCategory(StatementsCategory.medium),
        ReportingFramework.full,
      );
      expect(
        frameworkForCategory(StatementsCategory.micro),
        ReportingFramework.micro,
      );
    });
  });

  group('reporting requisites and server errors', () {
    test('error paths of org.create lead to the wizard steps', () {
      expect(
        setupStepOfPath('draft.organization.edrpou', SetupDraft(parts)),
        SetupStep.requisites,
      );
      expect(
        setupStepOfPath('draft.organization.ipn', SetupDraft(parts)),
        vatSetupStep,
      );
      expect(
        setupStepOfPath('draft.organization.taxSystem', SetupDraft(parts)),
        SetupStep.tax,
      );
      expect(
        setupStepOfPath('draft.balances.customers[0].debt', SetupDraft(parts)),
        SetupStep.balances,
      );
      expect(
        setupStepOfPath('draft.subaccounts[1].code', SetupDraft(parts)),
        SetupStep.chart,
      );
      expect(
        setupStepOfPath('draft.accountingStartDate', SetupDraft(parts)),
        SetupStep.start,
      );
      expect(
        setupStepOfPath(
          'draft.modules.vat.registrationDate',
          SetupDraft(parts),
        ),
        vatSetupStep,
      );
      // ΣНакл and the share of the previous year: the «ПДВ» tab of balances
      expect(
        setupStepOfPath(
          'draft.modules.vat.previousYearShare',
          SetupDraft(parts),
        ),
        SetupStep.balances,
      );
      expect(
        setupStepOfPath('draft.modules.vat.seaBalance', SetupDraft(parts)),
        SetupStep.balances,
      );
      expect(
        setupStepOfPath('draft.policy.inventoryMethod', SetupDraft(parts)),
        SetupStep.policy,
      );
      // A step option is named by its path in the draft.
      expect(
        setupFieldOfPath(
          'draft.policy.closing.doubtfulDebts.method',
          SetupDraft(parts),
        ),
        (step: SetupStep.policy, field: 'policy.closing.doubtfulDebts.method'),
      );
      expect(
        setupFieldOfPath(
          'draft.policy.closing.doubtfulDebts.agingBuckets[1].rate',
          SetupDraft(parts),
        )?.field,
        'policy.closing.doubtfulDebts.agingBuckets',
      );
      expect(setupStepOfPath('draftKey', SetupDraft(parts)), SetupStep.summary);
      expect(
        setupStepOfPath('organization.taxOffice', SetupDraft(parts)),
        isNull,
      );
      expect(setupStepOfPath(null, SetupDraft(parts)), isNull);
    });

    test(
      'codes for XML headers are checked and sent with the organization',
      () {
        final d = SetupDraft(parts)
          ..set(
            'requisites.fullName',
            'Товариство з обмеженою відповідальністю «Тест»',
          )
          ..set('requisites.shortName', 'ТОВ «Тест»')
          ..set('requisites.code', '14360570')
          ..set('requisites.address', 'м. Київ')
          ..set('requisites.directorName', 'Олена ТЕСТОВА')
          ..set('requisites.accountantName', 'Іван ПРИКЛАДОВИЙ')
          ..set('requisites.directorRnokpp', '123')
          ..set('requisites.zip', '0100')
          ..set('requisites.katottg', 'UA8000000000')
          ..set('requisites.koatuu', '80000000');
        final errors = checkStep(SetupStep.requisites, d).errors;
        expect(
          errors,
          containsAll([
            'РНОКПП керівника має містити 10 цифр',
            'Поштовий індекс — 5 цифр',
            'Код КАТОТТГ має формат UA і 17 цифр',
            'Код КОАТУУ — 10 цифр',
          ]),
        );
        d
          ..set('requisites.directorRnokpp', '1234567890')
          ..set('requisites.zip', '01001')
          ..set('requisites.katottg', 'ua80000000000093317')
          ..set('requisites.koatuu', '8000000000');
        expect(checkStep(SetupStep.requisites, d).errors, isEmpty);
        final org = setupRequest(tables: _tables, d)['organization']! as Map;
        expect(org['directorRnokpp'], '1234567890');
        expect(org['zip'], '01001');
        expect(org['katottg'], 'UA80000000000093317');
        expect(org['koatuu'], '8000000000');
      },
    );

    test('a ФОП is asked his РНОКПП once: the signer of his reports is the '
        'code, a stale second number of the draft is neither checked nor '
        'sent', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('requisites.fullName', 'Фізична особа — підприємець Тестовий')
        ..set('requisites.shortName', 'ФОП Тестовий')
        ..set('requisites.code', '3000000008')
        ..set('requisites.address', 'м. Львів')
        ..set('requisites.directorName', 'Марина ТЕСТОВА')
        ..set('requisites.directorRnokpp', '123');
      expect(d.isFop, isTrue);
      expect(
        checkStep(SetupStep.requisites, d).errors,
        isNot(contains('РНОКПП керівника має містити 10 цифр')),
      );
      final org = setupRequest(tables: _tables, d)['organization']! as Map;
      expect(org['directorRnokpp'], '3000000008');
    });
  });

  group('signatories (Закон 996-XIV ст. 9, ДСТУ 4163:2020 п. 5.23)', () {
    SetupDraft requisites(String director, String accountant) =>
        SetupDraft(parts)
          ..set('legalForm', 'llc')
          ..set('requisites.fullName', 'Товариство «Приклад»')
          ..set('requisites.shortName', 'ТОВ «Приклад»')
          ..set('requisites.code', '34554325')
          ..set('requisites.address', 'м. Київ')
          ..set('requisites.directorName', director)
          ..set('requisites.accountantName', accountant);

    // «ПІБ можна вводити й повністю, як у ЄДР, — формат підпису складає
    // програма» is a warning, not an error.
    test('a name as in ЄДР is taken with a warning of the signature', () {
      final r = checkStep(
        SetupStep.requisites,
        requisites('Олена ТЕСТОВА', 'Сидоренко Оксана Іванівна'),
      );
      expect(r.errors, isEmpty);
      expect(r.warnings, [
        '«Головний бухгалтер» записано не у форматі підпису: у підписах '
            'друкованих форм буде «Оксана СИДОРЕНКО»',
      ]);
      expect(
        checkStep(
          SetupStep.requisites,
          requisites('Олег ПЕТРЕНКО', 'Оксана СИДОРЕНКО-ДІДЕНКО'),
        ).warnings,
        isEmpty,
      );
    });

    test('the signature rule: two words or more, the last in capitals', () {
      expect(signatoryNameOk('Олег БОНДАРЕНКО'), isTrue);
      expect(signatoryNameOk('Анна-Марія ОЛЬХОВСЬКА-Д\'ЯЧЕНКО'), isTrue);
      expect(signatoryNameOk('БОНДАРЕНКО'), isFalse);
      expect(signatoryNameOk('Олег Бондаренко'), isFalse);
      expect(signatoryNameWarning('Керівник', ''), isNull);
      // A single word gives no signature to suggest, and the server's card
      // warns.
      expect(signatoryNameWarning('Керівник', 'Бондаренко'), isNull);
    });

    test('ФОП: the name of the entrepreneur as in ЄДР goes on', () {
      final d = SetupDraft(parts)
        ..organizationType = _organization
        ..set('legalForm', 'fop')
        ..set('requisites.fullName', 'Фізична особа — підприємець Кейсенко')
        ..set('requisites.shortName', 'ФОП Кейсенко')
        ..set('requisites.code', '3000000008')
        ..set('requisites.address', 'м. Львів')
        ..set('requisites.directorName', 'Кейсенко Ірина Сергіївна');
      final r = checkStep(SetupStep.requisites, d);
      expect(r.errors, isEmpty);
      expect(r.warnings, [
        '«ПІБ підприємця для підпису» записано не у форматі підпису: у підписах '
            'друкованих форм буде «Ірина КЕЙСЕНКО»',
      ]);
    });

    test('a server message repeated by its field is shown once', () {
      const m =
          '«Головний бухгалтер для підпису» вкажіть у форматі «Власне ім\'я '
          'ПРІЗВИЩЕ», наприклад «Олег БОНДАРЕНКО»';
      expect(
        setupErrorLines(m, [
          (field: 'draft.organization.accountantName', message: m),
        ], SetupDraft(parts)),
        ['Реквізити: $m'],
      );
      expect(
        setupErrorLines('Помилки в даних майстра', [
          (field: 'draft.organization.edrpou', message: 'Код уже є'),
          (field: 'draft.organization.edrpou', message: 'Код уже є'),
        ], SetupDraft(parts)),
        ['Помилки в даних майстра', 'Реквізити: Код уже є'],
      );
    });
  });

  group('salary and taxes by analytics (наказ № 291)', () {
    SetupDraft withPayroll() => p3()
      ..set('start.setLockDate', true)
      ..setRows('balances.payroll', [
        {
          'uid': '9',
          'employee': 'Коваленко Ірина Петрівна',
          'rnokpp': '3000000008',
          'amount': '12000.00',
        },
        {
          'uid': '10',
          'employee': 'Шевчук Андрій Олегович',
          'rnokpp': '3111111110',
          'amount': '8500.00',
        },
      ])
      ..setRows('balances.taxes', [
        {'uid': '11', 'tax': 'pdfo', 'side': 'DEBT', 'amount': '3690.00'},
        {
          'uid': '12',
          'tax': 'military_levy',
          'side': 'DEBT',
          'amount': '1025.00',
        },
        {'uid': '13', 'tax': 'esv', 'side': 'OVERPAID', 'amount': '100.00'},
      ]);

    test('a free-text tax of an older draft must be chosen from the list', () {
      final d = p3()
        ..setRows('balances.taxes', [
          {
            'uid': '1',
            'account': '641',
            'tax': 'ПДФО',
            'side': 'DEBT',
            'amount': '100',
          },
        ]);
      expect(
        balanceRowChecks(d).errors,
        contains('Податки: виберіть податок зі списку в кожному рядку'),
      );
      expect(
        checkStep(SetupStep.balances, d).errors,
        contains('Податки: виберіть податок зі списку в кожному рядку'),
      );
    });

    test('taxes offered by the profile of the entity', () {
      final general = [for (final t in wizardTaxOptions(p3())) t.code];
      expect(general, ['pdfo', 'military_levy', 'esv', 'vat', 'profit_tax']);
      final single = SetupDraft(parts)
        ..set('legalForm', 'llc')
        ..set('tax.taxSystem', 'SINGLE_3');
      expect(
        [for (final t in wizardTaxOptions(single)) t.code],
        ['pdfo', 'military_levy', 'esv', 'single_tax_legal'],
      );
      final fop = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3');
      expect(
        [for (final t in wizardTaxOptions(fop)) t.code],
        [
          'pdfo',
          'military_levy',
          'esv',
          'single_tax_fop',
          'military_levy_fop',
          'esv_self',
        ],
      );
    });

    test('the taxes the module fop seeds come from its part', () {
      // Without the module fop the tab «Податки» offers only the taxes of the
      // engine (`coreWizardTaxes`); the codes of fop are not in the core.
      final noFop = setupPartsOf(
        ActiveModules([
          for (final m in clientModules)
            if (m.code != 'fop') m,
        ]),
      );
      final fop = SetupDraft(noFop)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3');
      expect(
        [for (final t in wizardTaxOptions(fop)) t.code],
        ['pdfo', 'military_levy', 'esv'],
      );
      final legal = SetupDraft(noFop)
        ..set('legalForm', 'llc')
        ..set('tax.taxSystem', 'SINGLE_3');
      expect(
        [for (final t in wizardTaxOptions(legal)) t.code],
        ['pdfo', 'military_levy', 'esv'],
      );
      expect(wizardTaxOf(fop, 'single_tax_fop'), isNull);
      expect(wizardTaxOf(SetupDraft(parts), 'single_tax_fop')?.name, isNotNull);
    });

    test('org.create: taxes with the tax as subconto, salary debts with the '
        'employee org.create creates, the lock with the opening', () {
      final d = withPayroll();
      final req = setupRequest(
        tables: _tables,
        d,
        taxIds: const {'pdfo': 'tax-pdfo', 'military_levy': 'tax-vz'},
      );
      final balances = req['balances']! as Map;
      // Under наказ № 291 the analytics of account 661 are by employee; the
      // wizard creates the card.
      expect(balances['payroll'], [
        {
          'employee': {
            'name': 'Коваленко Ірина Петрівна',
            'rnokpp': '3000000008',
            'employmentType': 'MAIN',
          },
          'amount': '12000.00',
        },
        {
          'employee': {
            'name': 'Шевчук Андрій Олегович',
            'rnokpp': '3111111110',
            'employmentType': 'MAIN',
          },
          'amount': '8500.00',
        },
      ]);
      final accounts = balances['accounts'];
      expect(accounts, [
        {'account': '641', 'cr': '3690.00', 'sub1': 'tax-pdfo'},
        {'account': '642', 'cr': '1025.00', 'sub1': 'tax-vz'},
        // No id is known, so the row is sent without the subconto.
        {'account': '651', 'dr': '100.00'},
        {'account': '401', 'cr': '100000.00'},
        {'account': '441', 'cr': '70000.00'},
      ]);
      expect(req['lockOpening'], isTrue);
      expect(taxCodesOf(d), {'pdfo', 'military_levy', 'esv'});
      expect(
        setupRequest(
          tables: _tables,
          p3()..set('start.setLockDate', true),
        )['lockOpening'],
        isTrue,
      );
    });
  });

  group('debts in a foreign currency', () {
    SetupDraft withCurrency({Map<String, Object?> extra = const {}}) => p3()
      ..setRows('balances.customers', [
        {
          'uid': '3',
          'counterparty': 'Northwind Apps LLC',
          'currency': 'usd',
          'debt': '41000.00',
          'amountCur': '1000.00',
          ...extra,
        },
      ])
      ..setRows('balances.suppliers', [
        {
          'uid': '5',
          'counterparty': 'CloudTools Ltd',
          'currency': 'USD',
          'debt': '8200.00',
          'amountCur': '200.00',
        },
      ]);

    test('the request has the currency and the amount in it', () {
      final r = setupRequest(tables: _tables, withCurrency());
      final b = r['balances']! as Map;
      expect((b['customers']! as List).single, {
        'counterparty': {'name': 'Northwind Apps LLC'},
        'debt': '41000.00',
        'currency': 'USD',
        'curAmount': '1000.00',
      });
      expect(((b['suppliers']! as List).single as Map)['currency'], 'USD');
    });

    test('a debt in a currency without hryvnias goes by its amount in the '
        'currency: the server counts the hryvnias', () {
      final r = setupRequest(
        tables: _tables,
        withCurrency(extra: {'debt': null}),
      );
      expect(((r['balances']! as Map)['customers']! as List).single, {
        'counterparty': {'name': 'Northwind Apps LLC'},
        'currency': 'USD',
        'curAmount': '1000.00',
      });
    });
  });

  group('bank accounts: one table, the balances refer to it', () {
    test('a draft of version 1 moves its IBANs into the table', () {
      final d = SetupDraft(parts, {
        'version': 1,
        'legalForm': 'llc',
        'requisites': {
          'iban': 'UA21 3223 1300 0002 6007 2335 6600 1',
          'bankName': 'АТ «Тестбанк»',
          'kved': '46.37',
        },
        'vat': {'vatPayer': true, 'seaIban': 'UA903052992990004149123456789'},
        'balances': {
          'cash': [
            {
              'uid': '1',
              'kind': 'BANK',
              'name': 'UA213223130000026007233566001',
              'amount': '350000.00',
            },
            {
              'uid': '2',
              'kind': 'BANK_FX',
              'name': 'UA213223130000026007233566001',
              'currency': 'USD',
              'amountCur': '4000.00',
            },
          ],
        },
      });
      final banks = bankRows(d);
      expect(
        [for (final b in banks) bankRowLabel(b)],
        [
          'UA21 3223 1300 0002 6007 2335 6600 1, UAH',
          'UA90 3052 9929 9000 4149 1234 5678 9, UAH',
          'UA21 3223 1300 0002 6007 2335 6600 1, USD',
        ],
      );
      expect(banks.first['bankName'], 'АТ «Тестбанк»');
      expect(banks[1]['kind'], 'VAT');
      final cash = d.rows('balances.cash');
      expect(cash[0]['account'], banks[0]['uid']);
      expect(cash[1]['account'], banks[2]['uid']);
      expect(cash[1]['kind'], 'BANK');
      expect(d.get('requisites.iban'), isNull);
      expect(activityRows(d).single['kved'], '46.37');
      expect(activityRows(d).single['main'], isTrue);
    });

    test('one IBAN in hryvnias and dollars: two accounts, the money rows '
        'refer to them by the row number', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'llc')
        ..setRows('requisites.bankAccounts', [
          {'uid': 'b1', 'iban': 'UA213223130000026007233566001'},
          {
            'uid': 'b2',
            'iban': 'UA213223130000026007233566001',
            'currency': 'usd-id',
            'currency\$': 'USD Долар США',
          },
        ])
        ..setRows('balances.cash', [
          {'uid': '1', 'kind': 'BANK', 'account': 'b1', 'amount': '350000'},
          {'uid': '2', 'kind': 'BANK', 'account': 'b2', 'amountCur': '4000'},
        ]);
      final r = setupRequest(tables: _tables, d);
      expect(r['bankAccounts'], [
        {'iban': 'UA213223130000026007233566001', 'kind': 'CURRENT'},
        {
          'iban': 'UA213223130000026007233566001',
          'kind': 'CURRENT',
          'currency': 'usd-id',
        },
      ]);
      expect((r['balances']! as Map)['cash'], [
        {'kind': 'BANK', 'bankAccount': 0, 'amount': '350000.00'},
        {
          'kind': 'BANK',
          'bankAccount': 1,
          'currency': 'usd-id',
          'curAmount': '4000.00',
        },
      ]);
      expect(bankAccountProblems(d), isEmpty);
      // The same pair twice is an error on the second row.
      d.setRows('requisites.bankAccounts', [
        {'uid': 'b1', 'iban': 'UA213223130000026007233566001'},
        {'uid': 'b2', 'iban': 'ua21 3223 1300 0002 6007 2335 6600 1'},
      ]);
      expect(bankAccountProblems(d), {
        'bankAccounts[1].iban':
            'Банківські рахунки, рядок 2: рахунок UA21 3223 1300 0002 6007 '
            '2335 6600 1 у валюті UAH уже вказано в рядку 1',
      });
    });

    test('the 20 digits of an old account number are named in the error of '
        'their row', () {
      final d = SetupDraft(parts)
        ..setRows('requisites.bankAccounts', [
          {'uid': 'b1', 'iban': 'UA213223130000026007233566001'},
          {'uid': 'b2', 'iban': '26000000012345678901'},
        ]);
      expect(
        bankAccountProblems(d)['bankAccounts[1].iban'],
        startsWith(
          'Банківські рахунки, рядок 2: «2600 0000 0123 4567 8901» не є '
          'номером IBAN',
        ),
      );
    });
  });

  group('error attribution: the server path leads to the field that owns '
      'the value', () {
    final d = SetupDraft(parts)
      ..set('legalForm', 'llc')
      ..setRows('balances.cash', [
        {'uid': '7', 'kind': 'BANK', 'account': 'b1'},
      ]);

    test('bank accounts, activities, balances, organization fields', () {
      expect(setupFieldOfPath('draft.bankAccounts[1].iban', d), (
        step: SetupStep.requisites,
        field: 'bankAccounts[1].iban',
      ));
      expect(setupFieldOfPath('draft.organization.activities[2].kved', d), (
        step: SetupStep.requisites,
        field: 'activities[2].kved',
      ));
      expect(setupFieldOfPath('draft.modules.fop.kveds[0]', d), (
        step: SetupStep.requisites,
        field: 'activities[0].kved',
      ));
      expect(setupFieldOfPath('draft.balances.cash[0].bankAccount', d), (
        step: SetupStep.balances,
        field: 'balances.cash.7.account',
      ));
      expect(setupFieldOfPath('draft.organization.edrpou', d), (
        step: SetupStep.requisites,
        field: 'requisites.code',
      ));
      expect(setupFieldOfPath('draft.organization.ipn', d), (
        step: vatSetupStep,
        field: 'vat.ipn',
      ));
      expect(setupFieldOfPath('x', d), isNull);
    });

    test('the VAT status of the 3rd group is the rate', () {
      final single = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_3');
      expect(setupFieldOfPath('draft.organization.vatPayer', single), (
        step: SetupStep.tax,
        field: 'tax.singleTaxRate',
      ));
      expect(
        setupErrorLines('Помилка', [
          (field: 'draft.bankAccounts[0].iban', message: 'IBAN «2600…»'),
        ], single),
        ['Помилка', 'Реквізити: IBAN «2600…»'],
      );
    });
  });

  group('kinds of activity', () {
    test('the classes go to the organization; the main one is first', () {
      final d = SetupDraft(parts)
        ..set('legalForm', 'fop')
        ..set('tax.taxSystem', 'SINGLE_2')
        ..setRows('requisites.activities', [
          {'kved': 'id-6202', 'kved\$': '62.02 Консультування', 'main': false},
          {'kved': 'id-6201', 'kved\$': '62.01 Комп\'ютерне', 'main': true},
        ]);
      final r = setupRequest(tables: _tables, d);
      expect((r['organization']! as Map)['activities'], [
        {'kved': 'id-6202', 'main': false},
        {'kved': 'id-6201', 'main': true},
      ]);
      // The single tax payer status gets these activities on the server (from
      // one source: the table), and the main one comes first in the summary.
      expect(
        ((r['modules']! as Map)['fop'] as Map).containsKey('kveds'),
        isFalse,
      );
      expect(
        [for (final a in activitiesMainFirst(d)) activityCode(a)],
        ['62.01', '62.02'],
      );
      expect(activityProblems(d), isEmpty);
      d.setRows('requisites.activities', const []);
      expect(
        activityProblems(d)['activities'],
        startsWith('Вкажіть основний вид діяльності (КВЕД)'),
      );
    });

    test('the columns of the tables come from the model of the server', () {
      final meta = requisitesTablesMeta(const []);
      expect(
        [for (final t in meta.tables) t.name],
        ['bankAccounts', 'activities'],
      );
      expect(
        [for (final f in meta.table('bankAccounts')!.fields) f.name],
        ['iban', 'bankName', 'currency', 'kind'],
      );
      expect(meta.table('activities')!.fields.first.refType, 'kved');
    });
  });

  group('what an IT exporter needs from the start', () {
    test('a USD bank account turns «Є операції в іноземній валюті» on once; '
        'the accountant may switch it off', () {
      final d = SetupDraft(parts);
      expect(d.flag('profile.hasForeignCurrency'), isFalse);
      d.setRows('requisites.bankAccounts', [
        {'uid': 'b1', 'iban': 'UA213223130000026007233566001'},
        {
          'uid': 'b2',
          'iban': 'UA903052990000026009123456789',
          'currency': 'USD',
        },
      ]);
      d.normalize();
      expect(d.flag('profile.hasForeignCurrency'), isTrue);
      d.set('profile.hasForeignCurrency', false);
      d.normalize();
      expect(d.flag('profile.hasForeignCurrency'), isFalse);
    });

    test('a debt in a currency sends the country of the nonresident; the '
        'English name and address and the M.E.Doc option go to org.create', () {
      final d = SetupDraft(parts)
        ..set('vat.vatPayer', true)
        ..set('requisites.nameEn', 'LIMITED LIABILITY COMPANY «PIXEL LAB»')
        ..set('requisites.addressEn', '41 Dmytrivska St., Kyiv')
        ..set(erpnExternalPath, true)
        ..setRows('balances.customers', [
          {
            'uid': '1',
            'counterparty': 'Northwind Apps LLC',
            'currency': 'usd',
            'country': 'us',
            'debt': '41000.00',
            'amountCur': '1000.00',
          },
        ]);
      final r = setupRequest(tables: _tables, d);
      final org = asJsonMap(r['organization']);
      expect(org['nameEn'], 'LIMITED LIABILITY COMPANY «PIXEL LAB»');
      expect(org['addressEn'], '41 Dmytrivska St., Kyiv');
      expect(asJsonMap(r['policy'])['vat'], {'erpnExternal': true});
      final customers = asJsonList(asJsonMap(r['balances'])['customers']);
      expect(asJsonMap(asJsonMap(customers.first)['counterparty']), {
        'name': 'Northwind Apps LLC',
        'country': 'US',
      });
    });
  });

  group('a balance of 0 is entered, a blank one is not', () {
    final d = p3()
      ..setRows('balances.cash', [
        {'uid': '1', 'kind': 'CASH', 'amount': '0'},
      ])
      ..setRows('balances.payroll', [
        {'uid': '2'},
        {
          'uid': '3',
          'employee': 'Шевчук Андрій Олегович',
          'rnokpp': '3111111110',
          'amount': '0',
        },
        {'uid': '4', 'employee': 'Коваленко Ірина Петрівна'},
      ])
      ..setRows('balances.preStart', [
        {'uid': '5', 'account': '702'},
        {'uid': '6', 'account': '902', 'side': 'DEBIT', 'amount': '0'},
      ]);

    test('the request keeps the 0 and the place of the row', () {
      final balances = asJsonMap(setupRequest(tables: _tables, d)['balances']);
      expect(asJsonList(balances['cash']), [
        {'kind': 'CASH', 'amount': '0.00'},
      ]);
      final payroll = asJsonList(balances['payroll']).map(asJsonMap).toList();
      expect(payroll, hasLength(3));
      expect(payroll[1]['amount'], '0.00');
      expect(payroll[2].containsKey('amount'), isFalse);
    });

    test('an error of a row leads to the field of that row', () {
      expect(
        setupFieldOfPath('draft.balances.payroll[2].amount', d)?.field,
        'balances.payroll.4.amount',
      );
      expect(
        setupFieldOfPath('draft.balances.payroll[1].employee.name', d)?.field,
        'balances.payroll.3.employee',
      );
      expect(
        setupFieldOfPath('draft.balances.payroll[1].employee.rnokpp', d)?.field,
        'balances.payroll.3.rnokpp',
      );
      // The blank row of the turnovers is not sent.
      expect(
        setupFieldOfPath('draft.balances.preStart[0].dr', d)?.field,
        'balances.preStart.6.amount',
      );
    });

    test('an employee without a debt is checked like the others', () {
      final c = balanceRowChecks(d);
      expect(
        c.errors,
        contains(
          'Зарплата, Коваленко Ірина Петрівна: РНОКПП має містити 10 цифр',
        ),
      );
      expect(c.errors, isNot(contains(startsWith('Зарплата: вкажіть'))));
    });
  });

  // «Залишки: Вкажіть код країни…» named neither the party nor the row.
  group('an error of a row of «Залишки» names its tab, row and party', () {
    final d = SetupDraft(parts)
      ..setRows('balances.customers', [
        {'uid': '1', 'counterparty': 'ТОВ «Гастроном Плюс»'},
        {'uid': '2', 'counterparty': 'Northwind Software Inc.'},
      ]);

    test('the row in words', () {
      expect(
        setupBalanceRowLabel(
          'draft.balances.customers[1].counterparty.country',
          d,
        ),
        'Покупці, рядок 2 «Northwind Software Inc.»',
      );
      expect(
        setupBalanceRowLabel('draft.balances.customers[5].debt', d),
        isNull,
      );
      expect(setupBalanceRowLabel('draft.organization.edrpou', d), isNull);
      expect(
        balanceTabOfField('balances.customers.2.country', d),
        BalanceTab.customers,
      );
      expect(balanceTabOfField('requisites.code', d), isNull);
    });

    test('the line under the step', () {
      expect(
        setupErrorLines('Помилка', [
          (
            field: 'draft.balances.customers[1].counterparty.country',
            message: 'коду «840» у переліку немає',
          ),
        ], d),
        [
          'Помилка',
          'Залишки, Покупці, рядок 2 «Northwind Software Inc.»: коду «840» у '
              'переліку немає',
        ],
      );
    });
  });

  group('the codes the reports take', () {
    test('КАТОТТГ of Київ as a whole city warns, of its district — not', () {
      expect(
        katottgWarning('UA80000000000093317'),
        startsWith('Код за КАТОТТГ — це код міста Києва в цілому'),
      );
      expect(katottgWarning('UA80000000000719633'), isNull);
      expect(katottgWarning('UA32080170010043285'), isNull);
      expect(katottgWarning(''), isNull);
      expect(katottgWarning('UA8000'), isNull);
    });
  });

  // A foreign currency balance without hryvnias is sent as its amount in the
  // currency: the server converts it at the NBU rate on the date of the
  // balances, or reports the missing rate under the row (`setup.preview`).
  test('a money balance in a currency goes by its amount in the currency', () {
    final d = SetupDraft(parts)
      ..set('legalForm', 'llc')
      ..set('start.date', '2026-02-01')
      ..setRows('requisites.bankAccounts', [
        {
          'uid': 'b2',
          'iban': 'UA903052990000026009123456789',
          'currency': 'USD',
          'currency\$': 'USD Долар США',
        },
      ])
      ..setRows('balances.cash', [
        {'uid': '1', 'kind': 'BANK', 'account': 'b2', 'amountCur': '1000.50'},
      ]);
    expect(_sent(d, 'cash'), [
      {
        'kind': 'BANK',
        'bankAccount': 0,
        'currency': 'USD',
        'curAmount': '1000.50',
      },
    ]);
  });
}

/// `setup.profileDefault.get` for the draft [d], answered as the server would
/// for the draft's current params ([SetupDraft.defaultsNow]).
SetupDefaults _defaultsOf(SetupDraft d) {
  final params = setupDefaultsParams(d);
  return SetupDefaults.fromJson(jsonEncode(params), setupDefaults(params));
}
