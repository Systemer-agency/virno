import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/retail/z_report_file.dart';

/// The response of `retail.zReport.import` with `dryRun: true` for a file of
/// two reports and a repeat of the first (the server scenario
/// `retail/import-z-reports`: Z-1 100 + 50 = 150 posted; Z-5 90 ≠ 100 a draft;
/// the third repeats Z-1).
const _dryRun = {
  'dryRun': true,
  'result': {
    'created': [
      {
        'index': 1,
        'id': 'doc-2',
        'number': 'ЗРП-000002',
        'date': '2026-11-11',
        'prroFiscalNumber': '4000123456',
        'zFiscalNumber': 'Z-5',
        'status': 'DRAFT',
        'problems': [
          {
            'code': 'retail.z_report_not_posted',
            'message':
                'Сума рядків продажу (90,00) не дорівнює підсумку Z-звіту за '
                'формами оплати (100,00)',
          },
        ],
        'shiftNumber': 18,
        'cash': '100.00',
        'card': '0.00',
        'other': '0.00',
        'sales': '100.00',
        'returns': '0.00',
        'goods': 1,
        'returnGoods': 0,
        'goodsTotal': '90.00',
        'returnGoodsTotal': '0.00',
      },
      {
        'index': 0,
        'id': 'doc-1',
        'number': 'ЗРП-000001',
        'date': '2026-11-10',
        'prroFiscalNumber': '4000123456',
        'zFiscalNumber': 'Z-1',
        'status': 'POSTED',
        'shiftNumber': 17,
        'cash': '100.00',
        'card': '50.00',
        'other': '0.00',
        'sales': '150.00',
        'returns': '0.00',
        'goods': 2,
        'returnGoods': 0,
        'goodsTotal': '150.00',
        'returnGoodsTotal': '0.00',
      },
    ],
    'skipped': [
      {
        'index': 2,
        'prroFiscalNumber': '4000123456',
        'zFiscalNumber': 'Z-1',
        'reason': 'повторює Z-звіт № 1 цього файлу',
        'cash': '100.00',
        'card': '50.00',
        'other': '0.00',
        'sales': '150.00',
        'returns': '0.00',
        'goods': 2,
        'returnGoods': 0,
        'goodsTotal': '150.00',
        'returnGoodsTotal': '0.00',
      },
    ],
    'totals': {
      'reports': 3,
      'cash': '300.00',
      'card': '100.00',
      'other': '0.00',
      'sales': '400.00',
      'returns': '0.00',
    },
  },
  'changes': <Object?>[],
  'postings': <Object?>[],
};

void main() {
  test('the preview is the dry run of the server: the reports in the order '
      'of the file, their status and notes, the totals of the file', () {
    final p = ZPreview.fromJson(_dryRun);
    expect([for (final r in p.reports) r.index], [0, 1, 2]);
    final [first, draft, repeat] = p.reports;
    expect(first.status, DocStatus.posted);
    expect(first.notes, isEmpty);
    expect([first.cash, first.card, first.goods], ['100.00', '50.00', 2]);
    expect(first.shiftNumber, '17');
    expect(draft.status, DocStatus.draft);
    expect(draft.notes.single, contains('не дорівнює підсумку'));
    expect(repeat.status, isNull);
    expect(repeat.date, isNull);
    expect(repeat.notes, ['Буде пропущено: повторює Z-звіт № 1 цього файлу']);
    expect(p.noted, 2);
    expect(p.importsAny, isTrue);
    expect(
      [p.totals.reports, p.totals.cash, p.totals.card, p.totals.returns],
      [3, '300.00', '100.00', '0.00'],
    );
  });

  test('a file whose every report is skipped imports nothing', () {
    final p = ZPreview.fromJson({
      'result': {
        'created': <Object?>[],
        'skipped': [
          {'index': 0, 'zFiscalNumber': 'Z-1', 'reason': 'уже імпортовано'},
        ],
        'totals': {'reports': 1},
      },
    });
    expect(p.importsAny, isFalse);
    expect(p.noted, 1);
  });

  test('the bytes are read as UTF-8 text; what is no text is explained', () {
    expect(readZReportFile(Uint8List(0)).error, 'Файл порожній');
    expect(
      readZReportFile(Uint8List.fromList([0xff, 0xfe, 0x00])).error,
      contains('UTF-8'),
    );
    expect(
      readZReportFile(Uint8List(maxZFileBytes + 1)).error,
      contains('завеликий'),
    );
    // UTF-8 with BOM: the text goes to the server without the BOM, otherwise
    // unchanged.
    final bom = Uint8List.fromList([0xEF, 0xBB, 0xBF, ...utf8.encode('[{}]')]);
    final f = readZReportFile(bom);
    expect(f.ok, isTrue);
    expect(f.text, '[{}]');
    expect(pastedZReportFile('  ').error, 'Вставте JSON із Z-звітами');
    expect(pastedZReportFile('{"x":1}').ok, isTrue);
  });
}
