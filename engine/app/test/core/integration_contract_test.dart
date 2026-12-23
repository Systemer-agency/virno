// Client-side handling of contract details found by the API integration
// suite (integration_api/): period fields, document references, subconto
// kinds, system document types, ЄРПН data of documents.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/models/models.dart';

void main() {
  const kinds = {
    'counterparty': SubcontoKind(
      code: 'counterparty',
      label: 'Контрагенти',
      refType: 'counterparty',
    ),
    'settlement_document': SubcontoKind(
      code: 'settlement_document',
      label: 'Документи розрахунків',
    ),
  };

  group('period fields', () {
    test('wire kind and formatting', () {
      expect(fieldKindOf('PERIOD'), FieldKind.period);
      expect(FieldKind.period.wire, 'PERIOD');
      expect(FieldKind.period.isNumeric, isFalse);
      expect(Fmt.period('2026-03'), '03.2026');
      expect(Fmt.period('bad'), 'bad');
      expect(Fmt.period(null), '');
      expect(Fmt.byKind(FieldKind.period, '2026-11'), '11.2026');
    });

    test('typed input', () {
      final ref = DateTime(2026, 5, 10);
      expect(Fmt.parsePeriodInput('03.2026'), '2026-03');
      expect(Fmt.parsePeriodInput('3.2026'), '2026-03');
      expect(Fmt.parsePeriodInput('3/2027'), '2027-03');
      expect(Fmt.parsePeriodInput('2026-12'), '2026-12');
      expect(Fmt.parsePeriodInput('12.26'), '2026-12');
      expect(Fmt.parsePeriodInput('7', reference: ref), '2026-07');
      expect(Fmt.parsePeriodInput('13.2026'), isNull);
      expect(Fmt.parsePeriodInput('0.2026'), isNull);
      expect(Fmt.parsePeriodInput('березень'), isNull);
      expect(Fmt.parsePeriodInput('  '), isNull);
    });
  });

  group('references', () {
    test('document references by refKind or the `document` type', () {
      final sale = FieldMeta.fromJson({
        'name': 'sale',
        'label': 'Реалізація',
        'kind': 'REF',
        'refType': 'trade.sales_invoice',
        'refKind': 'DOCUMENT',
      });
      expect(sale.isDocumentRef, isTrue);
      expect(FieldMeta.fromJson(sale.toJson()).refKind, RefKind.document);
      const any = FieldMeta(
        name: 'doc',
        label: 'Документ',
        kind: FieldKind.ref,
        refType: 'document',
      );
      expect(any.isDocumentRef, isTrue);
      const item = FieldMeta(
        name: 'item',
        label: 'Номенклатура',
        kind: FieldKind.ref,
        refType: 'item',
      );
      expect(item.isDocumentRef, isFalse);
    });

    test('subconto kinds map codes to catalogs or documents', () {
      const f = FieldMeta(
        name: 'drSub1',
        label: 'Субконто 1',
        kind: FieldKind.ref,
        subcontoOf: SubcontoOf(accountField: 'dr', index: 1),
      );
      final accounts = {
        '361': const AccountMeta(
          code: '361',
          name: 'Розрахунки з покупцями',
          subconto: ['counterparty', 'settlement_document'],
        ),
      };
      expect(
        f.resolveFor({'dr': '361'}, accounts, kinds).refType,
        'counterparty',
      );
      const second = FieldMeta(
        name: 'drSub2',
        label: 'Субконто 2',
        kind: FieldKind.ref,
        subcontoOf: SubcontoOf(accountField: 'dr', index: 2),
      );
      final doc = second.resolveFor({'dr': '361'}, accounts, kinds);
      expect(doc.isDocumentRef, isTrue);
      expect(doc.refType, FieldMeta.anyDocumentRef);
      expect(doc.readOnly, isFalse);
    });

    test('refTypeOf follows the chosen subconto kind', () {
      final value = FieldMeta.fromJson({
        'name': 'value',
        'label': 'Значення',
        'kind': 'REF',
        'refTypeOf': 'kind',
      });
      expect(value.isDependent, isTrue);
      expect(FieldMeta.fromJson(value.toJson()).refTypeOf, 'kind');
      expect(value.resolveFor({}, const {}, kinds).readOnly, isTrue);
      expect(
        value.resolveFor({'kind': 'counterparty'}, const {}, kinds).refType,
        'counterparty',
      );
      expect(
        value
            .resolveFor({'kind': 'settlement_document'}, const {}, kinds)
            .isDocumentRef,
        isTrue,
      );
      const kind = FieldMeta(name: 'kind', label: 'Вид', kind: FieldKind.enum_);
      const account = FieldMeta(
        name: 'account',
        label: 'Рахунок',
        kind: FieldKind.account,
      );
      const sub = FieldMeta(
        name: 'sub1',
        label: 'Субконто',
        kind: FieldKind.ref,
        subcontoOf: SubcontoOf(accountField: 'account', index: 1),
      );
      final fields = [kind, value, account, sub];
      expect(FieldMeta.dependentsOf(fields, 'kind').map((f) => f.name), [
        'value',
      ]);
      expect(FieldMeta.dependentsOf(fields, 'account').map((f) => f.name), [
        'sub1',
      ]);
    });
  });

  test('metadata extras: system types, prefixes, leaf accounts, modules', () {
    final closing = DocumentTypeMeta.fromJson({
      'code': 'month_closing',
      'label': 'Закриття місяця',
      'system': true,
      'numberPrefix': 'ЗМ-',
    });
    expect(closing.system, isTrue);
    expect(closing.editable, isFalse);
    expect(closing.numberPrefix, 'ЗМ-');
    expect(DocumentTypeMeta.fromJson({'code': 'x'}).editable, isTrue);
    expect(
      AccountMeta.fromJson({'code': '36', 'isLeaf': false}).isLeaf,
      isFalse,
    );
    expect(AccountMeta.fromJson({'code': '361'}).isLeaf, isTrue);
    expect(
      CatalogTypeMeta.fromJson({'code': 'employee', 'module': 'payroll'})
          .module,
      'payroll',
    );
    final kind = SubcontoKind.fromJson({
      'code': 'settlement_document',
      'label': 'Документи розрахунків',
      'refType': null,
    });
    expect(kind.refType, isNull);
  });
}
