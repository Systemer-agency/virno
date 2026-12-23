// Bank statement import and payroll against a live ledgerd.
@Tags(['integration'])
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/decimal_arithmetic.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/bank/bank_api.dart';
import 'package:oblik/features/bank/bank_models.dart';
import 'package:oblik/features/payroll/payroll_api.dart';

import 'support/live_server.dart';
import 'support/trade_fixture.dart';

String _d(String iso) =>
    '${iso.substring(8, 10)}.${iso.substring(5, 7)}.${iso.substring(0, 4)}';

/// A 1CClientBankExchange file: a payment of the test customer and a bank
/// fee on the organization's current account.
Uint8List statement({
  required String iban,
  required String orgEdrpou,
  required String customerName,
  required String customerEdrpou,
  required Period month,
  required int number,
}) {
  final from = month.fromIso;
  final to = month.toIso;
  final payDay = '${month.toString()}-15';
  final feeDay = '${month.toString()}-16';
  final text = [
    '1CClientBankExchange',
    'ВерсияФормата=1.02',
    'Кодировка=UTF-8',
    'Отправитель=Клієнт-банк',
    'Получатель=Бухгалтерія',
    'ДатаНачала=${_d(from)}',
    'ДатаКонца=${_d(to)}',
    'РасчСчет=$iban',
    'СекцияДокумент=Платежное поручение',
    'Номер=$number',
    'Дата=${_d(payDay)}',
    'Сумма=960.00',
    'ПлательщикСчет=UA213223130000026007233566001',
    'Плательщик=$customerName',
    'ПлательщикОКПО=$customerEdrpou',
    'ПолучательСчет=$iban',
    'Получатель=ТОВ «Приклад Трейд»',
    'ПолучательОКПО=$orgEdrpou',
    'НазначениеПлатежа=Оплата за товар, у т.ч. ПДВ 20% 160.00',
    'ДатаПоступило=${_d(payDay)}',
    'КонецДокумента',
    'СекцияДокумент=Платежное поручение',
    'Номер=${number + 1}',
    'Дата=${_d(feeDay)}',
    'Сумма=45.00',
    'ПлательщикСчет=$iban',
    'Плательщик=ТОВ «Приклад Трейд»',
    'ПлательщикОКПО=$orgEdrpou',
    'ПолучательСчет=UA903052992990004149123456789',
    'Получатель=АТ «Демо Банк»',
    'ПолучательОКПО=14360570',
    'НазначениеПлатежа=Комісія банку за розрахункове обслуговування',
    'ДатаСписано=${_d(feeDay)}',
    'КонецДокумента',
    'КонецФайла',
  ].join('\r\n');
  return Uint8List.fromList(utf8.encode(text));
}

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('bank', () {
    test('parse → import (posted) → duplicates are recognized', () async {
      final f = await TradeFixture.create(server!);
      final org = await server.organization();
      final account = await server.findItem(
        'bank_account',
        (a) =>
            a.data['kind'] == 'CURRENT' && a.data[r'currency$'] == 'UAH Гривня',
        org: org.id,
      );
      final content = statement(
        iban: account.data['iban'].toString(),
        orgEdrpou: org.data['edrpou'].toString(),
        customerName: f.customer.name,
        customerEdrpou: f.customer.data['edrpou'].toString(),
        month: f.month,
        // Unique per run: the server recognizes re-imported payments.
        number: DateTime.now().millisecondsSinceEpoch % 900000 + 100000,
      );
      final bank = BankApi(server.rpc);
      final preview = await bank.parseStatement(
        org: org.id!,
        bankAccount: account.id!,
        content: content,
      );
      expect(preview.lines, hasLength(2));
      final pay = preview.lines[0];
      expect(pay.index, 1);
      expect(pay.direction, TxDirection.incoming);
      expect(Decimal.parse(pay.amount), Decimal.parse('960'));
      expect(pay.status, LineStatus.fresh);
      expect(pay.match.kind, MatchKind.counterparty);
      expect(pay.match.docType, 'cash.bank_receipt');
      expect(pay.match.confidence! >= Decimal.parse('0.6'), isTrue);
      expect(pay.counterparty, f.customer.name);
      final fee = preview.lines[1];
      expect(fee.direction, TxDirection.outgoing);
      expect(fee.match.kind, MatchKind.fee);
      expect(fee.match.kindLabel, 'Комісія банку');
      expect(fee.match.docType, 'cash.bank_payment');
      final summary = preview.summary!;
      expect(summary.iban, account.data['iban']);
      expect(summary.documents, 2);
      expect(summary.fresh, 2);
      expect(summary.duplicates, 0);
      expect(summary.periodFrom, f.month.fromIso);
      expect(Decimal.parse(summary.totalIn!), Decimal.parse('960'));
      expect(Decimal.parse(summary.totalOut!), Decimal.parse('45'));
      for (final c in preview.checks) {
        expect(c.message, isNotEmpty);
      }

      final imported = await bank.importStatement(
        org: org.id!,
        bankAccount: account.id!,
        content: content,
        post: true,
      );
      expect(imported.created, hasLength(2));
      expect(imported.posted, imported.created);
      expect(imported.errors, isEmpty);
      final docs = await bank.loadDocuments(imported.created);
      final receipt = docs
          .firstWhere((d) => d.doc!.type == 'cash.bank_receipt')
          .doc!;
      expect(receipt.isPosted, isTrue);
      expect(receipt.date, '${f.month}-15');
      expect(receipt.header['counterparty'], f.customer.id);
      expect(
        Decimal.parse(receipt.header['amount'].toString()),
        Decimal.parse('960'),
      );
      // The new customer owes nothing, so the payment is an advance received
      // (Дт 311 Кт 681), not a debt settlement (Кт 361); its VAT is the
      // liability of the advance, Дт 643 Кт 641.
      final m = await server.api.docMovements(receipt.id!);
      expect(m.gl.map((g) => (g.dr, g.cr)), [('311', '681'), ('643', '641')]);
      final payment = docs
          .firstWhere((d) => d.doc!.type == 'cash.bank_payment')
          .doc!;
      final pm = await server.api.docMovements(payment.id!);
      expect(pm.gl.single.cr, '311');
      expect(Decimal.parse(pm.gl.single.amount), Decimal.parse('45'));

      final again = await bank.parseStatement(
        org: org.id!,
        bankAccount: account.id!,
        content: content,
      );
      expect(again.lines.map((l) => l.status), [
        LineStatus.duplicate,
        LineStatus.duplicate,
      ]);
      expect(again.lines.first.duplicateOf, isIn(imported.created));
      expect(again.lines.first.statusText, startsWith('Уже в обліку'));
      expect(again.summary!.duplicates, 2);
      final second = await bank.importStatement(
        org: org.id!,
        bankAccount: account.id!,
        content: content,
      );
      expect(second.created, isEmpty);
      expect(second.skipped, hasLength(2));
      expect(second.skipped.first.line, 1);
      expect(second.skipped.first.reason, contains('Уже відображено'));
    });
  }, skip: skip);

  group('payroll', () {
    late PayrollApi api;
    late String org;
    late Period march;

    setUpAll(() async {
      api = PayrollApi(server!.rpc);
      org = await server.orgId();
      march = Period(await server.demoYear(), 3);
    });

    test('calculation of a demo month: ПДФО 18 %, ВЗ 5 %, ЄСВ 22 %', () async {
      final doc = await api.preview(org, march);
      expect(doc.type, payrollAccrualType);
      expect(doc.header['period'], march.toString());
      final taxes = doc.rows('taxes');
      expect(taxes, isNotEmpty);
      for (final t in taxes) {
        final accrued = Decimal.parse(t['accrued'].toString());
        final psp = Decimal.parse((t['psp'] ?? '0').toString());
        final base = accrued - psp;
        // Hand rule: ПДФО = 18 % of (income − ПСП), ВЗ = 5 % of income,
        // to pay = income − ПДФО − ВЗ (amounts here are whole hryvnias).
        expect(
          Decimal.parse(t['pdfo'].toString()),
          (base * Decimal.parse('0.18')).rescale(2),
          reason: t[r'employee$'].toString(),
        );
        expect(
          Decimal.parse(t['militaryLevy'].toString()),
          (accrued * Decimal.parse('0.05')).rescale(2),
        );
        expect(
          Decimal.parse(t['toPay'].toString()),
          accrued -
              Decimal.parse(t['pdfo'].toString()) -
              Decimal.parse(t['militaryLevy'].toString()),
        );
      }
      final director = taxes.firstWhere(
        (t) => Decimal.parse(t['accrued'].toString()) == Decimal.parse('30000'),
      );
      // 30 000.00: ПДФО 5 400.00, ВЗ 1 500.00, ЄСВ 6 600.00, до виплати 23 100.00.
      expect(Decimal.parse(director['pdfo'].toString()), Decimal.parse('5400'));
      expect(
        Decimal.parse(director['militaryLevy'].toString()),
        Decimal.parse('1500'),
      );
      expect(Decimal.parse(director['esv'].toString()), Decimal.parse('6600'));
      expect(
        Decimal.parse(director['toPay'].toString()),
        Decimal.parse('23100'),
      );
    });

    test('employees of the month and their payslips', () async {
      final employees = await api.employees(org, march.toIso);
      final worked = employees.where((e) => e.workedIn(march)).toList();
      expect(worked, isNotEmpty);
      for (final e in worked) {
        expect(e.position, isNotEmpty, reason: e.name);
        expect(Decimal.parse(e.salary!).isZero, isFalse);
      }
      final director = worked.firstWhere((e) => e.salary == '30000.00');
      final slip = await api.payslip(org, march, director.id);
      expect(slip.title, isNotEmpty);
      expect(
        slip.columns.firstWhere((c) => c.key == 'actionPeriod').type,
        FieldKind.period,
      );
      final cells = [
        for (final r in slip.rows) ...r.cells.values.map((v) => v.toString()),
      ];
      expect(cells, containsAll(['30000.00', '23100.00']));
    });
  }, skip: skip);
}
