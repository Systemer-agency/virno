// Proof, point 7: the same rows of a table part are shown as a list of rows or
// as a matrix, depending on how the server describes the shape of the table
// (`shape: MATRIX`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

/// «Оцінки комісії»: a sort × a criterion → a score.
const _matrix = <String, Object?>{
  'kind': 'MATRIX',
  'rowsBy': 'variety',
  'colsBy': 'criterion',
  'value': 'score',
};

Future<DocumentFormHarness> _open(WidgetTester tester, JsonMap? shape) async {
  final app = await pumpApp(
    tester,
    proofRpc(
      meta: tastingMeta(
        tables: [
          marksTable(shape: shape),
          costsTable(),
        ],
      ),
    ),
    location: AppRoutes.document(actId),
  );
  return app.documentForm;
}

void main() {
  testWidgets('without a shape the table part is a list of rows', (
    tester,
  ) async {
    final form = await _open(tester, null);
    expect(form.has(MatrixGridHarness.kind), isFalse);
    expect(form.table('marks').rowCount, 3);
  });

  testWidgets('shape: MATRIX — the table part is a matrix', (tester) async {
    final form = await _open(tester, _matrix);
    expect(form.has(TableSectionGridHarness.kind), isFalse);
    final matrix = form.first(MatrixGridHarness.kind);
    // Rows are the sorts, columns are the criteria, and a cell holds the score.
    expect(matrix.rowLabels, ['Мерло', 'Рислінг']);
    expect(matrix.rowValues, [merlotId, rieslingId]);
    expect(matrix.columnLabels, ['Аромат', 'Смак']);
    expect(matrix.cellText(merlotId, 'AROMA'), '8');
    expect(matrix.cellText(merlotId, 'TASTE'), '9');
    expect(matrix.cellText(rieslingId, 'AROMA'), '7');
    expect(matrix.cellText(rieslingId, 'TASTE'), '');

    // A score typed into an empty cell is a new row of the table part.
    await matrix.selectCell(rieslingId, 'TASTE');
    await matrix.typeCell('6');
    expect(matrix.cellText(rieslingId, 'TASTE'), '6');
    expect(form.tableTab('marks').text, 'Оцінки комісії (4)');
  });
}
