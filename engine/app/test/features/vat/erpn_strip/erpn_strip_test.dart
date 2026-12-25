// The ЄРПН strip of a tax invoice or adjustment (`extra.erpn`): `vat` adds it
// to the document form of every type, after the notes of the lock and before
// the state in the books.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/vat/vat_module.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../documents/document_form_page/document_integration_fixes_test.dart'
    show taxId, taxJson, taxMeta;
import 'erpn_strip_harness.dart';

FakeRpc _rpc({
  String erpn = 'NOT_SUBMITTED',
  int? daysLeft = 26,
  bool buyerRegisters = false,
  JsonMap? businessState,
  JsonMap penalty = const {},
}) => standardRpc()
  ..onValue('meta.documentTypes', [...documentTypes, taxMeta])
  ..onValue('doc.get', () {
    final doc = taxJson(
      erpn,
      daysLeft: daysLeft,
      buyerRegisters: buyerRegisters,
    );
    final extra = doc['extra']! as JsonMap;
    return {
      ...doc,
      'extra': {
        ...extra,
        'erpn': {...extra['erpn']! as JsonMap, ...penalty},
      },
      'businessState': ?businessState,
    };
  }());

void main() {
  testWidgets('tax invoices show their ЄРПН state', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents/$taxId');
    final strip = app.documentForm.erpnStrip;
    expect(strip, isShown);
    expect(
      strip,
      showsTextContaining(
        'ЄРПН: Не подано на реєстрацію · граничний строк реєстрації '
        '15.04.2026 · залишилось 26 дн.',
      ),
    );
  });

  testWidgets(
    'an adjustment the buyer registers, not sent yet: no deadline of its date, the one if sent today',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(daysLeft: 18, buyerRegisters: true),
        location: '/documents/$taxId',
      );
      final strip = app.documentForm.erpnStrip;
      expect(
        strip,
        showsTextContaining(
          'ЄРПН: Не подано на реєстрацію · реєструє покупець після отримання '
          'РК: якщо надіслати сьогодні — до 15.04.2026',
        ),
      );
      expect(strip, hidesTextContaining('граничний строк'));
      expect(strip, hidesTextContaining('залишилось'));
    },
  );

  testWidgets(
    'a deadline already past without a penalty is not «залишилось -N дн.»',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(erpn: 'AWAITING_BUYER', daysLeft: -5, buyerRegisters: true),
        location: '/documents/$taxId',
      );
      final strip = app.documentForm.erpnStrip;
      expect(
        strip,
        showsTextContaining(
          'реєструє покупець до 15.04.2026 · строк покупця минув 5 дн. тому',
        ),
      );
      expect(strip, hidesTextContaining('-5'));
    },
  );

  testWidgets('a late invoice that may be fined by the scale from the VAT: '
      'both sums', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(
        daysLeft: -21,
        penalty: {
          'daysLate': 21,
          'penalty': '1020.00',
          'penaltyByScale': '5000.00',
        },
      ),
      location: '/documents/$taxId',
    );
    expect(
      app.documentForm.erpnStrip,
      showsTextContaining(
        'штраф 1\u00a0020,00 грн (за шкалою від суми ПДВ — 5\u00a0000,00 грн)',
      ),
    );
  });

  testWidgets('registered tax invoices show the registration number', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(erpn: 'REGISTERED'),
      location: '/documents/$taxId',
    );
    expect(
      app.screen,
      showsTextContaining(
        'ЄРПН: Зареєстровано · реєстраційний № 9000000007 від 28.03.2026',
      ),
    );
    expect(app.screen, hidesTextContaining('граничний строк'));
  });

  testWidgets('the strip stands before the state in the books, as it did in '
      'the form', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(
        businessState: {
          'code': 'UNCONFIRMED',
          'label': 'Не підтверджена обліковими даними',
          'outcome': 'WARNING',
        },
      ),
      location: '/documents/$taxId',
    );
    final texts = app.documentForm.bannerTexts;
    final erpn = texts.indexWhere((t) => t.startsWith('ЄРПН: '));
    final state = texts.indexWhere(
      (t) => t.startsWith('Не підтверджена обліковими даними'),
    );
    expect(erpn, isNonNegative);
    expect(state, greaterThan(erpn));
  });

  testWidgets('without the client module vat the form has no ЄРПН strip', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$taxId',
      modules: [
        for (final m in clientModules)
          if (!identical(m, vatModule)) m,
      ],
    );
    expect(app.screen, showsText('Податкова накладна'));
    expect(app.documentForm.erpnStrip, isNotShown);
    expect(app.screen, hidesTextContaining('ЄРПН:'));
  });

  testWidgets('a tax invoice form opens its ЄРПН receipts', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, taxMeta])
      ..onValue('doc.get', taxJson('REGISTERED'))
      ..onValue('vat.erpnReceipt.list', [
        {
          'date': '2026-03-20',
          'action': 'SUBMIT',
          'status': 'SUSPENDED',
          'statusLabel': 'Реєстрацію зупинено',
          'reason': 'Коди 8703239013 відсутні в таблиці даних платника',
        },
        {
          'date': '2026-03-28',
          'action': 'EXPLAIN',
          'status': 'REGISTERED',
          'statusLabel': 'Зареєстровано',
          'reason': 'Зареєстровано за рішенням комісії',
        },
      ]);
    final app = await pumpApp(tester, rpc, location: '/documents/$taxId');
    final dialog = await app.documentForm.openErpnReceipts();
    expect(rpc.lastParams('vat.erpnReceipt.list'), {'id': taxId});
    expect(dialog, isShown);
    expect(dialog.title, 'Квитанції ЄРПН: Податкова накладна ПН-000007');
    expect(
      app.screen,
      showsText('Квитанції ЄРПН: Податкова накладна ПН-000007'),
    );
    expect(app.screen, showsTextContaining('Реєстрацію зупинено'));
    expect(
      app.screen,
      showsTextContaining('Зареєстровано за рішенням комісії'),
    );
    expect(app.screen, showsText('28.03.2026'));
  });
}
