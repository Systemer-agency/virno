// VAT corrections in the client: the warning above a VAT return whose books
// changed after it was filed (`vat.correctionPlan.get` says what to file), the
// new «Уточнюючий розрахунок з ПДВ» it opens and the strip of that document,
// and the block «Від'ємне значення» (lines 20.1, 20.2), saved by Ctrl+S, with
// the 1001 field errors at their fields.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/features/vat/vat_filed_banner.dart';
import 'package:oblik/features/vat/vat_models.dart';
import 'package:oblik/features/vat/vat_page/vat_return_settings_block.dart';

import '../../../core/ui/fields/field_editor/field_editor_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';
import 'vat_declaration_harness.dart';

const nbsp = '\u00a0';
const taxId = '0192f000-0000-7000-8000-000000000c01';
const bankId = '0192f000-0000-7000-8000-000000000c02';

final vatCorrectionMeta = <String, Object?>{
  'code': 'vat.correction',
  'label': 'Уточнюючий розрахунок з ПДВ',
  'labelPlural': 'Уточнюючі розрахунки з ПДВ',
  'module': 'vat',
  'fields': [
    {
      'name': 'period',
      'label': 'Період, що уточнюється',
      'kind': 'PERIOD',
      'required': true,
    },
    {
      'name': 'carryMode',
      'label': 'Різниця рядка 21',
      'kind': 'ENUM',
      'readOnly': true,
      'enumValues': [
        {'value': 'NONE', 'label': 'Рядок 21 не змінюється'},
        {
          'value': 'CHAIN',
          'label':
              'Ланцюжок: уточнюючі розрахунки за наступні періоди (розд. VI '
              'п. 6 Порядку № 21)',
        },
        {
          'value': 'ROUTED',
          'label': 'Різниця рядка 21 — у рядок 16.2 декларації місяця подання',
        },
      ],
    },
    {
      'name': 'underpayment',
      'label': 'Недоплата',
      'kind': 'AMOUNT',
      'readOnly': true,
    },
    {
      'name': 'penalty',
      'label': 'Штраф (рядок 18.1)',
      'kind': 'AMOUNT',
      'readOnly': true,
    },
  ],
  'tables': [
    {
      'name': 'lines',
      'label': 'Рядки декларації',
      'fields': [
        {'name': 'code', 'label': 'Код рядка', 'kind': 'STRING'},
        {'name': 'vatDiff', 'label': 'Різниця', 'kind': 'AMOUNT'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
};

/// A draft of `doc.new`: the date is the server's (the day of filing).
JsonMap correctionDraft() => {
  'id': draftId,
  'type': 'vat.correction',
  'org': orgId,
  'number': '',
  'date': '2026-04-25',
  'seq': 0,
  'status': 'DRAFT',
  'deletionMark': false,
  'version': 0,
  'typeLabel': 'Уточнюючий розрахунок з ПДВ',
  'basedOn': null,
  'comment': '',
  'header': <String, Object?>{},
  'tables': {'lines': <JsonMap>[]},
  'totals': <String, Object?>{},
};

/// `doc.recalculate` of the March 2026 calculation: line 18 +2 000, no fine
/// thanks to the martial-law relief, and the carry of line 21 changes April.
JsonMap recalcCorrection(JsonMap doc) {
  final header = {...asJsonMap(doc['header'])};
  if (header['period'] == '2026-03') {
    header.addAll({
      'carryMode': 'CHAIN',
      'affectedPeriods': '2026-04',
      'underpayment': '2000.00',
      'overpayment': '0.00',
      'penaltyRate': '0',
      'penalty': '0.00',
      'penaltyNote':
          'Штраф не застосовується: самостійне виправлення під час воєнного '
          'стану (пп. 69.38 підрозд. 10 розд. XX ПКУ)',
    });
  }
  return {...doc, 'header': header};
}

/// The return of March 2026: filed, then line 1.1 and line 18 grew.
JsonMap declaration({
  bool differs = true,
  String r19 = '0.00',
  String r20 = '0.00',
  String r201 = '0.00',
  String refundAvailable = '0.00',
  JsonMap? settings,
}) => {
  'periodLabel': 'березень 2026 року',
  'reportPeriod': '2026-03',
  'filingDeadline': '2026-04-20',
  'paymentDeadline': '2026-04-30',
  'lines': [
    {
      'code': '1.1',
      'label': 'Операції за ставкою 20 %',
      'base': '20000.00',
      'vat': '4000.00',
    },
    {'code': '18', 'label': 'Сума ПДВ до сплати', 'vat': '2000.00'},
    {'code': '19', 'label': 'Від\'ємне значення', 'vat': r19},
    {'code': '20', 'label': 'У межах суми п. 200¹.3', 'vat': r20},
    {'code': '20.1', 'label': 'У погашення боргу', 'vat': r201},
  ],
  'payable': '2000.00',
  'refundable': '0.00',
  'refundAvailable': refundAvailable,
  'xml': '<DECLAR/>',
  'notes': <Object?>[],
  'filed': {
    'source': 'DECLARATION',
    'fileName': 'J0200126_03.XML',
    'state': 'ORIGINAL',
    'filedAt': '2026-04-15',
    'differs': differs,
    'diff': differs
        ? [
            {
              'code': '1.1',
              'baseBefore': '10000.00',
              'baseAfter': '20000.00',
              'vatBefore': '2000.00',
              'vatAfter': '4000.00',
              'delta': '2000.00',
            },
            {
              'code': '18',
              'baseBefore': '0.00',
              'baseAfter': '0.00',
              'vatBefore': '0.00',
              'vatAfter': '2000.00',
              'delta': '2000.00',
            },
          ]
        : <JsonMap>[],
  },
  'd2': <Object?>[],
  'routedCorrections': <Object?>[],
  'settings':
      settings ??
      {
        'taxDebt': '0.00',
        'refundToAccount': '0.00',
        'refundPayments': <Object?>[],
      },
};

FakeRpc correctionRpc({String action = 'CORRECTION'}) {
  final rpc = standardRpc()
    ..onValue('meta.documentTypes', [...documentTypes, vatCorrectionMeta])
    ..onValue('vat.declaration.get', declaration())
    ..on(
      'vat.correctionPlan.get',
      (p) => {
        'period': p['period'],
        'action': action,
        'carryMode': 'CHAIN',
        'affectedPeriods': ['2026-04'],
        'notes': <Object?>[],
      },
    )
    ..on('doc.new', (_) => correctionDraft())
    ..on('doc.recalculate', (p) => recalcCorrection(asJsonMap(p['doc'])));
  return rpc;
}

/// The tab «Декларація» of the VAT page and its harness.
Future<(TestApp, VatDeclarationViewHarness)> _pumpDeclaration(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await pumpApp(tester, rpc, location: '/vat?tab=declaration');
  return (app, app.harness(VatDeclarationViewHarness.kind));
}

void main() {
  group('the diff of a filed return', () {
    VatFiledInfo filed(List<VatLineDiff> diff) => VatFiledInfo(
      source: VatFiledSource.declaration,
      fileName: 'J0200126_09.XML',
      state: ReturnState.original,
      filedAt: '2026-10-20',
      differs: true,
      diff: diff,
    );

    test('names the key lines first, with the sign of the change', () {
      final f = filed(const [
        VatLineDiff(
          code: '1.1',
          baseBefore: '100.00',
          baseAfter: '200.00',
          delta: '100.00',
        ),
        VatLineDiff(
          code: '9',
          vatBefore: '20.00',
          vatAfter: '40.00',
          delta: '20.00',
        ),
        VatLineDiff(
          code: '21',
          vatBefore: '500.00',
          vatAfter: '0.00',
          delta: '-500.00',
        ),
        VatLineDiff(
          code: '18',
          vatBefore: '0.00',
          vatAfter: '2000.00',
          delta: '2000.00',
        ),
      ]);
      // The change of each line comes from the server (`delta`): 18 +2 000, 21
      // −500, then 1.1 and 9, which is one line too many.
      expect(
        vatFiledDiffText(f),
        'р. 18 +2${nbsp}000,00, р. 21 −500,00, р. 1.1 +100,00, і ще 1',
      );
      expect(
        vatFiledBannerText(Period(2026, 9), f),
        startsWith(
          'Дані за вересень 2026 змінилися після подання 20.10.2026: '
          'р. 18 +2${nbsp}000,00',
        ),
      );
    });

    test('lines that did not change are left out', () {
      final f = filed(const [
        VatLineDiff(
          code: '17',
          vatBefore: '5.00',
          vatAfter: '5.00',
          delta: '0.00',
        ),
      ]);
      expect(vatFiledDiffText(f), '');
      expect(
        vatFiledBannerText(Period(2026, 9), f),
        'Дані за вересень 2026 змінилися після подання 20.10.2026.',
      );
    });

    test('a signed amount uses the minus sign', () {
      expect(signedAmount(Decimal.parse('-1500.5')), '−1${nbsp}500,50');
      expect(signedAmount(Decimal.zero), '+0,00');
    });
  });

  group('«Від\'ємне значення» settings', () {
    test('the block is shown for a negative value or saved settings', () {
      VatDeclaration d({String r19 = '0.00', JsonMap? settings}) =>
          VatDeclaration.fromJson(declaration(r19: r19, settings: settings));
      expect(showsReturnSettings(d()), isFalse);
      expect(showsReturnSettings(d(r19: '10.00')), isTrue);
      expect(showsReturnSettings(d(settings: {'taxDebt': '100.00'})), isTrue);
    });

    test('row errors of 1001 are named by the column', () {
      const error = RpcException(
        code: RpcErrorCode.validation,
        message: 'Перевірте поля',
        data: {
          'messages': [
            {'field': 'refundPayments[1].amount', 'message': 'Більше нуля'},
            {'field': 'refundPayments[1].tax', 'message': 'Вкажіть податок'},
            {'field': 'taxDebt', 'message': 'Не від\'ємна'},
          ],
        },
      );
      final errors = returnSettingsErrors(error);
      expect(errors['taxDebt'], 'Не від\'ємна');
      expect(refundPaymentErrors(errors, 0), isEmpty);
      expect(refundPaymentErrors(errors, 1), [
        'Податок: Вкажіть податок',
        'Сума: Більше нуля',
      ]);
    });
  });

  group('Декларація', () {
    testWidgets('a changed filed return offers a clarifying calculation that '
        'opens with the period and shows what it comes to', (tester) async {
      final rpc = correctionRpc();
      final (app, declaration) = await _pumpDeclaration(tester, rpc);
      expect(rpc.lastParams('vat.correctionPlan.get'), {
        'org': orgId,
        'period': '2026-03',
      });
      final banner = declaration.filedBanner;
      expect(banner, isShown);
      expect(
        banner,
        showsTextContaining(
          'Дані за березень 2026 змінилися після подання '
          '15.04.2026: р. 18 +2${nbsp}000,00, р. 1.1 +2${nbsp}000,00',
        ),
      );
      expect(banner.newReturnButton, isNotShown);
      // Line 19 is 0 and nothing was saved, so there is no «Від'ємне значення»
      // block.
      expect(declaration.settings.card, isNotShown);

      await banner.correctionButton.tap();
      // The server dates the draft (no `date`), the period comes from the
      // return and the calculation is computed before the form opens.
      expect(rpc.lastParams('doc.new'), {
        'type': 'vat.correction',
        'org': orgId,
      });
      final recalc = rpc.lastParams('doc.recalculate');
      expect(asJsonMap(recalc['doc'])['header'], {'period': '2026-03'});
      expect(recalc['changed'], ['period']);
      expect(app.location, '/documents/new/vat.correction');

      final strip = app.screen.vatCorrectionStrip;
      expect(strip, isShown);
      expect(
        strip,
        showsText('Недоплата 2${nbsp}000,00 грн · штраф 0,00 грн (0 %)'),
      );
      expect(
        strip,
        showsText('• Потрібні уточнюючі розрахунки за: квітень 2026'),
      );

      // «Створити»: a calculation for the first period of the chain.
      await strip.createNextButton.tap();
      expect(asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['header'], {
        'period': '2026-04',
      });
      expect(rpc.count('doc.new'), 2);
    });

    testWidgets('before the deadline the warning offers «Звітна нова», which '
        'opens the package as «звітний новий»', (tester) async {
      final rpc = correctionRpc(action: 'NEW')
        ..onValue('regforms.form.list', [
          {
            'code': 'J0200126',
            'title': 'Податкова декларація з податку на додану вартість',
            'module': 'vat',
            'norm': 'наказ МФУ № 21',
            'periodKinds': ['MONTH'],
            'validFrom': '2024-10',
            'states': ['ORIGINAL', 'NEW'],
            'annexes': <Object?>[],
            'linked': <Object?>[],
          },
        ])
        ..onValue('regforms.submission.list', <Object?>[])
        ..on(
          'regforms.preview',
          (p) => {
            'form': 'J0200126',
            'title': 'Податкова декларація з податку на додану вартість',
            'period': '2026-03',
            'periodLabel': 'березень 2026',
            'state': p['state'],
            'cDocType': 0,
            'ok': true,
            'files': <Object?>[],
            'issues': <Object?>[],
          },
        );
      final (app, declaration) = await _pumpDeclaration(tester, rpc);
      expect(declaration.filedBanner.correctionButton, isNotShown);
      await declaration.filedBanner.newReturnButton.tap();
      expect(
        app.location,
        '/regforms?module=vat&form=J0200126&period=2026-03&state=NEW',
      );
      expect(rpc.lastParams('regforms.preview')['state'], 'NEW');
      // The panel warns as well; there «Звітна нова» is the state itself.
      expect(app.screen.vatFiledBanner, isShown);
    });

    testWidgets('without «Створення» of the clarifying calculation its '
        'button is disabled with the reason of the server', (tester) async {
      final noCreate = refusalOf(
        'Створення',
        'для документів «Уточнюючий розрахунок з ПДВ»',
      );
      final rpc = correctionRpc()
        ..on('doc.list', (p) {
          final types = p['types'];
          final list = page(const []);
          return types is List && types.contains(vatCorrectionType)
              ? createRefused(list, noCreate)
              : list;
        });
      final (_, declaration) = await _pumpDeclaration(tester, rpc);
      final banner = declaration.filedBanner;
      expect(banner.correctionButton.isEnabled, isFalse);
      expect(banner.correctionButton.tooltip, noCreate);
      expect(rpc.count('doc.new'), 0);
    });

    testWidgets('a plan with nothing to file leaves the warning without a '
        'button; an unchanged return has no warning', (tester) async {
      final rpc = correctionRpc(action: 'NONE');
      final (app, view) = await _pumpDeclaration(tester, rpc);
      final banner = view.filedBanner;
      expect(banner, isShown);
      expect(banner.correctionButton, isNotShown);
      expect(banner.newReturnButton, isNotShown);

      rpc.onValue('vat.declaration.get', declaration(differs: false));
      await view.refreshButton.tap();
      expect(app.screen.vatFiledBanner, isNotShown);
    });
  });

  group('Від\'ємне значення', () {
    FakeRpc settingsRpc({JsonMap? stored}) {
      final rpc = correctionRpc()
        ..onValue(
          'vat.declaration.get',
          declaration(
            differs: false,
            r19: '5000.00',
            r20: '5000.00',
            r201: '1200.00',
            refundAvailable: '3800.00',
          ),
        )
        ..onValue(
          'vat.declarationSettings.get',
          stored ??
              {
                'taxDebt': '0.00',
                'refundToAccount': '0.00',
                'refundPayments': <Object?>[],
              },
        )
        ..on('vat.declarationSettings.set', (p) => {...p}..remove('org'))
        ..on(
          'catalog.get',
          (p) => {
            'id': p['id'],
            'code': '1',
            'name': p['type'] == 'tax' ? 'Податок на прибуток' : 'Поточний',
            'isGroup': false,
            'parent': null,
            'deletionMark': false,
            'data': <String, Object?>{},
          },
        );
      return rpc;
    }

    testWidgets('loads the settings, Ctrl+S saves them and reloads the return '
        'without a page reload', (tester) async {
      final rpc = settingsRpc();
      final (app, declaration) = await _pumpDeclaration(tester, rpc);
      final settings = declaration.settings;
      expect(settings.card, isShown);
      expect(rpc.lastParams('vat.declarationSettings.get'), {
        'org': orgId,
        'period': '2026-03',
      });
      // The lines and the difference are the server's (`refundAvailable`).
      expect(
        settings,
        showsText(
          'Доступно до відшкодування: р. 20 − р. 20.1 = 5${nbsp}000,00 − '
          '1${nbsp}200,00 = 3${nbsp}800,00 грн',
        ),
      );
      expect(settings, showsTextContaining('п. 200.4 «б» ПКУ'));

      await settings.field('taxDebt').enterText('1200');
      expect(settings.dirtyMark, isShown);
      final before = rpc.count('vat.declaration.get');
      await settings.keys.save();
      expect(rpc.lastParams('vat.declarationSettings.set'), {
        'org': orgId,
        'period': '2026-03',
        'taxDebt': Fmt.normalizeNumberInput('1200', FieldKind.amount),
        'refundPayments': <Object?>[],
      });
      expect(app.screen, showsText('Налаштування декларації записано'));
      expect(rpc.count('vat.declaration.get'), before + 1);
      expect(settings.dirtyMark, isNotShown);
    });

    testWidgets('without the right the settings only read: the fields are '
        'read-only and «Записати» says why', (tester) async {
      final noRun = refusalOf('Запуск', 'обробки «Декларація з ПДВ»');
      final rpc = settingsRpc();
      refuseMethods(rpc, {'vat.declarationSettings.set': noRun});
      final (_, declaration) = await _pumpDeclaration(tester, rpc);
      final settings = declaration.settings;
      expect(settings.card, isShown);
      expect(settings.field('taxDebt').isReadOnly, isTrue);
      expect(settings.saveButton.isEnabled, isFalse);
      expect(settings.saveButton.tooltip, contains(noRun));
      expect(rpc.count('vat.declarationSettings.set'), 0);
    });

    testWidgets('the bank account picker lists the current accounts of the '
        'organization', (tester) async {
      final rpc = settingsRpc()
        ..onValue('meta.catalogTypes', [
          ...catalogTypes,
          {
            'code': 'bank_account',
            'label': 'Банківський рахунок',
            'labelPlural': 'Банківські рахунки',
            'hierarchical': false,
            'orgScoped': true,
            'fields': <JsonMap>[],
          },
        ]);
      final (_, declaration) = await _pumpDeclaration(tester, rpc);
      await declaration.settings.field('refundBankAccount').openPicker();
      final list = rpc.lastParams('catalog.list');
      expect(list['type'], 'bank_account');
      expect(list['org'], orgId);
      expect(list['dataIn'], {
        'kind': ['CURRENT'],
      });
    });

    testWidgets('payments in other taxes: a row is added with Enter, copied '
        'with F9 and removed with Del; 1001 errors show at the fields and '
        'rows', (tester) async {
      final rpc = settingsRpc(
        stored: {
          'taxDebt': '0.00',
          'refundToAccount': '500.00',
          'refundPayments': [
            {
              'tax': taxId,
              'treasuryAccount': 'UA000000000000000000000000001',
              'amount': '100.00',
            },
          ],
        },
      );
      final (_, declaration) = await _pumpDeclaration(tester, rpc);
      final settings = declaration.settings;
      final table = settings.payments;
      // The name of the tax is resolved by `catalog.get`.
      expect(table, showsText('Податок на прибуток'));

      // F9 on the row copies it into the row fields; Enter adds it.
      final paid = table.rowWithText('Податок на прибуток');
      await paid.ensureVisible();
      await paid.select();
      await table.keys.copyRow();
      expect(settings.paymentAccount.text, 'UA000000000000000000000000001');
      await settings.paymentAmount.commitText('50');
      expect(table, showsText('Податок на прибуток', times: 2));

      // Del removes the selected (first) row.
      await table.rowWithText('100,00').select();
      await table.keys.deleteRow();
      expect(table, hidesText('100,00'));
      expect(table, showsText('50,00'));

      rpc.onError(
        'vat.declarationSettings.set',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Перевірте поля',
          data: {
            'messages': [
              {
                'field': 'refundBankAccount',
                'message':
                    'Вкажіть рахунок у банку для бюджетного '
                    'відшкодування',
              },
              {
                'field': 'refundPayments[0].tax',
                'message':
                    'У довіднику «Податки» не заповнено код '
                    'бюджетної класифікації',
              },
            ],
          },
        ),
      );
      await settings.saveButton.tap();
      final sent = rpc.lastParams('vat.declarationSettings.set');
      expect(sent['refundToAccount'], '500.00');
      expect(sent['refundPayments'], [
        {
          'tax': taxId,
          'treasuryAccount': 'UA000000000000000000000000001',
          'amount': Fmt.normalizeNumberInput('50', FieldKind.amount),
        },
      ]);
      // At the field of the bank account…
      expect(
        settings.field('refundBankAccount'),
        showsText('Вкажіть рахунок у банку для бюджетного відшкодування'),
      );
      // …and at the payment row.
      expect(
        table,
        showsText(
          'Податок: У довіднику «Податки» не заповнено код бюджетної '
          'класифікації',
        ),
      );
      // Nothing was saved: the return is not reloaded, the changes stay.
      expect(settings.dirtyMark, isShown);
    });

    testWidgets('a payment in other taxes typed from the keyboard: the '
        'account and the amount typed right after Enter keep their first '
        'characters, Enter in the amount adds the row (keyboard.md §4)', (
      tester,
    ) async {
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = false);
      final rpc = settingsRpc(
        stored: {
          'taxDebt': '0.00',
          'refundToAccount': '500.00',
          'refundPayments': [
            {
              'tax': taxId,
              'treasuryAccount': 'UA000000000000000000000000001',
              'amount': '100.00',
            },
          ],
        },
      );
      final (app, declaration) = await _pumpDeclaration(tester, rpc);
      final settings = declaration.settings;
      final table = settings.payments;
      // F9 puts the tax of the row into the row fields, the focus in it.
      await table.rowWithText('Податок на прибуток').select();
      await table.keys.copyRow();
      await settings.paymentAccount.enterText('');
      await settings.paymentAmount.enterText('');
      await settings.paymentTax.focus();
      await app.screen.keys.enter();
      expect(settings.paymentAccount.hasFocus, isTrue);
      // «UA» arrives while the tax input still has the DOM focus.
      await typeWhileTheInputLagsAt(
        app.screen,
        'UA000000000000000000000000002',
        leftId: 'field:tax',
        keyOnly: {0, 1},
      );
      await app.screen.settle();
      expect(settings.paymentAccount.text, 'UA000000000000000000000000002');
      await settings.paymentAccount.commit();
      expect(settings.paymentAmount.hasFocus, isTrue);
      await typeWhileTheInputLagsAt(
        app.screen,
        '75',
        leftId: 'field:paymentTreasuryAccount',
        keyOnly: {0},
      );
      await app.screen.settle();
      expect(settings.paymentAmount.text, '75');
      await settings.paymentAmount.commit();
      expect(table, showsText('UA000000000000000000000000002'));
      expect(table, showsText(Fmt.amount('75')));
      expect(settings.paymentTax.hasFocus, isTrue, reason: 'the next row');
    });
  });
}
