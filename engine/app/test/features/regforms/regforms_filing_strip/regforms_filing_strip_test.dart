// Checks the filing strip, shown over the package of a period in
// «Регламентована звітність» and over a declaration document: the filing state
// the server determined from the submission journal, the «подано» mark with its
// date and receipt, and removing the mark after a confirmation (a mark is seen
// and removed where the grid shows it).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../documents/document_form_page/document_integration_fixes_test.dart'
    show taxId, taxJson, taxMeta;
import '../regforms_page/regforms_page_harness.dart';
import '../regforms_page/regforms_page_test.dart'
    show filingJson, formsJson, regRpc, vatTaxStatus;
import 'regforms_filing_strip_harness.dart';

/// The forms of the grid, with March of the VAT return in [march].
List<JsonMap> _forms(JsonMap march) => [
  {
    ...formsJson.first,
    'taxStatus': [
      for (final t in vatTaxStatus)
        t['period'] == '2026-03' ? {...t, 'filing': march} : t,
    ],
  },
  ...formsJson.skip(1),
];

void main() {
  testWidgets('a report not filed: marked filed with the receipt from the '
      'package of its period', (tester) async {
    final rpc = regRpc()
      ..onValue(
        'regforms.form.list',
        _forms(filingJson('2026-03', 'NOT_FILED', 'не подано')),
      )
      ..onValue(
        'regforms.filing.set',
        filingJson(
          '2026-03',
          'FILED',
          'подано',
          filedOn: '2026-04-15',
          filedBy: 'MARK',
          marked: true,
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/regforms');
    await app.harness(RegformsPageHarness.kind).openCell('J0200126', '2026-03');
    final strip = app.screen.first(RegFilingStripHarness.kind);
    expect(strip.banner, showsTextContaining('Стан подання: не подано'));
    expect(strip.unmarkButton, isNotShown);
    rpc.onValue(
      'regforms.form.list',
      _forms(
        filingJson(
          '2026-03',
          'FILED',
          'подано',
          filedOn: '2026-04-15',
          filedBy: 'MARK',
          marked: true,
        ),
      ),
    );
    await strip.mark(receipt: '9200000003');
    expect(
      strip.banner,
      showsTextContaining('від 15.04.2026 · позначка бухгалтера'),
    );
    expect(strip.unmarkButton, isShown);
    final params = rpc.lastParams('regforms.filing.set');
    expect(params['org'], orgId);
    expect(params['form'], 'J0200126');
    expect(params['period'], '2026-03');
    expect(params['filed'], true);
    expect(params['receipt'], '9200000003');
    expect(params['filedOn'], isNotNull);
    expect(params.containsKey('document'), isFalse);
  });

  testWidgets('a mark of the calendar is seen in the grid and taken off '
      'after a confirmation', (tester) async {
    final rpc = regRpc()
      ..onValue(
        'regforms.form.list',
        _forms(
          filingJson(
            '2026-03',
            'FILED',
            'подано',
            filedOn: '2026-04-15',
            filedBy: 'MARK',
            marked: true,
          ),
        ),
      )
      ..onValue(
        'regforms.filing.set',
        filingJson('2026-03', 'NOT_FILED', 'не подано'),
      );
    final app = await pumpApp(tester, rpc, location: '/regforms');
    final page = app.harness(RegformsPageHarness.kind);
    expect(page.cell('J0200126', '2026-03'), showsText('подано'));
    await page.openCell('J0200126', '2026-03');
    final strip = app.screen.first(RegFilingStripHarness.kind);
    expect(
      strip.banner,
      showsTextContaining('від 15.04.2026 · позначка бухгалтера'),
    );
    expect(strip.markButton, isNotShown);
    rpc.onValue(
      'regforms.form.list',
      _forms(filingJson('2026-03', 'NOT_FILED', 'не подано')),
    );
    final built = rpc.count('regforms.preview');
    await strip.unmark();
    // The package is rebuilt: the kind of the document follows the filing of
    // the period, and the server rejects the export of a package built before
    // the mark was removed («Дані форми змінилися…»).
    expect(rpc.count('regforms.preview'), greaterThan(built));
    expect(rpc.lastParams('regforms.filing.set'), {
      'org': orgId,
      'form': 'J0200126',
      'period': '2026-03',
      'filed': false,
    });
    // The strip of the open package follows the re-read list, as the cell does;
    // otherwise it would keep «подано» from the list it was opened from.
    expect(page.cell('J0200126', '2026-03'), showsText('не подано'));
    expect(strip.banner, showsTextContaining('Стан подання: не подано'));
    expect(strip.unmarkButton, isNotShown);
    expect(strip.markButton, isShown);
  });

  testWidgets('filed by the receipt of its file: nothing to mark or take '
      'off', (tester) async {
    final app = await pumpApp(tester, regRpc(), location: '/regforms');
    await app.harness(RegformsPageHarness.kind).openCell('J0200126', '2026-01');
    final strip = app.screen.first(RegFilingStripHarness.kind);
    expect(
      strip.banner,
      showsTextContaining(
        'квитанція № 9200000001 · квитанція до '
        'вивантаженого XML',
      ),
    );
    expect(strip.markButton, isNotShown);
    expect(strip.unmarkButton, isNotShown);
  });

  testWidgets('a posted declaration marks itself filed: the document goes '
      'with the mark', (tester) async {
    final doc = taxJson('REGISTERED', daysLeft: 0);
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, taxMeta])
      ..onValue('doc.get', {
        ...doc,
        'extra': {
          'filing': {
            ...filingJson('2026-Y', 'NOT_FILED', 'не подано', form: 'F0103309'),
            'docState': 'ORIGINAL',
            'filed': false,
          },
        },
      })
      ..onValue(
        'regforms.filing.set',
        filingJson('2026-Y', 'FILED', 'подано', form: 'F0103309'),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$taxId');
    final strip = app.documentForm.filingStrip;
    expect(strip.banner, showsTextContaining('Стан подання: не подано'));
    expect(strip.markButton, showsText('Позначити поданою…'));
    await strip.mark(receipt: '9100000001');
    final params = rpc.lastParams('regforms.filing.set');
    expect(params['document'], taxId);
    expect(params['form'], 'F0103309');
    expect(params['period'], '2026-Y');
    expect(params['filed'], true);
  });
}
