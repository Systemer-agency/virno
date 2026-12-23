// Tests `FormErrorNote`: the banner of a failed save states the error and how
// many messages there are, leads to the next place (F8), lists only what no
// field shows, takes the keyboard for an error without a field and flashes on a
// new pulse.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_error_note/form_error_note.dart';
import 'package:oblik/core/validation/error_stops.dart';
import 'package:oblik/core/validation/validation_errors.dart';

import '../../../harness_core/harness.dart';

const _order = FormOrder(
  fields: ['date', 'counterparty', 'contract'],
  tables: {
    'goods': ['item', 'qty'],
  },
);

RpcException _error(List<Map<String, Object?>> messages) => RpcException(
  code: RpcErrorCode.validation,
  message: 'Перевірте заповнення полів',
  data: {'kind': 'VALIDATION', 'messages': messages},
);

Future<void> _pump(
  WidgetTester tester,
  Object error, {
  VoidCallback? onNext,
  FocusNode? focusNode,
  int pulse = 0,
}) {
  final errors = ValidationErrors.of(error, form: ValidationForm.document);
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: Column(
          children: [
            FormErrorNote(
              error: error,
              errors: errors,
              unshown: errors.unmapped(_order),
              stops: ErrorStops.of(errors, _order),
              onNext: onNext,
              onClose: () {},
              focusNode: focusNode,
              pulse: pulse,
            ),
            const TextField(key: Key('after')),
          ],
        ),
      ),
    ),
  );
}

FormErrorNoteHarness _note(WidgetTester tester) =>
    ScreenHarness(tester).first(FormErrorNoteHarness.kind);

void main() {
  testWidgets('the text, the counter of the messages, «Наступна помилка» '
      'with its key, and only the lines no field shows', (tester) async {
    var next = 0;
    await _pump(
      tester,
      _error([
        {'field': 'counterparty', 'message': 'Не заповнено поле «Покупець»'},
        {'field': 'goods[0].qty', 'message': 'Кількість має бути > 0'},
        {'field': '', 'message': 'Документ без рядків послуг'},
      ]),
      onNext: () => next++,
    );
    final note = _note(tester);
    expect(note.message, 'Перевірте заповнення полів');
    expect(note.counter, '3 помилки');
    expect(note.details, ['Документ без рядків послуг']);
    expect(note.hasNext, isTrue);
    expect(note.nextButton.label, contains('Наступна помилка (F8)'));
    expect(note.nextButton.tooltip, contains('Shift+F8'));
    await note.next();
    expect(next, 1);
  });

  testWidgets('one place: the counter without «Наступна»', (tester) async {
    await _pump(
      tester,
      _error([
        {'field': 'counterparty', 'message': 'Не заповнено поле «Покупець»'},
      ]),
      onNext: () {},
    );
    expect(_note(tester).counter, '1 помилка');
    expect(_note(tester).hasNext, isFalse);
    expect(_note(tester).details, isEmpty);
  });

  testWidgets('an error without field messages is the banner of the error '
      'as is: no counter, no «Наступна»', (tester) async {
    await _pump(
      tester,
      const RpcException(
        code: RpcErrorCode.businessRule,
        message: 'Недостатньо залишку на складі',
      ),
      onNext: () {},
    );
    final note = _note(tester);
    expect(note.message, 'Недостатньо залишку на складі');
    expect(note.counter, isNull);
    expect(note.hasNext, isFalse);
  });

  testWidgets('it takes the keyboard when asked, and is not a stop of Tab', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await _pump(
      tester,
      const RpcException(code: RpcErrorCode.businessRule, message: 'Відмова'),
      focusNode: focus,
    );
    final note = _note(tester);
    expect(note.hasFocus, isFalse);
    focus.requestFocus();
    await tester.pump();
    expect(note.hasFocus, isTrue);
    // Tab from the page start passes it by: the close button, then the field
    await note.press(LogicalKeyboardKey.tab);
    await note.press(LogicalKeyboardKey.tab);
    expect(note.hasFocus, isFalse);
  });

  testWidgets('a screen reader: one node of the banner, a live region that '
      'says the text, the lines and the counter (not the hint of the '
      'button), focused when the banner takes the keyboard', (tester) async {
    final semantics = tester.ensureSemantics();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await _pump(
      tester,
      _error([
        {'field': 'counterparty', 'message': 'Не заповнено поле «Покупець»'},
        {'field': 'goods[0].qty', 'message': 'Кількість має бути > 0'},
        {'field': '', 'message': 'Документ без рядків послуг'},
      ]),
      onNext: () {},
      focusNode: focus,
    );
    final note = _note(tester);
    expect(note.isLiveRegion, isTrue);
    expect(
      note.spoken,
      'Перевірте заповнення полів\nДокумент без рядків послуг\n3 помилки',
    );
    expect(note.spokenTooltip, isEmpty);
    expect(note.hasSpokenFocus, isFalse);
    focus.requestFocus();
    await tester.pump();
    expect(note.hasSpokenFocus, isTrue);
    semantics.dispose();
  });

  testWidgets('a new pulse flashes it', (tester) async {
    const error = RpcException(code: RpcErrorCode.businessRule, message: 'X');
    await _pump(tester, error);
    expect(_note(tester).flash.isLit, isFalse);
    await _pump(tester, error, pulse: 1);
    await tester.pump();
    await tester.pump(DsDuration.highlightIn);
    expect(_note(tester).flash.isLit, isTrue);
    await tester.pumpAndSettle();
    expect(_note(tester).flash.isLit, isFalse);
  });
}
