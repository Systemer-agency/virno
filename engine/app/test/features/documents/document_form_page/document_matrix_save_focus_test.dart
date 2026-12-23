// Ctrl+S keeps the keyboard in a matrix: the first save of a new document gives
// it its own address and a new page, where the form must also restore the
// cursor of the matrix (the timesheet, the roster of shifts), or the arrows do
// nothing until Tab.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../proof/proof_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/test_app.dart';

JsonMap _meta() => tastingMeta(
  tables: [
    costsTable(),
    marksTable(
      shape: {
        'kind': 'MATRIX',
        'rowsBy': 'variety',
        'colsBy': 'criterion',
        'value': 'score',
      },
    ),
  ],
);

FakeRpc _rpc() => proofRpc(meta: _meta())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.new', {...tastingAct(), 'id': null, 'version': 0})
  ..on('doc.save', (p) => {...asJsonMap(p['doc']), 'id': actId, 'version': 1});

void main() {
  testWidgets('a new document: after Ctrl+S at its own address the cell '
      'of the matrix under the cursor has the keyboard', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/new/$tastingType',
    );
    await app.documentForm.showTable('marks');
    final matrix = app.documentForm.first(MatrixGridHarness.kind);
    await matrix.selectCell(rieslingId, 'AROMA');
    expect(matrix.hasFocus, isTrue);

    await app.documentForm.save();

    expect(app.location, AppRoutes.document(actId));
    final after = app.documentForm.first(MatrixGridHarness.kind);
    expect(after.hasFocus, isTrue);
    expect(after.currentCell, (rieslingId, 'AROMA'));
  });
}
