// Tests a failed save of a document whose table part is a matrix
// (`shape == MATRIX`): the message of a row appears on its cell and the focus
// goes there, as in a table part of rows; a message of a row that no cell shows
// stays in the strip over the form instead of being lost.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../proof/proof_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/test_app.dart';

const _message = 'Бал понад 10';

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

FakeRpc _rpc(String pointer) => proofRpc(meta: _meta())
  ..onError(
    'doc.save',
    RpcException(
      code: RpcErrorCode.validation,
      message: 'Документ не записано',
      data: {
        'kind': 'VALIDATION',
        'messages': [
          {'code': 'TOO_HIGH', 'pointer': pointer, 'message': _message},
        ],
      },
    ),
  );

void main() {
  testWidgets('the message of a row of a matrix: on its cell, not in the '
      'strip; the focus in the matrix', (tester) async {
    final rpc = _rpc('/tables/marks/2/score');
    final app = await pumpApp(tester, rpc, location: AppRoutes.document(actId));
    final form = app.documentForm;

    await form.save();

    expect(form.banner.message, 'Документ не записано');
    expect(form.banner, hidesText('• $_message'));
    final matrix = form.first(MatrixGridHarness.kind);
    expect(matrix.cellError(rieslingId, 'AROMA'), _message);
    expect(matrix.cellMarked(rieslingId, 'AROMA'), isTrue);
    expect(matrix.cellError(merlotId, 'AROMA'), isNull);
    expect(matrix.currentCell, (rieslingId, 'AROMA'));
    expect(matrix.hasFocus, isTrue);
    expect(matrix.errorLine, _message);
  });

  testWidgets('the message of a row no cell of the matrix shows stays in '
      'the strip', (tester) async {
    final rpc = _rpc('/tables/marks/7/score');
    final app = await pumpApp(tester, rpc, location: AppRoutes.document(actId));
    final form = app.documentForm;

    await form.save();

    expect(form.banner.message, 'Документ не записано');
    expect(form.banner, showsText('• $_message'));
  });
}
