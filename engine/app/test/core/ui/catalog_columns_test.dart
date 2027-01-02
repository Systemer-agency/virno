import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/catalog_columns.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';

import '../../support/fixtures.dart';

final _taxOffice = CatalogTypeMeta.fromJson({
  'code': 'tax_office',
  'label': 'Податкова інспекція',
  'labelPlural': 'Податкові інспекції',
  'fields': [
    {
      'name': 'cReg',
      'label': 'Код області (C_REG)',
      'kind': 'INT',
      'required': true,
      'summary': true,
    },
    {
      'name': 'cRaj',
      'label': 'Код району (C_RAJ)',
      'kind': 'INT',
      'required': true,
      'summary': true,
    },
    {
      'name': 'tSti',
      'label': 'Тип органу (T_STI)',
      'kind': 'INT',
      'summary': true,
    },
    {
      'name': 'regionName',
      'label': 'Область',
      'kind': 'STRING',
      'summary': true,
    },
    {'name': 'districtName', 'label': 'Район', 'kind': 'STRING'},
  ],
});

void main() {
  test('tax offices: the codes are measured, «Назва» takes the room', () {
    final cols = catalogColumns(_taxOffice);
    expect(cols.map((c) => c.label), [
      'Код',
      'Назва',
      'C_REG',
      'C_RAJ',
      'T_STI',
      'Область',
    ]);
    expect(cols.map((c) => c.id), [
      'code',
      'name',
      'cReg',
      'cRaj',
      'tSti',
      'regionName',
    ]);
    expect(cols.map((c) => c.role), [
      ColumnRole.code,
      ColumnRole.name,
      ColumnRole.amount,
      ColumnRole.amount,
      ColumnRole.amount,
      ColumnRole.text,
    ]);
    expect(cols[1].flex, 3);
  });

  test('the columns are the summary fields in the order of the model, '
      'whatever their kind', () {
    final meta = CatalogTypeMeta.fromJson({
      'code': 'note',
      'label': 'Нотатка',
      'labelPlural': 'Нотатки',
      'fields': [
        {'name': 'text', 'label': 'Текст', 'kind': 'TEXT', 'summary': true},
        {'name': 'flag', 'label': 'Позначка', 'kind': 'BOOL'},
        {'name': 'date', 'label': 'Дата', 'kind': 'DATE', 'summary': true},
      ],
    });
    expect(catalogColumns(meta).map((c) => c.label), [
      'Код',
      'Назва',
      'Текст',
      'Дата',
    ]);
  });

  test('every attribute column sorts the whole catalog on the server, '
      'a key of search or not, a reference too', () {
    final meta = CatalogTypeMeta.fromJson({
      'code': 'partner',
      'label': 'Партнер',
      'labelPlural': 'Партнери',
      'fields': [
        {
          'name': 'edrpou',
          'label': 'ЄДРПОУ',
          'kind': 'STRING',
          'summary': true,
          'key': true,
        },
        {
          'name': 'phone',
          'label': 'Телефон',
          'kind': 'STRING',
          'summary': true,
        },
        {
          'name': 'region',
          'label': 'Регіон',
          'kind': 'REF',
          'refType': 'region',
          'summary': true,
          'key': true,
        },
      ],
    });
    final keys = {for (final c in catalogColumns(meta)) c.id: c.sortKey};
    expect(keys, {
      'code': 'code',
      'name': 'name',
      'edrpou': 'edrpou',
      'phone': 'phone',
      'region': 'region',
    });
  });

  test('codes of the program (internalCodes) have no «Код» column', () {
    final meta = CatalogTypeMeta.fromJson({
      'code': 'expense_item',
      'label': 'Стаття витрат',
      'labelPlural': 'Статті витрат',
      'internalCodes': true,
      'fields': [
        {
          'name': 'account',
          'label': 'Рахунок витрат',
          'kind': 'ACCOUNT',
          'summary': true,
        },
      ],
    });
    expect(catalogColumns(meta).map((c) => c.label), [
      'Назва',
      'Рахунок витрат',
    ]);
  });

  test('a predefined item of a catalog of ordinary codes («Неплатник») shows '
      'no code of the program', () {
    final code = catalogColumns(CatalogTypeMeta.fromJson(catalogTypes.first))
        .firstWhere((c) => c.id == 'code');
    CatalogItem item(JsonMap json) =>
        CatalogItem.fromJson({'id': 'c1', 'name': 'Неплатник', ...json});
    expect(
      code.value(item({'code': 'retail_nonpayer', 'internalCode': true})),
      '',
    );
    expect(code.value(item({'code': '00012'})), '00012');
  });

  test('a long attribute (IBAN) shares the width with «Назва», a code is '
      'measured', () {
    final json = catalogTypes[1];
    final meta = CatalogTypeMeta.fromJson({
      ...json,
      'fields': [
        for (final f in json['fields']! as List<Object?>)
          {...f! as Map<String, Object?>, 'summary': true},
      ],
    });
    final cols = {for (final c in catalogColumns(meta)) c.label: c};
    expect(cols['IBAN']!.role, ColumnRole.text);
    expect(cols['ЄДРПОУ / РНОКПП']!.role, ColumnRole.code);
    expect(cols['Платник ПДВ']!.role, ColumnRole.code);
    expect(cols['Назва']!.flex, 3);
  });

  test('the search hint names what the type is searched by', () {
    final meta = CatalogTypeMeta.fromJson({
      ...catalogTypes[1],
      'searchBy': ['code', 'name', 'edrpou'],
    });
    expect(catalogSearchHint(meta), 'Код, назва, ЄДРПОУ / РНОКПП');
    expect(catalogSearchHint(null), 'Код, назва');
    // A short list of fields is shown whole.
    expect(catalogSearchShortHint(meta), 'Код, назва, ЄДРПОУ / РНОКПП');
    expect(catalogSearchShortHint(null), 'Код, назва');
    // A long one names the first two and says there are more.
    final many = CatalogTypeMeta.fromJson({
      ...catalogTypes[1],
      'searchBy': ['code', 'name', 'edrpou', 'iban', 'address'],
    });
    expect(
      catalogSearchHint(many),
      'Код, назва, ЄДРПОУ / РНОКПП, IBAN, Адреса',
    );
    expect(catalogSearchShortHint(many), 'Код, назва та інше');
  });
}
