// Enter on a table part cell that cannot be edited (a calculated column, a
// read-only table) moves on, as it does through the read-only fields of a form;
// otherwise the grid would «start editing» a cell that has no editor, and only
// Tab would move on. On an editable cell Enter still starts editing.
import 'package:flutter_test/flutter_test.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('Enter on a calculated cell moves to the next cell', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final grid = app.documentForm.table('goods');
    await grid.select(0, 'Сума');
    expect(grid.currentColumn, 'Сума');

    await grid.enter();
    expect(grid.isEditing, isFalse);
    expect(grid.currentColumn, 'ПДВ', reason: 'Enter moves on');
  });

  testWidgets('Enter on an editable cell starts editing it', (tester) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final grid = app.documentForm.table('goods');
    await grid.select(0, 'Ціна');

    await grid.enter();
    expect(grid.isEditing, isTrue);
    expect(grid.currentColumn, 'Ціна');
  });
}
