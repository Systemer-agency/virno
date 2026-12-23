// Tests `ArrowFocus` («Стрілки»): the arrows move the focus between the entries
// of a dialog or a card, by direction or in reading order. In a text field they
// move the caret instead (← → by a character, ↑ ↓ between the lines of a
// multi-line field), and the focus stays in the field; otherwise the arrows
// would be lost in every field of every dialog.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _a = Key('a');
const _b = Key('b');
const _c = Key('c');
const _one = Key('one-line');
const _many = Key('many-lines');

Widget _button(Key key, String label) =>
    TextButton(key: key, onPressed: () {}, child: Text(label));

/// Two buttons in a row, a field of one line, a field of several lines and
/// a button under them.
Future<ArrowFocusHarness> _pump(
  WidgetTester tester, {
  ArrowFocusOrder order = ArrowFocusOrder.direction,
}) async {
  final screen = await pumpComponent(
    tester,
    SizedBox(
      width: 480,
      child: ArrowFocus(
        order: order,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(children: [_button(_a, 'Перша'), _button(_b, 'Друга')]),
            const TextField(key: _one),
            const TextField(key: _many, minLines: 2, maxLines: 4),
            _button(_c, 'Третя'),
          ],
        ),
      ),
    ),
  );
  return screen.first(ArrowFocusHarness.kind);
}

void main() {
  testWidgets('between buttons the arrows move the focus by direction', (
    tester,
  ) async {
    final part = await _pump(tester);
    expect(part.order, ArrowFocusOrder.direction);
    await part.buttonWithKey(_a).focus();
    await part.keys.arrowRight();
    expect(part.buttonWithKey(_b).hasFocus, isTrue);
    await part.keys.arrowLeft();
    expect(part.buttonWithKey(_a).hasFocus, isTrue);
    await part.keys.arrowDown();
    expect(part.textField(_one).hasFocus, isTrue);
  });

  testWidgets('in a field of one line ← → move the caret and the focus '
      'stays', (tester) async {
    final part = await _pump(tester);
    final field = part.textField(_one);
    await field.focus();
    await field.enterText('Рахунок');
    expect(field.caret, 7);
    await part.keys.arrowLeft();
    await part.keys.arrowLeft();
    expect(field.caret, 5);
    await part.keys.arrowRight();
    expect(field.caret, 6);
    await part.keys.arrowUp();
    await part.keys.arrowDown();
    expect(field.hasFocus, isTrue);
  }, variant: TargetPlatformVariant.desktop());

  testWidgets('in a field of several lines ↑ ↓ go between its lines', (
    tester,
  ) async {
    final part = await _pump(tester);
    final field = part.textField(_many);
    await field.focus();
    await field.enterText('Оплата за\nберезень');
    expect(field.caret, 18);
    await part.keys.arrowUp();
    expect(field.caret, 8);
    await part.keys.arrowLeft();
    expect(field.caret, 7);
    await part.keys.arrowDown();
    expect(field.caret, 17);
    await part.keys.arrowRight();
    expect(field.caret, 18);
    expect(field.hasFocus, isTrue);
  }, variant: TargetPlatformVariant.desktop());

  testWidgets('in the order of reading → ↓ go to the next entry, ← ↑ to the '
      'previous one; a text field keeps its arrows there too', (tester) async {
    final part = await _pump(tester, order: ArrowFocusOrder.reading);
    expect(part.order, ArrowFocusOrder.reading);
    await part.buttonWithKey(_a).focus();
    await part.keys.arrowDown();
    expect(part.buttonWithKey(_b).hasFocus, isTrue);
    await part.keys.arrowUp();
    expect(part.buttonWithKey(_a).hasFocus, isTrue);
    await part.keys.arrowRight();
    await part.keys.arrowRight();
    final field = part.textField(_one);
    expect(field.hasFocus, isTrue);
    await field.enterText('ПДВ');
    await part.keys.arrowLeft();
    expect(field.caret, 2);
    expect(field.hasFocus, isTrue);
  });
}
