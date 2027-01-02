// The read view of a document locked as a whole (`fieldStates[""]`: a closed
// period, no right to change it): the values stand without boxes, hints and
// marks of required fields, a field with no value is not shown, the reason is
// said once above, and quantities have no zeros that say nothing. A document
// that can be changed keeps the form to fill in.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../core/ui/ds/fields/read_view/read_view_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _locked = 'Період закрито: дата заборони змін 31.03.2026';
const _hint = 'За договором — ПДВ зверху';

final _meta = <String, Object?>{
  ...salesInvoiceMeta,
  'fields': [
    ...asJsonList(salesInvoiceMeta['fields']),
    {'name': 'note', 'label': 'Примітка', 'kind': 'STRING'},
  ],
};

Future<DocumentFormHarness> _open(
  WidgetTester tester, {
  required bool locked,
}) async {
  final doc = <String, Object?>{
    ...invoiceJson(status: 'POSTED'),
    'fieldStates': {
      if (locked)
        '': {'readOnly': true, 'hint': _locked, 'cause': 'PERIOD_LOCKED'},
      'vatMode': {'readOnly': locked, 'hint': _hint},
    },
  };
  final app = await pumpApp(
    tester,
    standardRpc()
      ..onValue('meta.documentTypes', [_meta])
      ..onValue('doc.get', doc)
      ..onValue('doc.movements.get', movementsJson),
    location: '/documents/$invoiceId',
  );
  return app.harness(DocumentFormHarness.kind);
}

void main() {
  testWidgets('a document locked as a whole is read, not filled in', (
    tester,
  ) async {
    final form = await _open(tester, locked: true);

    expect(form.all(DsReadViewHarness.kind).map((v) => v.isOn), contains(true));
    // No box, no hint, no mark of a required field.
    expect(form.boxes, isNotEmpty);
    expect(form.boxes.map((d) => d.filled), everyElement(isFalse));
    expect(form.boxes.map((d) => d.helperText), everyElement(isNull));
    expect(form, showsText(_hint, times: 0));
    expect(form, showsText('Контрагент'));
    expect(form, showsText('Контрагент *', times: 0));
    // A field with no value and an empty comment are not shown.
    expect(form.field('counterparty').exists, isTrue);
    expect(form.field('note').exists, isFalse);
    expect(form.comment.exists, isFalse);
    // The reason is said once, above the fields.
    expect(form, showsTextContaining(_locked));
    // A quantity without the zeros after the comma, and no marks in the
    // headers of the table.
    final goods = form.table('goods');
    expect(goods.cell(0, 'Кількість').text, '2');
    expect(goods.columns, isNot(contains('Кількість *')));
  });

  testWidgets('a posted document that can be changed keeps the form', (
    tester,
  ) async {
    final form = await _open(tester, locked: false);

    expect(
      form.all(DsReadViewHarness.kind).map((v) => v.isOn),
      everyElement(isFalse),
    );
    expect(form.boxes.map((d) => d.filled), contains(true));
    expect(form, showsText(_hint));
    expect(form, showsText('Контрагент *'));
    expect(form.field('note').exists, isTrue);
    expect(form.comment.exists, isTrue);
    expect(form.table('goods').cell(0, 'Кількість *').text, '2,000');
  });
}
