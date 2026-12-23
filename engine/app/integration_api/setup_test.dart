// «Нове підприємство»: the wizard's own draft (SetupDraft → setupRequest) is
// created on a live ledgerd by one atomic `org.create` (the worked example of
// opening balances): the organization, the posted «Введення залишків» with
// account 00 balanced, the period lock on the opening date; field errors come
// back with `draft.*` paths that lead to the wizard steps.
@Tags(['integration'])
library;

import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/requisites.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/validation/iban.dart';
import 'package:oblik/features/setup/setup_api.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';
import 'package:oblik/modules.dart';

import 'support/live_server.dart';

/// The setup parts of every module, as the program's wizard has them.
final _parts = setupPartsOf(ActiveModules(clientModules));

/// A fictional ЄДРПОУ with a valid check digit.
String _edrpou(Random random) {
  while (true) {
    final prefix = (3000000 + random.nextInt(6999999)).toString();
    for (var d = 0; d <= 9; d++) {
      final code = '$prefix$d';
      if (edrpouWarning(code) == null) return code;
    }
  }
}

/// A fictional IBAN of a Ukrainian bank with valid check digits (ISO 13616,
/// mod 97): `UA`, 2 check digits, МФО 322313 and a random 19-digit account.
String _iban(Random random) {
  final account = List.generate(19, (_) => random.nextInt(10)).join();
  final bban = '322313$account';
  // «UA00» moved to the end, letters as numbers: U = 30, A = 10.
  final numeric = BigInt.parse('${bban}301000');
  final check = 98 - (numeric % BigInt.from(97)).toInt();
  final iban = 'UA${check.toString().padLeft(2, '0')}$bban';
  assert(ibanError(iban) == null, iban);
  return iban;
}

/// The draft as the wizard fills it for the example of opening balances:
/// cash 5 000, bank 120 000, a customer's debt 30 000 and an advance received
/// 12 000 (ПДВ 2 000), a supplier's debt 25 000, goods 50 000, capital 100 000,
/// retained earnings 70 000.
SetupDraft _draft(String name, String edrpou, {String? iban}) {
  final d = SetupDraft(_parts)
    ..set('legalForm', 'llc')
    ..set(
      'requisites.fullName',
      'Товариство з обмеженою відповідальністю $name',
    )
    ..set('requisites.shortName', 'ТОВ $name')
    ..set('requisites.code', edrpou)
    ..set('requisites.address', 'м. Київ, вул. Тестова, 1')
    ..set('requisites.directorName', 'Олена ТЕСТОВА')
    ..set('requisites.accountantName', 'Іван ПРИКЛАДОВИЙ')
    ..set('requisites.zip', '01001')
    // The KOATUU code of Kyiv: without it org.create warns that the financial
    // statements to the tax service (HKOATUU) will not pass the check.
    ..set('requisites.koatuu', '8036100000')
    ..set('vat.vatPayer', true)
    ..set('vat.ipn', '${edrpou}0265')
    ..set('vat.registrationDate', '2025-01-10')
    ..set('start.date', '2027-01-01')
    // The «Профіль» step sets the typical flags of an LLC (the server reads a
    // missing flag as the typical one of the kind), employees among them, so
    // the «Облікова політика» step asks about the vacation reserve, and an
    // employer that is not a micro-enterprise must give its percentage.
    ..set('profile.hasEmployees', true)
    ..set('policy.payroll.vacationReservePercent', '8')
    // There is one table of bank accounts, and the money row refers to a row of
    // it.
    ..setRows('requisites.bankAccounts', [
      {'uid': 'b1', 'iban': iban ?? _iban(Random()), 'kind': 'CURRENT'},
    ])
    ..setRows('balances.cash', [
      {'kind': 'CASH', 'amount': '5000'},
      {'kind': 'BANK', 'account': 'b1', 'amount': '120000'},
    ])
    ..setRows('balances.customers', [
      {
        'counterparty': 'ТОВ «Альфа-тест $name»',
        'debt': '30000',
        'advance': '12000',
        'advanceVat': '2000',
      },
    ])
    ..setRows('balances.suppliers', [
      {'counterparty': 'ТОВ «Бета-тест $name»', 'debt': '25000'},
    ])
    ..setRows('balances.stock', [
      {
        'item': 'Цукор білий $name',
        'unit': 'kg',
        'qty': '1000',
        'amount': '50000',
      },
    ])
    ..setRows('balances.equity', [
      {'account': '401', 'amount': '100000'},
      {'account': '441', 'amount': '70000'},
    ]);
  d.normalize();
  return d;
}

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('org.create from the wizard draft', () {
    late SetupApi api;
    // The accounting policy options that the «Облікова політика» step asks, as
    // the wizard reads them (`policyOptionsProvider`, meta.model). Without them
    // the draft sends no `payroll` section, and the server's typical vacation
    // reserve of an employer that is not a micro-enterprise comes without its
    // percentage.
    late List<PolicyOptionMeta> options;

    setUpAll(() async {
      api = SetupApi(server!.rpc, MemoryKeyValueStore({}), _parts);
      final model = await server.api.metaModel();
      options = MetaModel.fromJson(asJsonMap(model.value, 'meta.model'))
          .policyOptions;
    });

    test(
      'creates the organization with posted, balanced opening balances',
      () async {
        final suffix = LiveServer.uniqueSuffix();
        final name = '«Я майстер $suffix»';
        final d = _draft(name, _edrpou(Random()));
        for (final s in setupStepsOf(d)) {
          expect(checkStep(s, d).errors, isEmpty, reason: s.label);
        }
        // Checks the example with the server's preview (`setup.preview`): debit
        // 5 000 + 120 000 + 30 000 + 2 000 (643) + 50 000 = 207 000 = credit
        // 12 000 (681) + 25 000 + 100 000 + 70 000.
        final preview = await api.preview(d, policyOptions: options);
        expect(Decimal.parse(preview.balance!.dr), Decimal.parse('207000'));
        expect(Decimal.parse(preview.balance!.cr), Decimal.parse('207000'));
        expect(preview.balance!.balanced, isTrue);
        // The preview creates nothing.
        await expectLater(
          server!.api.catalogGet('organization', preview.org),
          throwsA(isA<RpcException>()),
        );

        // The draft survives in the database between sessions.
        await api.saveDraft(d);
        final restored = await api.loadDraft();
        expect(restored?.str('requisites.shortName'), 'ТОВ $name');

        final result = await api.create(d, policyOptions: options);
        expect(result.org, isNotEmpty);
        expect(result.documents, isNotEmpty);
        expect(result.balance?.balanced, isTrue);
        expect(result.created.map((c) => c.type), contains('opening_balance'));
        expect(
          await api.loadDraft(),
          isNull,
          reason: 'org.create clears the draft',
        );

        final org = await server.api.catalogGet('organization', result.org);
        expect(org.name, 'ТОВ $name');
        final opening = await server.api.docGet(result.documents.first);
        expect(opening.type, 'opening_balance');
        expect(opening.isPosted, isTrue);
        expect(opening.date, '2026-12-31');
        final lock = JsonReader(
          asJsonMap(
            await server.rpc.call('period.lock.get', {'org': result.org}),
          ),
        );
        expect(lock.optString('lockDate'), '2026-12-31');
      },
    );

    test('salary debts by employee and taxes by tax: the opening rows get '
        'the subconto, then the lock (наказ № 291)', () async {
      final suffix = LiveServer.uniqueSuffix();
      final name = '«Я зарплата $suffix»';
      // RNOKPP with a valid check digit, unique per run.
      final random = Random();
      String rnokpp() {
        while (true) {
          final prefix = (300000000 + random.nextInt(99999999)).toString();
          for (var d = 0; d <= 9; d++) {
            if (rnokppWarning('$prefix$d') == null) return '$prefix$d';
          }
        }
      }

      final code = rnokpp();
      // The example + salary 12 000,00 and ПДФО 3 690,00, balanced by retained
      // earnings 70 000 − 15 690 = 54 310,00.
      final d = _draft(name, _edrpou(random))
        ..set('start.setLockDate', true)
        ..setRows('balances.payroll', [
          {
            'employee': 'Коваленко Ірина $suffix',
            'rnokpp': code,
            'amount': '12000',
          },
        ])
        ..setRows('balances.taxes', [
          {'tax': 'pdfo', 'side': 'DEBT', 'amount': '3690'},
        ])
        ..setRows('balances.equity', [
          {'account': '401', 'amount': '100000'},
          {'account': '441', 'amount': '54310'},
        ]);
      expect(checkStep(SetupStep.balances, d).errors, isEmpty);
      expect(
        (await api.preview(d, policyOptions: options)).balance?.balanced,
        isTrue,
      );

      final result = await api.create(d, policyOptions: options);
      expect(result.warnings, isEmpty, reason: '${result.warnings}');
      final emp = result.created.where((c) => c.type == 'employee').single;
      expect(emp.name, 'Коваленко Ірина $suffix');

      Future<Decimal> closeCr(String account, String sub) async {
        final r = asJsonMap(
          await server!.rpc.call('report.run', {
            'code': 'account_card',
            'params': {
              'org': result.org,
              'from': '2026-12-01',
              'to': '2026-12-31',
              'account': account,
              'sub1': sub,
            },
          }),
        );
        return Decimal.parse('${asJsonMap(r['totals'])['closeCr']}');
      }

      // Кт 661 / працівник 12 000,00.
      expect(await closeCr('661', emp.id), Decimal.parse('12000'));
      final taxes = await server!.api.catalogList(type: 'tax', limit: 500);
      final pdfo = taxes.items.firstWhere((t) => t.code == 'pdfo');
      // Кт 641 / ПДФО 3 690,00.
      expect(await closeCr('641', pdfo.id!), Decimal.parse('3690'));
      final lock = JsonReader(
        asJsonMap(
          await server.rpc.call('period.lock.get', {'org': result.org}),
        ),
      );
      expect(lock.optString('lockDate'), '2026-12-31');
    });

    test('field errors come back with paths of the draft', () async {
      Future<Set<SetupStep?>> stepsOf(SetupDraft d) async {
        try {
          await api.create(d, policyOptions: options);
        } on RpcException catch (e) {
          expect(e.code, RpcErrorCode.validation, reason: '$e');
          return {for (final m in e.messages) setupStepOfPath(m.field, d)};
        }
        fail('очікувалась помилка перевірки');
      }

      final suffix = LiveServer.uniqueSuffix();
      // Accounting starts on the 1st day of a month.
      final midMonth = _draft('«Я дата $suffix»', _edrpou(Random()))
        ..set('start.date', '2027-01-15');
      expect(await stepsOf(midMonth), contains(SetupStep.start));
      // The catalog rejects this organization code.
      final badCode = _draft('«Я код $suffix»', '1');
      expect(await stepsOf(badCode), contains(SetupStep.requisites));
      // The 20 digits of an old account number in the second bank account:
      // the error is in that row and names the value.
      final badIban = _draft('«Я IBAN $suffix»', _edrpou(Random()))
        ..setRows('requisites.bankAccounts', [
          {'uid': 'b1', 'iban': _iban(Random())},
          {'uid': 'b2', 'iban': '26000000012345678901'},
        ]);
      try {
        await api.create(badIban, policyOptions: options);
        fail('очікувалась помилка перевірки');
      } on RpcException catch (e) {
        final m = e.messages.single;
        expect(setupFieldOfPath(m.field, badIban), (
          step: SetupStep.requisites,
          field: 'bankAccounts[1].iban',
        ));
        expect(
          m.message,
          contains('«2600 0000 0123 4567 8901» не є номером IBAN'),
        );
      }
    });
  }, skip: skip);
}
