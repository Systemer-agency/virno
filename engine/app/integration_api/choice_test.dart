// The choice API through LedgerApi against a live ledgerd with the demo data:
// choice parameters of lists, server order, `doc.copy {date}`,
// `doc.basedOnOption.list`, `choice.links.calculate`.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  Future<CatalogItem> counterparty(String name) =>
      server!.findItem('counterparty', (c) => c.name == name);

  ChoiceRequest contractOf(
    String form,
    String org,
    CatalogItem cp, {
    String field = 'contract',
  }) => (
    form: form,
    field: field,
    table: null,
    org: org,
    date: null,
    values: {'counterparty': cp.id, r'counterparty$': cp.name},
    row: null,
  );

  group('choice parameters of catalog.list', () {
    test('purchase_receipt.contract: only the supplier contracts of the '
        'chosen counterparty, with the chips (A1)', () async {
      final api = server!.api;
      final org = await server.orgId();
      final office = await counterparty('ТОВ «Офіс-Центр»');
      final page = await api.catalogList(
        type: 'contract',
        org: org,
        choice: contractOf(
          ChoiceForm.document('trade.purchase_receipt'),
          org,
          office,
        ),
      );
      expect(page.items, isNotEmpty);
      for (final c in page.items) {
        expect(c.data['counterparty'], office.id, reason: c.name);
        expect(['PURCHASE', 'OTHER'], contains(c.data['kind']), reason: c.name);
        expect(c.data['org'], org, reason: c.name);
      }
      final params = page.applied.map((a) => a.param).toSet();
      expect(params, containsAll(<String>['counterparty', 'kind']));
      expect(
        page.applied.map((a) => a.display),
        contains(startsWith('Контрагент = ТОВ «Офіс-Центр»')),
      );
      expect(page.relaxed, isFalse);
    });

    test('sales_invoice.contract offers the sale contract (A3)', () async {
      final api = server!.api;
      final org = await server.orgId();
      final office = await counterparty('ТОВ «Офіс-Центр»');
      final page = await api.catalogList(
        type: 'contract',
        org: org,
        choice: contractOf(
          ChoiceForm.document('trade.sales_invoice'),
          org,
          office,
        ),
      );
      expect(page.items, isNotEmpty);
      for (final c in page.items) {
        expect(['SALE', 'OTHER'], contains(c.data['kind']), reason: c.name);
      }
    });

    test('without choice the list is unchanged', () async {
      final api = server!.api;
      final org = await server.orgId();
      final all = await api.catalogList(type: 'contract', org: org, limit: 500);
      expect(all.applied, isEmpty);
      final kinds = all.items.map((c) => c.data['kind']).toSet();
      expect(kinds, containsAll(<String>['SALE', 'PURCHASE']));
    });
  }, skip: skip);

  group('choice parameters of other fields', () {
    ChoiceRequest employeeOf(
      String type, {
      String? table,
      required String org,
      required JsonMap values,
    }) => (
      form: ChoiceForm.document(type),
      field: 'employee',
      table: table,
      org: org,
      date: values['date'] as String?,
      values: values,
      row: table == null ? null : const {},
    );

    test('payroll_accrual.accruals.employee: a soft «worked in the month» '
        'that «Показати всі» lifts (A11)', () async {
      final api = server!.api;
      final org = await server.orgId();
      final year = await server.demoYear();
      final page = await api.catalogList(
        type: 'employee',
        org: org,
        choice: employeeOf(
          'payroll.accrual',
          table: 'accruals',
          org: org,
          values: {'date': '$year-03-31', 'period': '$year-03'},
        ),
      );
      expect(page.items, isNotEmpty);
      final employed = page.applied.firstWhere((a) => a.param == '@employedIn');
      expect(employed.strict, isFalse);
      expect(page.hasSoft, isTrue);
      final all = await api.catalogList(
        type: 'employee',
        org: org,
        choice: employeeOf(
          'payroll.accrual',
          table: 'accruals',
          org: org,
          values: {'date': '$year-03-31', 'period': '$year-03'},
        ),
        choiceAll: true,
      );
      expect(all.items.length, greaterThanOrEqualTo(page.items.length));
    });

    test('vacation.employee: a strict «works on the date»; an employee '
        'hired later is not offered (A12)', () async {
      final api = server!.api;
      final org = await server.orgId();
      final year = await server.demoYear();
      Future<ChoicePaged<CatalogItem>> on(String date) => api.catalogList(
        type: 'employee',
        org: org,
        choice: employeeOf(
          'hr.vacation',
          org: org,
          values: {'date': date, 'startDate': date},
        ),
      );
      final january = await on('$year-01-02');
      final employed = january.applied.firstWhere(
        (a) => a.param == '@employedOn',
      );
      expect(employed.strict, isTrue);
      expect(january.hasSoft, isFalse);
      final everyone = await api.catalogList(type: 'employee', org: org);
      expect(january.items.length, lessThan(everyone.items.length));
    });

    test('manual_operation: the subconto «Договір» of 361 lists the '
        'contracts of the chosen counterparty only (A9)', () async {
      final api = server!.api;
      final org = await server.orgId();
      final office = await counterparty('ТОВ «Офіс-Центр»');
      final page = await api.catalogList(
        type: 'contract',
        org: org,
        choice: (
          form: ChoiceForm.document('manual_operation'),
          field: 'drSub2',
          table: 'entries',
          org: org,
          date: null,
          values: const {},
          row: {'dr': '361', 'drSub1': office.id},
        ),
      );
      expect(page.items, isNotEmpty);
      for (final c in page.items) {
        expect(c.data['counterparty'], office.id, reason: c.name);
      }
    });

    test('meta.accounts with choice: a parent account is shown but not '
        'selectable for a \$leaf field', () async {
      final api = server!.api;
      final org = await server.orgId();
      final accounts = await api.accounts(
        choice: (
          form: ChoiceForm.document('manual_operation'),
          field: 'dr',
          table: 'entries',
          org: org,
          date: null,
          values: const {},
          row: const {},
        ),
      );
      final byCode = {for (final a in accounts) a.code: a};
      expect(byCode['36']?.selectable, isFalse);
      expect(byCode['361']?.selectable, isTrue);
    });

    test('policy:<module>: a policy option is chosen among the items of '
        'the policy organization (A16)', () async {
      final api = server!.api;
      final org = await server.orgId();
      final page = await api.catalogList(
        type: 'division',
        org: org,
        choice: (
          form: ChoiceForm.policy('production'),
          field: 'defaultDivision',
          table: null,
          org: org,
          date: null,
          values: const {},
          row: null,
        ),
      );
      expect(page.applied.map((a) => a.param), contains(r'$org'));
      for (final d in page.items) {
        expect(d.data['org'], org, reason: d.name);
      }
    });
  }, skip: skip);

  group('server order', () {
    test(
      'catalog.list orderBy name: descending is the ascending reversed',
      () async {
        final api = server!.api;
        final asc = await api.catalogList(
          type: 'counterparty',
          limit: 500,
          orderBy: 'name',
        );
        final desc = await api.catalogList(
          type: 'counterparty',
          limit: 500,
          orderBy: 'name',
          ascending: false,
        );
        final elements = [
          for (final i in asc.items)
            if (!i.isGroup) i.id,
        ];
        final reversed = [
          for (final i in desc.items)
            if (!i.isGroup) i.id,
        ].reversed.toList();
        expect(elements, reversed);
      },
    );

    test('doc.list orderBy total: pages continue one order', () async {
      final api = server!.api;
      final org = await server.orgId();
      final year = await server.demoYear();
      final full = await api.docList(
        org: org,
        from: '$year-01-01',
        to: '$year-12-31',
        orderBy: 'total',
        ascending: false,
        limit: 1000,
      );
      final totals = [
        for (final d in full.items)
          if (d.total != null) Decimal.parse(d.total!),
      ];
      for (var i = 1; i < totals.length; i++) {
        expect(totals[i - 1] >= totals[i], isTrue, reason: 'позиція $i');
      }
      final pages = <String>[];
      for (var offset = 0; offset < 60; offset += 20) {
        final p = await api.docList(
          org: org,
          from: '$year-01-01',
          to: '$year-12-31',
          orderBy: 'total',
          ascending: false,
          limit: 20,
          offset: offset,
        );
        pages.addAll(p.items.map((d) => d.id));
      }
      expect(pages, full.items.take(pages.length).map((d) => d.id).toList());
    });
  }, skip: skip);

  group('documents', () {
    test('doc.copy {date} dates the copy', () async {
      final api = server!.api;
      final org = await server.orgId();
      final month = await server.openMonth();
      final source = (await api.docList(
        org: org,
        types: ['trade.sales_invoice'],
        limit: 1,
      )).items.first;
      final date = '$month-05';
      final copy = await api.docCopy(source.id, date: date);
      expect(copy.date, date);
      expect(copy.isNew, isTrue);
    });

    test(
      'doc.basedOnOption.list: no tax invoice on a resident supplier receipt',
      () async {
        final api = server!.api;
        final org = await server.orgId();
        final sweet = await counterparty('ТОВ «Солодкий світ»');
        final receipt = (await api.docList(
          org: org,
          types: ['trade.purchase_receipt'],
          counterparty: sweet.id,
          limit: 1,
        )).items.first;
        final options = await api.docBasedOnOptions(receipt.id);
        final taxInvoice = options.firstWhere(
          (o) => o.type == 'vat.tax_invoice',
        );
        expect(taxInvoice.available, isFalse);
        expect(taxInvoice.alternative, 'vat.incoming_tax_invoice');
        expect(taxInvoice.reason, isNotEmpty);
        // Available entries come first.
        final firstUnavailable = options.indexWhere((o) => !o.available);
        expect(
          options.skip(firstUnavailable).every((o) => !o.available),
          isTrue,
        );
      },
    );
  }, skip: skip);

  group('choice.links.calculate', () {
    test('reconciliation_act: another counterparty clears the foreign '
        'contract (A15)', () async {
      final api = server!.api;
      final org = await server.orgId();
      final office = await counterparty('ТОВ «Офіс-Центр»');
      final sweetContract = await server.findItem(
        'contract',
        (c) => c.name == 'Договір закупівлі № З-1',
        org: org,
      );
      final links = await api.choiceLinks(
        (
          form: ChoiceForm.report('trade.reconciliation_act'),
          field: 'counterparty',
          table: null,
          org: org,
          date: null,
          values: {
            'org': org,
            'counterparty': office.id,
            'contract': sweetContract.id,
          },
          row: null,
        ),
        ['counterparty'],
      );
      final contract = links.changes.where((c) => c.path == 'contract');
      expect(contract, isNotEmpty);
      expect(contract.last.value, isNot(sweetContract.id));
    });
  }, skip: skip);

  tearDownAll(() => server?.close());
}
