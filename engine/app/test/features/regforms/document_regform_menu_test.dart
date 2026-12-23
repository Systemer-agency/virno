// Checks «XML для ДПС: <форма>» in «⋮» of a document form: an addition of the
// platform module `regforms` to every document type. Each regulated form
// declares the document type it is made for (`perDocument`). The entry comes
// after «Ввести на підставі» and before the help, and is available once the
// document is posted.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/regforms/regforms_module.dart';
import 'package:oblik/modules.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import '../documents/document_form_page/document_integration_fixes_test.dart'
    show taxId, taxJson, taxMeta;

const _xml = Key('doc-regform-J1201016');

FakeRpc _rpc({String status = 'POSTED'}) => standardRpc()
  ..onValue('meta.documentTypes', [...documentTypes, taxMeta])
  ..on(
    'doc.get',
    (p) => p['id'] == taxId
        ? {...taxJson('REGISTERED'), 'status': status}
        : invoiceJson(),
  )
  ..onValue('regforms.form.list', [
    {
      'code': 'J1201016',
      'title': 'Податкова накладна',
      'module': 'vat',
      'norm': 'наказ МФУ від 31.12.2015 № 1307',
      'periodKinds': ['MONTH'],
      'perDocument': 'vat.tax_invoice',
      'states': ['ORIGINAL'],
      'annexes': <Object?>[],
      'linked': <Object?>[],
    },
  ]);

void main() {
  testWidgets('a posted tax invoice opens its XML for the DPS from «⋮»', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents/$taxId');
    final menu = await app.documentForm.openMore();
    final xml = menu.item(_xml);
    expect(xml, isShown);
    expect(xml.label, 'XML для ДПС: J1201016');
    expect(xml.isEnabled, isTrue);
    // The entry keeps its place: after «Ввести на підставі», before the help.
    final labels = menu.labels;
    final basedOn = labels.indexWhere(
      (l) => l.startsWith('Ввести на підставі'),
    );
    final at = labels.indexOf('XML для ДПС: J1201016');
    final help = labels.indexOf('Довідка про документ (F1)');
    expect(basedOn, isNonNegative);
    expect(at, greaterThan(basedOn));
    expect(help, greaterThan(at));

    await menu.choose(_xml);
    expect(
      app.location,
      startsWith('/regforms?form=J1201016&period=2026-03&docId=$taxId'),
    );
  });

  testWidgets('a draft has the entry unavailable until it is posted', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(status: 'DRAFT'),
      location: '/documents/$taxId',
    );
    final menu = await app.documentForm.openMore();
    final xml = menu.item(_xml);
    expect(xml.label, 'XML для ДПС: J1201016 (після проведення)');
    expect(xml.isEnabled, isFalse);
  });

  testWidgets('another document type has no entry', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final menu = await app.documentForm.openMore();
    expect(menu.item(_xml), isNotShown);
    expect(menu.labels.where((l) => l.startsWith('XML для ДПС')), isEmpty);
  });

  testWidgets('without the client module regforms the menu has no entry', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$taxId',
      modules: [
        for (final m in clientModules)
          if (!identical(m, regformsModule)) m,
      ],
    );
    final menu = await app.documentForm.openMore();
    expect(menu.item(_xml), isNotShown);
    expect(menu.labels, contains('Довідка про документ (F1)'));
  });
}
