// Tests letters typed without a gap into a text field while the browser's text
// input with the DOM focus is not the field's (`keepTypedKey`,
// core/ui/typed_ahead.dart, «жодна набрана цифра не губиться»).
//
// A dialog closed with Esc gives the keyboard back to the field it was opened
// from immediately, but the browser keeps the focus on the dialog's `input`
// while the dialog fades out. The browser types the text of the keys there,
// where nothing takes it, so the field types each character itself once the key
// has passed. With no gap between keys, every key arrives before the field has
// typed the previous one, and the field must not mistake its own typing for the
// browser's and keep only the first letter («xyz» → «x» after F2 → Esc in the
// question field of the «Помічник» panel, and after Ctrl+K → Esc in a form
// field).
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../harness_core/harness.dart';

/// A text field that types the keys the browser does not give it, as the
/// fields of the program do.
class _Field extends StatefulWidget {
  const _Field();

  @override
  State<_Field> createState() => _FieldState();
}

class _FieldState extends State<_Field> {
  final _text = TextEditingController();
  final _focus = FocusNode(debugLabel: 'field');

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, event) {
        keepTypedKey(
          event,
          controller: _text,
          typing: () => mounted && _focus.hasFocus,
        );
        return KeyEventResult.ignored;
      },
      child: TextField(
        key: const Key('field'),
        controller: _text,
        focusNode: _focus,
        autofocus: true,
      ),
    ),
  );
}

Future<ScreenHarness> _pump(WidgetTester tester) async {
  refKeepsTypedKeys = true;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  // The DOM focus is on the `input` of the dialog that fades out: a text
  // input of no field of the page; the browser types there.
  final hasFocus = browserTextFieldHasFocus;
  final fieldId = browserFocusedFieldId;
  browserTextFieldHasFocus = () => true;
  browserFocusedFieldId = () => null;
  addTearDown(() {
    browserTextFieldHasFocus = hasFocus;
    browserFocusedFieldId = fieldId;
  });
  await tester.pumpWidget(const MaterialApp(home: _Field()));
  final screen = ScreenHarness(tester);
  await screen.settle();
  return screen;
}

TextFieldHarness _field(ScreenHarness screen) =>
    screen.byKey(TextFieldHarness.kind, const Key('field'));

void main() {
  testWidgets('three letters with no gap, the browser typing them into '
      'another input: all three are in the field', (tester) async {
    final screen = await _pump(tester);
    expect(_field(screen).hasFocus, isTrue);
    await screen.keys.typeKeys('xyz', settle: false);
    await screen.settle();
    expect(_field(screen).text, 'xyz');
  });

  testWidgets('a letter the browser did type into the field is not typed '
      'twice', (tester) async {
    final screen = await _pump(tester);
    browserTextFieldHasFocus = () => true;
    await screen.keys.typeKeys('a', settle: false);
    // The browser's input is the field's, so its text arrives before the task.
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'a',
        selection: TextSelection.collapsed(offset: 1),
      ),
    );
    await screen.keys.typeKeys('b', settle: false);
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'ab',
        selection: TextSelection.collapsed(offset: 2),
      ),
    );
    await screen.settle();
    expect(_field(screen).text, 'ab');
  });
}
