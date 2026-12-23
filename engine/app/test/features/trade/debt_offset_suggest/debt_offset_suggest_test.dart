import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/trade/trade_module.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'debt_offset_suggest_harness.dart';

const _offsetId = '0192f000-0000-7000-8000-0000000000e7';
const _saleContract = '0192f000-0000-7000-8000-00000000d0a1';
const _purchaseContract = '0192f000-0000-7000-8000-00000000d0a2';

final _offsetMeta = <String, Object?>{
  'code': 'trade.debt_offset',
  'label': 'Взаємозалік заборгованостей',
  'labelPlural': 'Взаємозаліки заборгованостей',
  'module': 'trade',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
      'required': true,
    },
    {
      'name': 'customerContract',
      'label': 'Договір з покупцем',
      'kind': 'REF',
      'refType': 'contract',
      'required': true,
    },
    {
      'name': 'supplierContract',
      'label': 'Договір з постачальником',
      'kind': 'REF',
      'refType': 'contract',
      'required': true,
    },
    {'name': 'amount', 'label': 'Сума заліку', 'kind': 'AMOUNT'},
  ],
  'tables': <Object?>[],
  'postable': true,
};

JsonMap _offset({Map<String, Object?> header = const {}}) => {
  'id': _offsetId,
  'type': 'trade.debt_offset',
  'org': orgId,
  'number': 'ВЗ-000001',
  'date': '2026-03-25',
  'status': 'DRAFT',
  'version': 1,
  'header': header,
  'tables': <String, Object?>{},
  'totals': <String, Object?>{},
};

FakeRpc _rpc(JsonMap doc) => standardRpc()
  ..onValue('meta.documentTypes', [...documentTypes, _offsetMeta])
  ..onValue('doc.get', doc)
  ..on('doc.recalculate', (p) {
    final d = asJsonMap(p['doc']);
    final amount = asJsonMap(d['header'])['amount']?.toString() ?? '0.00';
    return {
      ...d,
      'totals': {'total': amount},
    };
  });

void main() {
  testWidgets('«Підібрати суму заліку» fills both contracts and the largest '
      'mutual debt', (tester) async {
    final rpc =
        _rpc(
          _offset(
            header: {'counterparty': alphaId, r'counterparty$': 'ТОВ «Альфа»'},
          ),
        )..onValue('trade.debtOffset.calculate', {
          'customer': [
            {
              'contract': _saleContract,
              r'contract$': 'Договір поставки № 5',
              'debt': '14400.00',
            },
          ],
          'supplier': [
            {
              'contract': _purchaseContract,
              r'contract$': 'Договір закупівлі № 7',
              'debt': '9600.00',
            },
          ],
          // min(14 400.00, 9 600.00) = 9 600.00.
          'suggestion': {
            'customerContract': _saleContract,
            'supplierContract': _purchaseContract,
            'amount': '9600.00',
          },
        });
    final app = await pumpApp(tester, rpc, location: '/documents/$_offsetId');
    final form = app.documentForm;
    final dialog = await form.suggestOffset();
    expect(rpc.lastParams('trade.debtOffset.calculate'), {
      'org': orgId,
      'counterparty': alphaId,
      'date': '2026-03-25',
    });
    expect(dialog, showsText('14 400,00'));
    expect(app.screen, showsText('14 400,00'));
    expect(
      app.screen,
      showsText(
        'Найбільша сума заліку: 9 600,00 грн (Договір поставки № 5 ↔ '
        'Договір закупівлі № 7)',
      ),
    );
    await dialog.apply();

    final header = asJsonMap(
      asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['header'],
    );
    expect(header['customerContract'], _saleContract);
    expect(header[r'customerContract$'], 'Договір поставки № 5');
    expect(header['supplierContract'], _purchaseContract);
    expect(header['amount'], '9600.00');
    expect(form.field('supplierContract').text, 'Договір закупівлі № 7');
    expect(app.screen, showsText('Договір закупівлі № 7'));
    expect(rpc.count('doc.save'), 0); // filled, not saved
  });

  testWidgets('without mutual debts nothing is filled', (tester) async {
    final rpc =
        _rpc(
          _offset(
            header: {'counterparty': alphaId, r'counterparty$': 'ТОВ «Альфа»'},
          ),
        )..onValue('trade.debtOffset.calculate', {
          'customer': [
            {
              'contract': _saleContract,
              r'contract$': 'Договір поставки № 5',
              'debt': '14400.00',
            },
          ],
          'supplier': <Object?>[],
          'suggestion': null,
        });
    final app = await pumpApp(tester, rpc, location: '/documents/$_offsetId');
    final dialog = await app.documentForm.suggestOffset();
    expect(app.screen, showsText('Боргу перед постачальником немає'));
    expect(dialog.applyButton, isNotShown);
    expect(dialog.dismissButton.label, 'Закрити');
    await dialog.dismiss();
    expect(rpc.count('doc.recalculate'), 0);
  });

  testWidgets('the counterparty is needed first', (tester) async {
    final rpc = _rpc(_offset());
    final app = await pumpApp(tester, rpc, location: '/documents/$_offsetId');
    await app.documentForm.suggestOffsetButton.tap();
    expect(app.screen.snack.message, 'Спершу заповніть «Контрагент»');
    expect(app.screen, showsText('Спершу заповніть «Контрагент»'));
    expect(rpc.count('trade.debtOffset.calculate'), 0);
  });

  testWidgets('without the client module trade the offset has no '
      '«Підібрати суму заліку»', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(_offset()),
      location: '/documents/$_offsetId',
      modules: [
        for (final m in clientModules)
          if (!identical(m, tradeModule)) m,
      ],
    );
    expect(app.documentForm.mainButton, isShown);
    expect(app.documentForm.suggestOffsetButton, isNotShown);
  });
}
