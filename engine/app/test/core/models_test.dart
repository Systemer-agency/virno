import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/data_display.dart';

import '../support/fixtures.dart';

void main() {
  group('FieldMeta', () {
    test('parses all attributes', () {
      final f = FieldMeta.fromJson({
        'name': 'vatRate',
        'label': 'Ставка ПДВ',
        'kind': 'ENUM',
        'required': true,
        'readOnly': false,
        'enumValues': [
          {'value': '20', 'label': '20 %'},
          {'value': 'EXEMPT', 'label': 'Без ПДВ'},
        ],
        'default': '20',
        'hint': 'Основна ставка',
      });
      expect(f.kind, FieldKind.enum_);
      expect(f.required, isTrue);
      expect(f.enumLabel('EXEMPT'), 'Без ПДВ');
      expect(f.enumLabel('7'), '7');
      expect(f.defaultValue, '20');
      expect(f.hint, 'Основна ставка');
      expect(FieldMeta.fromJson(f.toJson()).toJson(), f.toJson());
    });

    test('plain numbers (a year) are shown without thousands separators', () {
      final year = FieldMeta.fromJson({
        'name': 'year',
        'label': 'Рік закінчення',
        'kind': 'INT',
        'plain': true,
      });
      expect(year.plain, isTrue);
      expect(year.copyWith(readOnly: true).plain, isTrue);
      expect(FieldMeta.fromJson(year.toJson()).plain, isTrue);
      expect(displayFieldValue(year, {'year': 2012}), '2012');
      final count = FieldMeta.fromJson({
        'name': 'count',
        'label': 'Кількість',
        'kind': 'INT',
      });
      expect(count.plain, isFalse);
      expect(count.toJson().containsKey('plain'), isFalse);
      expect(displayFieldValue(count, {'count': 2012}), '2\u00a0012');
    });

    test('every contract kind maps and unknown kinds fall back to string', () {
      const kinds = [
        'STRING',
        'TEXT',
        'INT',
        'DECIMAL',
        'AMOUNT',
        'QTY',
        'PRICE',
        'RATE',
        'DATE',
        'BOOL',
        'ENUM',
        'REF',
        'ACCOUNT',
      ];
      for (final k in kinds) {
        expect(fieldKindOf(k).wire, k);
      }
      // A lower-case wire value is not a kind.
      expect(fieldKindOf('int'), FieldKind.string);
      expect(upperSnake('notSubmitted'), 'NOT_SUBMITTED');
      expect(upperSnake('class9'), 'CLASS9');
      expect(upperSnake('in_'), 'IN');
      expect(parseWire(DocStatus.values, 'POSTED'), DocStatus.posted);
      expect(parseWire(DocStatus.values, 'posted'), isNull);
      expect(fieldKindOf('geo'), FieldKind.string);
      expect(fieldKindOf(null), FieldKind.string);
      expect(FieldKind.amount.scale, 2);
      expect(FieldKind.qty.scale, 3);
      expect(FieldKind.price.scale, 4);
      expect(FieldKind.rate.scale, 8);
      expect(FieldKind.rate.minShown, 4);
      expect(FieldKind.decimal.scale, isNull);
    });

    test('missing name is a format error', () {
      expect(() => FieldMeta.fromJson({'label': 'x'}), throwsFormatException);
    });
  });

  test('subconto fields resolve their type from the selected account', () {
    final f = FieldMeta.fromJson({
      'name': 'drSub1',
      'label': 'Субконто Дт 1',
      'kind': 'REF',
      'subcontoOf': {'accountField': 'dr', 'index': 1},
    });
    expect(f.subcontoOf!.accountField, 'dr');
    const accounts = {
      '361': AccountMeta(
        code: '361',
        name: 'Покупці',
        subconto: ['counterparty', 'contract'],
      ),
      '301': AccountMeta(code: '301', name: 'Каса'),
    };
    expect(f.resolveFor({'dr': '361'}, accounts).refType, 'counterparty');
    expect(f.resolveFor({'dr': '361'}, accounts).readOnly, isFalse);
    expect(f.resolveFor({'dr': '301'}, accounts).readOnly, isTrue);
    expect(f.resolveFor({}, accounts).readOnly, isTrue);
    final second = FieldMeta.fromJson({
      ...f.toJson(),
      'subcontoOf': {'accountField': 'dr', 'index': 2},
    });
    expect(second.resolveFor({'dr': '361'}, accounts).refType, 'contract');
    const plain = FieldMeta(
      name: 'x',
      label: 'x',
      kind: FieldKind.ref,
      refType: 'item',
    );
    expect(identical(plain.resolveFor({}, accounts), plain), isTrue);
    // The label names the kind, as BAS does («Субконто 1» alone says nothing in
    // the header of «Інше списання»).
    const kinds = {
      'counterparty': SubcontoKind(
        code: 'counterparty',
        label: 'Контрагенти',
        refType: 'counterparty',
      ),
      'contract': SubcontoKind(
        code: 'contract',
        label: 'Договори',
        refType: 'contract',
      ),
    };
    expect(
      f.resolveFor({'dr': '361'}, accounts, kinds).label,
      'Субконто Дт 1: Контрагенти',
    );
    expect(
      second.resolveFor({'dr': '361'}, accounts, kinds).label,
      'Субконто Дт 1: Договори',
    );
    expect(f.resolveFor({'dr': '301'}, accounts, kinds).label, 'Субконто Дт 1');
  });

  test('DocumentTypeMeta from fixture', () {
    final m = salesInvoiceType;
    expect(m.code, 'trade.sales_invoice');
    expect(m.fields.map((f) => f.name), [
      'counterparty',
      'warehouse',
      'vatMode',
    ]);
    expect(m.tables.map((t) => t.name), ['goods', 'services']);
    expect(
      m.table('goods')!.fields.firstWhere((f) => f.name == 'amount').readOnly,
      isTrue,
    );
    expect(m.table('missing'), isNull);
    expect(m.postable, isTrue);
    final receipt = DocumentTypeMeta.fromJson(documentTypes[1]);
    expect(receipt.basedOn, ['trade.sales_invoice']);
  });

  group('Document', () {
    test('JSON round-trip preserves known and unknown fields', () {
      final json = invoiceJson(status: 'POSTED')
        ..['org\$'] = 'ТОВ «Приклад Трейд»';
      final d = Document.fromJson(asJsonMap(jsonDecode(jsonEncode(json))));
      expect(d.isPosted, isTrue);
      expect(d.number, 'РН-000012');
      expect(d.header[r'counterparty$'], 'ТОВ «Альфа»');
      expect(d.rows('goods').single['qty'], '2.000');
      expect(d.totals, {
        'amount': '1200.00',
        'vat': '240.00',
        'total': '1440.00',
      });
      final back = d.toJson();
      expect(back[r'org$'], 'ТОВ «Приклад Трейд»');
      expect(jsonDecode(jsonEncode(back)), jsonDecode(jsonEncode(json)));
    });

    test('draft from doc.new: id assigned, version 0, empty number', () {
      final d = Document.fromJson(invoiceJson(id: null));
      expect(d.isNew, isTrue);
      expect(d.number, isNull);
      final json = d.toJson();
      expect(json['id'], draftId);
      expect(json['number'], '');
      expect(json['version'], 0);
      expect(json['seq'], 0); // unknown keys are sent back unchanged
      final noId = Document.fromJson({
        'type': 'x',
        'org': orgId,
        'date': '2026-03-01',
      });
      expect(noId.isNew, isTrue);
      expect(noId.toJson().containsKey('id'), isFalse);
      expect(Document.fromJson(invoiceJson()).isNew, isFalse);
    });

    test('edits are immutable and keep representations in sync', () {
      final d = Document.fromJson(invoiceJson());
      final e1 = d.withCell('goods', 0, 'qty', '3.000');
      expect(d.rows('goods')[0]['qty'], '2.000');
      expect(e1.rows('goods')[0]['qty'], '3.000');

      final e2 = e1.withHeaderValue('counterparty', betaId, repr: 'ТОВ «Бета»');
      expect(e2.header['counterparty'], betaId);
      expect(e2.header[r'counterparty$'], 'ТОВ «Бета»');
      expect(e1.header['counterparty'], alphaId);

      final cleared = e2.withHeaderValue('counterparty', null);
      expect(cleared.header[r'counterparty$'], isNull);

      final added = d.withRowInserted('goods', 0, {'qty': '1.000'});
      expect(added.rows('goods').map((r) => r['qty']), ['1.000', '2.000']);
      final moved = added.withRowMoved('goods', 0, 1);
      expect(moved.rows('goods').map((r) => r['qty']), ['2.000', '1.000']);
      expect(
        moved.withRowRemoved('goods', 0).rows('goods').single['qty'],
        '1.000',
      );
      expect(
        d.withRowInserted('services', 5, {'amount': '1'}).rows('services'),
        hasLength(1),
      );
      expect(() => d.withCell('goods', 9, 'qty', '1'), throwsRangeError);
    });
  });

  test('DocListItem', () {
    final i = DocListItem.fromJson({
      'id': 'd1',
      'type': 'trade.sales_invoice',
      'typeLabel': 'Реалізація',
      'number': 'РН-1',
      'date': '2026-03-15',
      'status': 'POSTED',
      'deletionMark': false,
      'total': '1440.00',
      r'counterparty$': 'ТОВ «Альфа»',
      'comment': 'x',
    });
    expect(i.status, DocStatus.posted);
    expect(i.counterparty, 'ТОВ «Альфа»');
    expect(i.total, '1440.00');
  });

  group('ReportResult', () {
    test('parses hierarchy, styles and drill targets', () {
      final r = ReportResult.fromJson(trialBalanceResult);
      expect(r.columns.map((c) => c.type), [
        FieldKind.string,
        FieldKind.amount,
        FieldKind.amount,
        FieldKind.amount,
        FieldKind.amount,
      ]);
      expect(r.rows, hasLength(2));
      expect(r.rows[0].style, ReportRowStyle.group);
      expect(r.rows[0].children.single.cells['account'], '281');
      final drill = r.rows[0].children.single.drill['turnDr'];
      expect(drill, isA<ReportDrill>());
      expect((drill! as ReportDrill).code, 'account_card');
      expect((drill as ReportDrill).params, {'account': '281'});
      expect(r.totals['closeDr'], '2640.00');
    });

    test('unknown drill kinds and malformed drills are ignored', () {
      final row = ReportRow.fromJson({
        'cells': {'a': '1'},
        'drill': {
          'a': {'kind': 'hologram'},
          'b': {'kind': 'DOCUMENT'},
          'c': 'nonsense',
          'd': {'kind': 'DOCUMENT', 'id': 'x1'},
          'e': {'kind': 'CATALOG', 'type': 'item', 'id': 'i1'},
        },
      });
      expect(row.drill.keys, ['d', 'e']);
      expect((row.drill['d']! as DocumentDrill).id, 'x1');
      expect((row.drill['e']! as CatalogDrill).type, 'item');
    });
  });

  test('Diagnostic', () {
    final d = Diagnostic.fromJson({
      'severity': 'WARNING',
      'code': 'overhead_base_zero',
      'message': 'База розподілу дорівнює нулю',
      'cause': 'Немає випуску',
      'fix': 'Перевірте документи випуску',
      'link': {'kind': 'DOCUMENT', 'id': 'd9'},
    });
    expect(d.severity, DiagnosticSeverity.warning);
    expect(d.severity.label, 'Попередження');
    expect((d.link! as DocumentDrill).id, 'd9');
    expect(
      Diagnostic.fromJson({'message': 'x'}).severity,
      DiagnosticSeverity.info,
    );
  });

  test('CatalogItem payload for catalog.save', () {
    final item = CatalogItem.fromJson(counterparties.first);
    expect(item.display, 'ТОВ «Альфа»');
    final json = item
        .copyWith(name: 'ТОВ «Альфа-Плюс»', parent: () => 'g1')
        .toJson();
    expect(json['id'], alphaId);
    expect(json['name'], 'ТОВ «Альфа-Плюс»');
    expect(json['parent'], 'g1');
    expect(asJsonMap(json['data'])['edrpou'], '30000001');
    final fresh = CatalogItem(name: 'Новий').toJson();
    expect(fresh.containsKey('id'), isFalse);
  });

  test('DocMovements, related tree and versions', () {
    final m = DocMovements.fromJson(movementsJson);
    expect(m.gl, hasLength(2));
    expect(m.gl[0].drSub, ['ТОВ «Альфа»', 'Договір № 5']);
    expect(m.gl[1].source, 'inventory.costing');
    expect(m.gl[1].qty, '2.000');
    final stock = m.registers.single;
    expect(stock.dims.map((d) => d.label), ['Склад', 'Номенклатура']);
    expect(stock.resources.map((r) => r.kind), ['QTY', 'AMOUNT']);
    expect(stock.columns, [
      'date',
      'sign',
      'lineNo',
      'source',
      'sourceLabel',
      r'warehouse$',
      r'item$',
      'qty',
      'amount',
    ]);
    expect(m.isEmpty, isFalse);

    final tree = RelatedForest.fromJson(relatedJson).roots.single;
    expect(tree.children.single.number, 'НБ-000004');

    final v = DocVersion.fromJson(versionsJson[1]);
    expect(v.actionLabel, 'Проведено');
    expect(v.status, DocStatus.posted);
  });

  test('SystemInfo and AccountMeta', () {
    final s = SystemInfo.fromJson({
      'version': '1.2',
      'modules': [
        {'code': 'engine', 'label': 'Ядро'},
        'vat',
      ],
      'today': '2026-03-20',
    });
    expect(s.modules.map((m) => m.label), ['Ядро', 'vat']);
    expect(s.modules.first.code, 'engine');
    final a = AccountMeta.fromJson({
      'code': '361',
      'name': 'Покупці',
      'kind': 'AP',
      'subconto': ['counterparty'],
    });
    expect(a.display, '361 Покупці');
    expect(a.subconto, ['counterparty']);
  });
}
