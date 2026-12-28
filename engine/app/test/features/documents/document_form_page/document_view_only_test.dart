// Tests a document that the user may only view («Форма документа»): the server
// makes the whole form read-only with the text of the «Записати» rejection
// (`fieldStates[""]`, the `reason` of `availableActions[id=edit]`; backend
// `field_states.rs`, `actions.rs`). The form shows the strip with that reason,
// the fields and table parts do not change, Ins / F9 / Del do nothing, Esc
// closes without a question, and «Друк» follows its own permission.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/print/print_actions.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _noEdit =
    'Немає права «Зміна» для документів «Реалізація товарів і послуг». '
    'Ваші ролі: Керівник. Право дають ролі «Адміністратор», «Головний '
    'бухгалтер», «Бухгалтер з продажу». Зверніться до адміністратора бази.';
const _noPost =
    'Немає права «Проведення» для документів «Реалізація товарів і послуг». '
    'Ваші ролі: Керівник. Зверніться до адміністратора бази.';

/// The invoice as the server returns it to a role with «Перегляд» and «Друк»
/// but without «Зміна».
JsonMap _viewOnly() => {
  ...invoiceJson(status: 'POSTED'),
  'fieldStates': {
    '': {'readOnly': true, 'hint': _noEdit, 'cause': 'ACCESS'},
    'number': {'readOnly': true},
    'date': {'readOnly': true},
    'org': {'readOnly': true},
    'comment': {'readOnly': true},
    'counterparty': {'readOnly': true},
    'goods': {'readOnly': true, 'hint': _noEdit},
  },
  'availableActions': [
    {'id': 'edit', 'enabled': false, 'reason': _noEdit},
    for (final id in ['post', 'unpost', 'markDeletion', 'copy'])
      {'id': id, 'enabled': false, 'reason': _noPost},
    {'id': 'print', 'enabled': true},
  ],
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.documentTypes', [
    {
      ...salesInvoiceMeta,
      'printForms': [
        {
          'code': 'trade.sales_waybill',
          'label': 'Видаткова накладна',
          'default': true,
        },
      ],
    },
    ...documentTypes.skip(1),
  ])
  ..onValue('doc.get', _viewOnly())
  ..onValue('doc.list', page([]))
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('print.document', {
    'fileName': 'Видаткова накладна РН-000012 від 15.03.2026.pdf',
    'contentType': 'application/pdf',
    'pages': 1,
    'base64': base64Encode(utf8.encode('%PDF-1.7 test')),
  });

/// Opens the form of the invoice over the journal (Esc goes back to it).
Future<(TestApp, DocumentFormHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: '/documents',
    overrides: [
      pdfOpenerProvider.overrideWith(
        (ref) => FilePdfOpener(
          api: ref.watch(apiProvider),
          writeFile: (name, bytes) async => '/print/$name',
          launch: (_) async => true,
        ),
      ),
    ],
  );
  unawaited(app.router.push<Object?>('/documents/$invoiceId'));
  await app.screen.settle();
  return (app, app.harness(DocumentFormHarness.kind));
}

void main() {
  testWidgets('the strip says why; the fields and the rows do not change', (
    tester,
  ) async {
    final rpc = _rpc();
    final (_, form) = await _open(tester, rpc);
    // The strip for a missing right, not the one for the closed period.
    expect(form.noRightNote, isShown);
    expect(form.noRightNote.message, _noEdit);
    expect(form.noRightNote.icon, DsIcons.shield);
    expect(form.lockedNote, isNotShown);
    // «Записати», unavailable for the reason of the strip, is not offered;
    // «Провести ▾», unavailable for its own reason, stays, greyed out, and its
    // menu has nothing to choose.
    expect(form.postButton.isEnabled, isFalse);
    expect(form.mainButton.canOpenMenu, isFalse);
    expect(form.field('counterparty').isReadOnly, isTrue);
    // An empty comment of a document that is only read is not shown.
    expect(form.comment.exists, isFalse);
    expect(form.addRowButton, isNotShown);

    final goods = form.table('goods');
    expect(goods.isReadOnly, isTrue);
    expect(goods.rowCount, 1);
    await goods.select(0, 'Кількість');
    await goods.keys.press(LogicalKeyboardKey.digit7);
    expect(form.table('goods').editor, isNotShown);
    await goods.keys.insertRow();
    await goods.keys.copyRow();
    await goods.keys.deleteRow();
    expect(form.table('goods').rowCount, 1);
    expect(form.isDirty, isFalse);

    // Ctrl+S and Ctrl+Enter send nothing.
    await form.save();
    await form.post();
    expect(rpc.count('doc.save'), 0);
    expect(rpc.count('doc.post'), 0);
  });

  testWidgets('Esc closes the form without asking', (tester) async {
    final (app, form) = await _open(tester, _rpc());
    await form.close();
    expect(form.leaveDialog, isNotShown);
    expect(app.location, '/documents');
  });

  testWidgets('«Друк» follows its own permission: Ctrl+P prints', (
    tester,
  ) async {
    final rpc = _rpc();
    final (_, form) = await _open(tester, rpc);
    expect(form.printButton.isEnabled, isTrue);
    await form.keys.printForm();
    expect(rpc.lastParams('print.document'), {'id': invoiceId});
  });
}
