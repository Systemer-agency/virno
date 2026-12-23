// After «Провести» with errors, the user immediately sees what is wrong, at any
// size. The keyboard is on the first place: a header field, a cell (a phone
// expands the card of its row) or the banner of an error without a field. The
// counter «N помилок» and «Наступна помилка» (F8, Shift+F8 back) lead through
// every place of the errors.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc(RpcException refusal) => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])))
  ..onError('doc.save', refusal);

RpcException _validation(List<JsonMap> messages, {String? message}) =>
    RpcException(
      code: RpcErrorCode.validation,
      message: message ?? 'Документ не може бути проведений',
      data: {'kind': 'VALIDATION', 'messages': messages},
    );

Future<DocumentFormHarness> _post(
  WidgetTester tester,
  RpcException refusal, {
  Size window = const Size(1600, 1000),
  bool finger = false,
}) async {
  final app = await pumpApp(
    tester,
    _rpc(refusal),
    location: '/documents/$invoiceId',
    window: window,
  );
  final form = app.documentForm;
  if (finger) {
    await form.postButton.touch();
  } else {
    await form.postButton.tap();
  }
  await form.settle();
  return form;
}

void main() {
  testWidgets('a header field, a cell and a message of the whole document: '
      'the first field takes the keyboard, F8 goes through the cell to the '
      'banner and round, Shift+F8 back', (tester) async {
    final form = await _post(
      tester,
      _validation([
        {'field': 'goods[0].qty', 'message': 'Недостатньо залишку: є 1,000'},
        {'field': 'warehouse', 'message': 'Склад закрито для відвантаження'},
        {'field': '', 'message': 'Період закрито для документів продажу'},
      ]),
    );
    expect(form, isShown);
    final note = form.errorNote;
    expect(note.message, 'Документ не може бути проведений');
    expect(note.counter, '3 помилки');
    // Only the message no field shows is a line of the banner.
    expect(note.details, ['Період закрито для документів продажу']);
    expect(note.hasNext, isTrue);
    expect(form.field('warehouse').hasFocus, isTrue);
    final goods = form.table('goods');

    await form.nextError();
    expect(goods.hasFocus, isTrue);
    expect(goods.currentCell.$1, 0);
    expect(goods.currentColumn, startsWith('Кількість'));

    await form.nextError();
    expect(note.hasFocus, isTrue);

    await form.nextError();
    expect(form.field('warehouse').hasFocus, isTrue);

    await form.previousError();
    expect(note.hasFocus, isTrue);

    // The banner button does what F8 does.
    await note.next();
    expect(form.field('warehouse').hasFocus, isTrue);
  });

  testWidgets('the header field flashes as the form leads to it', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(
        _validation([
          {'field': 'warehouse', 'message': 'Склад закрито для відвантаження'},
        ]),
      ),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    await form.postButton.tapWithoutSettle();
    await form.pump();
    await form.pump();
    await form.pump(DsDuration.highlightIn);
    expect(form.field('warehouse').hasFocus, isTrue);
    expect(form.flashOf('warehouse').isLit, isTrue);
    await form.settle();
    expect(form.flashOf('warehouse').isLit, isFalse);
    expect(form.errorNote.counter, '1 помилка');
    expect(form.errorNote.hasNext, isFalse);
  });

  testWidgets('an error without a field: the banner takes the keyboard', (
    tester,
  ) async {
    final form = await _post(
      tester,
      const RpcException(
        code: RpcErrorCode.businessRule,
        message: 'Документ уже проведено в іншому вікні',
      ),
    );
    final note = form.errorNote;
    expect(note.message, 'Документ уже проведено в іншому вікні');
    expect(note.counter, isNull);
    expect(note.hasFocus, isTrue);
    // With a single place, F8 stays on it.
    await form.nextError();
    expect(note.hasFocus, isTrue);
  });

  testWidgets('a rule of the whole table part: the banner first, F8 into the '
      'table (Ins adds a row there)', (tester) async {
    final form = await _post(
      tester,
      _validation([
        {'field': 'services', 'message': 'Додайте хоча б одну послугу'},
      ], message: 'Додайте хоча б одну послугу'),
    );
    final note = form.errorNote;
    expect(note.hasFocus, isTrue);
    expect(note.counter, '1 помилка');
    expect(note.hasNext, isTrue);
    await form.nextError();
    expect(form.table('services').hasFocus, isTrue);
  });

  testWidgets('a phone: the error of a row expands the card of the row with '
      'the keyboard in it; a finger reads the message of the cell in the '
      'banner (no hover, no tooltip)', (tester) async {
    final form = await _post(
      tester,
      _validation([
        {'field': 'goods[0].qty', 'message': 'Недостатньо залишку: є 1,000'},
      ]),
      window: WindowSize.phone,
      finger: true,
    );
    expect(form.errorNote.details, ['Недостатньо залишку: є 1,000']);
    final goods = form.table('goods');
    expect(goods.showsCards, isTrue);
    expect(goods.expandedRow, 0);
    expect(goods.hasFocus, isTrue);
    expect(goods.currentColumn, startsWith('Кількість'));
  });

  testWidgets('a phone: the banner of an error without a field is in view and '
      'has the keyboard', (tester) async {
    final form = await _post(
      tester,
      const RpcException(
        code: RpcErrorCode.businessRule,
        message: 'Недостатньо залишку на складі «Основний склад»',
      ),
      window: WindowSize.phone,
    );
    expect(form.errorNote.hasFocus, isTrue);
    expect(form.errorNote.isVisible, isTrue);
  });

  testWidgets('a phone, a finger: the form glides to the header field and '
      'then the field takes the keyboard', (tester) async {
    final form = await _post(
      tester,
      _validation([
        {'field': 'warehouse', 'message': 'Склад закрито для відвантаження'},
      ]),
      window: WindowSize.phone,
      finger: true,
    );
    expect(form.field('warehouse').hasFocus, isTrue);
    expect(form.field('warehouse').isVisible, isTrue);
  });
}
