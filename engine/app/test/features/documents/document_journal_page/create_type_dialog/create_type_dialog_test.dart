// Tests «Вид документа» (`CreateTypeDialog`) on its own: the groups, the search
// that highlights the best match, Enter and Esc.
// `document_journal_create_test.dart` covers reaching it from the journal (Ins,
// «Створити»).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/documents/document_journal_page/create_type_dialog/create_type_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';

DocumentTypeMeta _type(String code, String label, String prefix) =>
    DocumentTypeMeta.fromJson({
      'code': code,
      'label': label,
      'labelPlural': label,
      'numberPrefix': prefix,
    });

final _groups = <CreateTypeGroup>[
  (
    label: 'ОЗ і НМА',
    types: [
      _type(
        'assets.improvement',
        'Поліпшення (модернізація) необоротних активів',
        'ПНА-',
      ),
    ],
  ),
  (
    label: 'ПДВ',
    types: [
      _type('vat.tax_invoice', 'Податкова накладна', 'ПН-'),
      _type('cash.bank_receipt', 'Надходження на банківський рахунок', 'НБ-'),
    ],
  ),
];

Future<DialogAnswer<DocumentTypeMeta>> _open(WidgetTester tester) =>
    openDialog<DocumentTypeMeta>(
      tester,
      (c) => showAppDialog<DocumentTypeMeta>(
        c,
        builder: (_) => CreateTypeDialog(groups: _groups),
      ),
    );

CreateTypeDialogHarness _dialog(WidgetTester tester) =>
    ScreenHarness(tester).first(CreateTypeDialogHarness.kind);

void main() {
  testWidgets('the types by group; typing highlights the best match and '
      'Enter answers it', (tester) async {
    final answer = await _open(tester);
    final dialog = _dialog(tester);
    expect(dialog.title, 'Вид документа');
    expect(dialog, showsText('ОЗ і НМА'));
    expect(dialog, showsText('ПДВ'));
    expect(dialog.labels, [
      'Поліпшення (модернізація) необоротних активів',
      'Податкова накладна',
      'Надходження на банківський рахунок',
    ]);
    expect(dialog.searchField.hasFocus, isTrue);

    await dialog.search('пн');
    expect(dialog.entry('vat.tax_invoice').isHighlighted, isTrue);
    expect(dialog.entry('cash.bank_receipt'), isNotShown);
    await dialog.searchField.commit();
    expect(answer.closed, isTrue);
    expect(answer.value?.code, 'vat.tax_invoice');
  });

  testWidgets('a click answers the type; Esc answers nothing', (tester) async {
    var answer = await _open(tester);
    await _dialog(tester).choose('cash.bank_receipt');
    expect(answer.value?.code, 'cash.bank_receipt');

    answer = await _open(tester);
    await _dialog(tester).keys.escape();
    expect(answer.closed, isTrue);
    expect(answer.value, isNull);
  });
}
