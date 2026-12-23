// Tests the marks of a cell of a tabular section. One builder (`GridCellMarks`)
// serves both a cell of the table and a field of the expanded card, so the
// cards show what the table shows. This file runs in the table layout here and
// in the cards layout in `table_section_grid_cards_test`:
// * an empty required cell of the current row that may be changed is framed in
//   the colour of an empty required field of the header until it is filled; the
//   other rows are not;
// * an error of the last check frames the cell and is its tooltip; the
//   collapsed card of the row says the row has an error;
// * a calculated cell is muted; a cell with an explanation has the corner;
// * the server's note (`fieldStates.<table>/<row>/<field>.hint`, «Змінено
//   вручну…» of a derived value typed by hand) is the tooltip of the cell and
//   the line under the field of the card.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('choice.links.calculate', {
    'changes': <Object?>[],
    'notices': <Object?>[],
  });

void main() {
  testWidgets('an empty required cell is framed as an empty required field '
      'of the header, until it is filled; a calculated cell is muted', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final goods = app.documentForm.table('goods');
    // The saved row has nothing to fill.
    final saved = await goods.marksOf(0, 'Номенклатура');
    expect(saved.requiredEmpty, isFalse);
    expect((await goods.marksOf(0, 'Сума')).readOnly, isTrue);

    await goods.select(0, 'Номенклатура');
    await goods.insertRow();
    expect(goods.currentCell, (1, 0));
    // The cursor is on «Номенклатура», so the cursor frame wins.
    final current = await goods.marksOf(1, 'Номенклатура');
    expect(current.requiredEmpty, isTrue);
    expect(current.cursor, isTrue);
    final qty = await goods.marksOf(1, 'Кількість');
    expect(qty.requiredEmpty, isTrue);
    expect(qty.cursor, isFalse);
    final framed = goods.markedCell(1, 'Кількість');
    expect(framed.frameColor, framed.requiredEmptyColor);

    // The other rows show no highlight: «заповніть» is only on the current row
    // (in the cards layout only the current card shows its fields at all).
    if (!goods.showsCards) {
      await goods.keys.arrowUp();
      expect(goods.currentCell.$1, 0);
      expect((await goods.marksOf(1, 'Кількість')).requiredEmpty, isFalse);
      final calm = goods.markedCell(1, 'Кількість');
      expect(calm.frameColor, isNot(calm.requiredEmptyColor));
    }

    await goods.select(1, 'Кількість');
    await goods.typeCell('3');
    await goods.keys.enter();
    expect((await goods.marksOf(1, 'Кількість')).requiredEmpty, isFalse);
  });

  testWidgets('an error of the last check frames the cell and is its tooltip; '
      'the collapsed card of the row has the error mark', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc()..onError(
        'doc.save',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ не може бути проведений',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'goods[0].qty', 'message': 'Недостатньо залишку'},
            ],
          },
        ),
      ),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    await form.postButton.tap();
    final goods = form.table('goods');
    if (goods.showsCards) {
      expect(goods.card(0).hasStatus, isTrue);
    }
    final marks = await goods.marksOf(0, 'Кількість');
    expect(marks.error, 'Недостатньо залишку');
    expect(marks.hasError, isTrue);
    final cell = goods.markedCell(0, 'Кількість');
    expect(cell.tooltip, 'Недостатньо залишку');
    expect(cell.frameColor, cell.errorColor);
    expect((await goods.marksOf(0, 'Ціна')).hasError, isFalse);
    // A field of the expanded card shows its error below itself (a finger has
    // no hover), while a cell of the table keeps the tooltip.
    expect(
      goods.cardErrorTexts(0),
      goods.showsCards ? ['Недостатньо залишку'] : isEmpty,
    );
  });

  testWidgets('the note of the server is the tooltip of the cell and the line '
      'under the field of the expanded card', (tester) async {
    const manual =
        'Змінено вручну. Очистіть поле, щоб програма знову заповнила '
        'його сама';
    final app = await pumpApp(
      tester,
      _rpc()..onValue('doc.get', {
        ...invoiceJson(),
        'fieldStates': {
          'goods/0/price': {'hint': manual},
        },
      }),
      location: '/documents/$invoiceId',
    );
    final goods = app.documentForm.table('goods');
    final marks = await goods.marksOf(0, 'Ціна');
    expect(marks.note, manual);
    expect(marks.hasError, isFalse);
    expect(goods.markedCell(0, 'Ціна').tooltip, manual);
    expect((await goods.marksOf(0, 'Кількість')).note, isNull);
    expect(goods.cardNoteTexts(0), goods.showsCards ? [manual] : isEmpty);
  });
}
