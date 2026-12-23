// Tests an Enter that the key door held and then passed on
// (core/ui/typed_ahead.dart, `_Door._submitUnhandled`). After Enter in a field
// that is not a text field (a check box, a list), keys typed immediately wait a
// few frames for a page and then go on to the field the keyboard moved to. The
// engine stopped such a key on the window, so the text input of the browser (or
// of the desktop) sends no action for it. Therefore an Enter that no widget
// takes acts on a single-line text field as that action would: once, and only
// there. It does not do so in a text of several lines, past a widget that takes
// Enter itself, or instead of a shortcut (Ctrl+Enter). The same holds for the
// first character typed immediately after such an Enter (`_Door._deliver`): it
// is typed once, in place of the selection; nothing goes into a field one
// cannot type into, and nothing for Ctrl or Alt with a letter.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../harness_core/harness.dart';

/// The field after the check box.
enum _Field {
  /// A single-line text field: Enter is its action («next»).
  line,

  /// A text of several lines: Enter is a new line.
  lines,

  /// A field whose own handler takes Enter (a search, a row of a table).
  ownEnter,

  /// A single-line text field with «abcdef», «cd» of it selected.
  selected,

  /// A single-line field one cannot type into (as «Внутрішній №»).
  readOnly,
}

/// A check box (Enter moves the keyboard on), the field, two more fields.
class _Screen extends StatefulWidget {
  const _Screen(this.field);

  final _Field field;

  @override
  State<_Screen> createState() => _ScreenState();
}

class _ScreenState extends State<_Screen> {
  final _box = FocusNode(debugLabel: 'box');
  final _field = FocusNode(debugLabel: 'field');
  final _after = FocusNode(debugLabel: 'after');
  late final _controller = widget.field == _Field.selected
      ? TextEditingController.fromValue(
          const TextEditingValue(
            text: 'abcdef',
            selection: TextSelection(baseOffset: 2, extentOffset: 4),
          ),
        )
      : TextEditingController();
  int _submitted = 0;
  int _own = 0;
  int _posted = 0;

  @override
  void dispose() {
    _box.dispose();
    _field.dispose();
    _after.dispose();
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.enter, control: true): () =>
          setState(() => _posted++),
    },
    child: Scaffold(
      body: Column(
        children: [
          Focus(
            focusNode: _box,
            autofocus: true,
            onKeyEvent: (_, event) {
              if (event is! KeyDownEvent ||
                  event.logicalKey != LogicalKeyboardKey.enter ||
                  HardwareKeyboard.instance.isControlPressed) {
                return KeyEventResult.ignored;
              }
              _field.requestFocus();
              return KeyEventResult.handled;
            },
            child: const Text('прапорець'),
          ),
          Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onKeyEvent: (_, event) {
              if (widget.field != _Field.ownEnter ||
                  event is! KeyDownEvent ||
                  event.logicalKey != LogicalKeyboardKey.enter ||
                  HardwareKeyboard.instance.isControlPressed) {
                return KeyEventResult.ignored;
              }
              setState(() => _own++);
              return KeyEventResult.handled;
            },
            child: TextField(
              key: const Key('field'),
              controller: _controller,
              focusNode: _field,
              readOnly: widget.field == _Field.readOnly,
              maxLines: widget.field == _Field.lines ? 3 : 1,
              textInputAction: widget.field == _Field.lines
                  ? TextInputAction.newline
                  : TextInputAction.next,
              onSubmitted: (_) {
                setState(() => _submitted++);
                _after.requestFocus();
              },
            ),
          ),
          TextField(
            key: const Key('after'),
            focusNode: _after,
            textInputAction: TextInputAction.next,
          ),
          const TextField(key: Key('last')),
          Text('дія: $_submitted; своя: $_own; Ctrl+Enter: $_posted'),
        ],
      ),
    ),
  );
}

Future<ScreenHarness> _pump(
  WidgetTester tester,
  _Field field, {
  bool web = false,
}) async {
  refKeepsTypedKeys = web;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  await tester.pumpWidget(MaterialApp(home: _Screen(field)));
  // Does what every client start does (`clientApp`).
  TypedWhileLoading.watch();
  final screen = ScreenHarness(tester);
  await screen.settle();
  return screen;
}

TextFieldHarness _text(ScreenHarness screen, String key) =>
    screen.byKey(TextFieldHarness.kind, Key(key));

void main() {
  for (final web in [false, true]) {
    for (final semantics in [true, false]) {
      final where =
          '${web ? 'web' : 'desktop'}, '
          'semantics ${semantics ? 'on' : 'off'}';

      testWidgets(
        '$where: Enter at once after Enter in the check box is the action '
        'of the text field — once, one field on',
        semanticsEnabled: semantics,
        (tester) async {
          final screen = await _pump(tester, _Field.line, web: web);
          await screen.keys.entersAsTheBrowserAtOnce(2);
          expect(_text(screen, 'after').hasFocus, isTrue);
          expect(screen, showsText('дія: 1; своя: 0; Ctrl+Enter: 0'));
        },
      );
    }
  }

  // Types immediately after Enter in the check box: the key door passes on the
  // first key and the text input types the rest (losing the first one would
  // turn «ЛН-778899» into «Н-778899»).
  for (final web in [false, true]) {
    final where = web ? 'web, semantics off' : 'desktop';

    testWidgets('$where: what is typed at once after Enter in the check box '
        'goes into the text field whole, once', (tester) async {
      final screen = await _pump(tester, _Field.line, web: web);
      await screen.keys.typeAsTheBrowserAtOnce('⏎ЛН-778899');
      expect(_text(screen, 'field').hasFocus, isTrue);
      expect(_text(screen, 'field').text, 'ЛН-778899');
      expect(screen, showsText('дія: 0; своя: 0; Ctrl+Enter: 0'));
    });

    testWidgets('$where: a text of several lines: the Enter given on is a '
        'new line, the letters after it follow', (tester) async {
      final screen = await _pump(tester, _Field.lines, web: web);
      await screen.keys.typeAsTheBrowserAtOnce('⏎⏎ab⏎c');
      expect(_text(screen, 'field').hasFocus, isTrue);
      expect(_text(screen, 'field').text, '\nab\nc');
      expect(screen, showsText('дія: 0; своя: 0; Ctrl+Enter: 0'));
    });

    testWidgets('$where: typed at once after Enter in the check box goes in '
        'place of the selection of the field, the rest after it', (
      tester,
    ) async {
      final screen = await _pump(tester, _Field.selected, web: web);
      await screen.keys.typeAsTheBrowserAtOnce('⏎XY');
      expect(_text(screen, 'field').text, 'abXYef');
    });

    testWidgets('$where: a field one cannot type into gets nothing of what '
        'is typed at once after Enter in the check box', (tester) async {
      final screen = await _pump(tester, _Field.readOnly, web: web);
      await screen.keys.typeAsTheBrowserAtOnce('⏎ЛН-7');
      expect(_text(screen, 'field').hasFocus, isTrue);
      expect(_text(screen, 'field').text, '');
    });

    for (final (name, modifier) in [
      ('Ctrl', LogicalKeyboardKey.controlLeft),
      ('Alt', LogicalKeyboardKey.altLeft),
    ]) {
      testWidgets('$where: $name with a letter at once after Enter in the '
          'check box types nothing', (tester) async {
        final screen = await _pump(tester, _Field.line, web: web);
        await screen.keys.send(LogicalKeyboardKey.enter);
        await screen.keys.down(modifier);
        await screen.keys.sendCharacter(LogicalKeyboardKey.keyB, 'b');
        await screen.keys.up(modifier);
        await screen.settle();
        expect(_text(screen, 'field').hasFocus, isTrue);
        expect(_text(screen, 'field').text, '');
      });
    }

    testWidgets('$where: Ctrl+Enter given on to a text of several lines is '
        'the shortcut, no new line', (tester) async {
      final screen = await _pump(tester, _Field.lines, web: web);
      await screen.keys.send(LogicalKeyboardKey.enter);
      await screen.keys.down(LogicalKeyboardKey.controlLeft);
      await screen.keys.send(LogicalKeyboardKey.enter);
      await screen.keys.up(LogicalKeyboardKey.controlLeft);
      await screen.settle();
      expect(_text(screen, 'field').text, '');
      expect(screen, showsText('дія: 0; своя: 0; Ctrl+Enter: 1'));
    });
  }

  testWidgets('three Enter at once: the field given on, then the next one by '
      'the action of its own input — two fields on, not three', (tester) async {
    final screen = await _pump(tester, _Field.line);
    await screen.keys.entersAsTheBrowserAtOnce(3);
    expect(_text(screen, 'last').hasFocus, isTrue);
    expect(screen, showsText('дія: 1; своя: 0; Ctrl+Enter: 0'));
  });

  testWidgets('a text of several lines: the Enter given on does not move '
      'the keyboard on', (tester) async {
    final screen = await _pump(tester, _Field.lines);
    await screen.keys.entersAsTheBrowserAtOnce(2);
    expect(_text(screen, 'field').hasFocus, isTrue);
    expect(screen, showsText('дія: 0; своя: 0; Ctrl+Enter: 0'));
  });

  testWidgets('a field that takes Enter itself: its handler, not the action '
      'of the input', (tester) async {
    final screen = await _pump(tester, _Field.ownEnter);
    await screen.keys.entersAsTheBrowserAtOnce(2);
    expect(_text(screen, 'field').hasFocus, isTrue);
    expect(screen, showsText('дія: 0; своя: 1; Ctrl+Enter: 0'));
  });

  testWidgets('Ctrl+Enter at once after Enter in the check box: the '
      'shortcut, not the action of the field', (tester) async {
    final screen = await _pump(tester, _Field.line);
    await screen.keys.send(LogicalKeyboardKey.enter);
    await screen.keys.down(LogicalKeyboardKey.controlLeft);
    await screen.keys.send(LogicalKeyboardKey.enter);
    await screen.keys.up(LogicalKeyboardKey.controlLeft);
    await screen.settle();
    expect(_text(screen, 'field').hasFocus, isTrue);
    expect(screen, showsText('дія: 0; своя: 0; Ctrl+Enter: 1'));
  });
}
