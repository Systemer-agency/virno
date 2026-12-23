// Proof, point 8: the server rejects saving the act with error 1001 whose
// message points at a cell (LIVR 3 `pointer`). The message appears in that
// cell, the tab of its table part opens and the focus is there.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/fake_rpc.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

const _message = 'Сума витрат перевищує ліміт дегустації';

FakeRpc _rpc({JsonMap? meta, required String pointer}) =>
    proofRpc(meta: meta)..onError(
      'doc.save',
      RpcException(
        code: RpcErrorCode.validation,
        message: 'Документ не записано',
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {
              'code': 'TOO_HIGH',
              'rule': 'max_number',
              'pointer': pointer,
              'message': _message,
            },
          ],
        },
      ),
    );

void main() {
  testWidgets('1001 with a pointer at a cell: the message in the cell, its '
      'tab open, the focus there', (tester) async {
    final rpc = _rpc(pointer: '/tables/costs/1/amount');
    final app = await pumpApp(tester, rpc, location: AppRoutes.document(actId));
    final form = app.documentForm;
    // The first table part is shown.
    expect(form.table().tableName, 'marks');
    await form.field('taster').commitText('Олег Сомельєнко');

    await form.save();

    expect(rpc.count('doc.save'), 1);
    final costs = form.table('costs');
    expect(costs.cellError(1, 'Сума *'), _message);
    expect(costs.cellError(0, 'Сума *'), isNull);
    expect(costs.hasFocus, isTrue);
    expect(costs.currentCell.$1, 1);
    expect(costs.currentColumn, 'Сума *');
    // The form stays open with what was typed.
    expect(form.field('taster').text, 'Олег Сомельєнко');
  });

  // Found by the proof and fixed in the core since.
  group('found by the proof', () {
    testWidgets('1001 with a pointer at a cell of a matrix: the message in the '
        'cell', (tester) async {
      final meta = tastingMeta(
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
      final rpc = _rpc(meta: meta, pointer: '/tables/marks/1/score');
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.document(actId),
      );
      final form = app.documentForm;
      expect(form.table().tableName, 'costs');

      await form.save();

      final matrix = form.first(MatrixGridHarness.kind);
      expect(matrix, isShown, reason: 'the tab of the matrix opens');
      expect(matrix.cell(merlotId, 'TASTE'), showsTooltip(_message));
      expect(matrix.currentCell, (merlotId, 'TASTE'));
    });
  });
}
