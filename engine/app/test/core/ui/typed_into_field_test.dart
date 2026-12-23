// Tests what is typed right after a key that takes the keyboard into a text
// field (`TypedIntoField`, core/ui/typed_ahead.dart, «жодна набрана цифра не
// губиться»). For the screens, see the tests of `DsFindScope`, the help, the
// JSON tree, «Опис API», the rights of a role and of a user, and the picker.
//
// On the web the text of a key comes from the browser's text input, which the
// browser focuses a frame or two after Flutter has focused the field. The tests
// report «no text input of the page has the DOM focus»
// (`browserTextFieldHasFocus`), so a key that reaches the field as a bare key
// types nothing by itself, as in the browser at that moment.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../harness_core/harness.dart';

/// How the screen moves the keyboard into its field.
enum _Way {
  /// Ctrl+F: the field already exists, gets the focus immediately and has its
  /// text selected.
  ctrlF,

  /// Ctrl+F: the field appears with the next frame (the search on a help page).
  ctrlFLater,

  /// A letter typed in the list starts the search and is appended to the query.
  letter,
}

/// A list that takes the keyboard (a letter in it only gets counted), with a
/// search over it.
class _Screen extends StatefulWidget {
  const _Screen({
    required this.way,
    this.query = '',
    this.readOnly = false,
    this.secret = false,
    this.focusesField = true,
    this.focusesOther = false,
  });

  final _Way way;
  final String query;
  final bool readOnly;
  final bool secret;

  /// `false`: the key starts typing, but the field never gets the focus (a
  /// screen that changed its mind).
  final bool focusesField;

  /// `true`: the screen gives the keyboard to another text field (its own
  /// field, which keeps the focus) instead of the search.
  final bool focusesOther;

  @override
  State<_Screen> createState() => _ScreenState();
}

class _ScreenState extends State<_Screen> {
  late final _search = TextEditingController(text: widget.query);
  final _searchFocus = FocusNode(debugLabel: 'search');
  final _list = FocusNode(debugLabel: 'list');
  final _other = FocusNode(debugLabel: 'other');
  bool _shown = false;

  /// The keys that reached the other field as keys.
  String _otherGot = '';
  String _listGot = '';
  int _submitted = 0;

  @override
  void initState() {
    super.initState();
    _shown = widget.way != _Way.ctrlFLater;
  }

  @override
  void dispose() {
    _search.dispose();
    _searchFocus.dispose();
    _list.dispose();
    _other.dispose();
    super.dispose();
  }

  void _find() {
    TypedIntoField.begin(_searchFocus);
    if (!widget.focusesField) return;
    void focus() {
      if (widget.focusesOther) {
        _other.requestFocus();
        return;
      }
      _searchFocus.requestFocus();
      _search.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _search.text.length,
      );
    }

    if (_shown) {
      focus();
      return;
    }
    setState(() => _shown = true);
    WidgetsBinding.instance.addPostFrameCallback((_) => focus());
  }

  KeyEventResult _onListKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final ch = typedCharacter(event);
    if (ch == null) return KeyEventResult.ignored;
    if (widget.way == _Way.letter) {
      TypedIntoField.begin(_searchFocus, typed: ch, atEnd: true);
      _searchFocus.requestFocus();
    } else {
      setState(() => _listGot += ch);
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.keyF, control: true): _find,
    },
    child: Scaffold(
      body: Column(
        children: [
          if (_shown)
            TextField(
              key: const Key('search'),
              controller: _search,
              focusNode: _searchFocus,
              readOnly: widget.readOnly,
              obscureText: widget.secret,
              onSubmitted: (_) => setState(() => _submitted++),
            ),
          // This field types the keys it gets, as `keepTypedKey` does on the
          // web.
          Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onKeyEvent: (_, event) {
              final ch = event is KeyDownEvent ? typedCharacter(event) : null;
              if (ch != null) setState(() => _otherGot += ch);
              return KeyEventResult.ignored;
            },
            child: TextField(key: const Key('other'), focusNode: _other),
          ),
          Text('інше: $_otherGot'),
          Focus(
            focusNode: _list,
            autofocus: true,
            onKeyEvent: _onListKey,
            child: Text('список: $_listGot; Enter: $_submitted'),
          ),
        ],
      ),
    ),
  );
}

Future<ScreenHarness> _pump(
  WidgetTester tester,
  _Way way, {
  String query = '',
  bool readOnly = false,
  bool secret = false,
  bool focusesField = true,
  bool focusesOther = false,
  bool web = true,
}) async {
  refKeepsTypedKeys = web;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  // The browser's text input is not the field's yet.
  final hasFocus = browserTextFieldHasFocus;
  browserTextFieldHasFocus = () => false;
  addTearDown(() => browserTextFieldHasFocus = hasFocus);
  await tester.pumpWidget(
    MaterialApp(
      home: _Screen(
        way: way,
        query: query,
        readOnly: readOnly,
        secret: secret,
        focusesField: focusesField,
        focusesOther: focusesOther,
      ),
    ),
  );
  // This is done on every start of the client (`clientApp`).
  TypedWhileLoading.watch();
  final screen = ScreenHarness(tester);
  await screen.settle();
  return screen;
}

TextFieldHarness _search(ScreenHarness screen) =>
    screen.byKey(TextFieldHarness.kind, const Key('search'));

/// A list in an area: a letter or an arrow pressed in the list builds a new
/// password field under it, which takes the keyboard with the next frame (as on
/// the login screen when a user is chosen in «Хто ви?»,
/// [TypedIntoField.beginIn]). With [comes] `false` no field appears, and the
/// keyboard goes to the text field outside the area ([toOther]) or stays in the
/// list. With [inField] the keyboard starts in the existing password field, and
/// ↓ there builds the new one; the old field keeps the keyboard until it goes
/// away.
class _AreaScreen extends StatefulWidget {
  const _AreaScreen({
    this.comes = true,
    this.toOther = false,
    this.inField = false,
  });

  final bool comes;
  final bool toOther;
  final bool inField;

  @override
  State<_AreaScreen> createState() => _AreaScreenState();
}

class _AreaScreenState extends State<_AreaScreen> {
  final _area = FocusNode(debugLabel: 'area', canRequestFocus: false);
  final _list = FocusNode(debugLabel: 'list');
  final _other = FocusNode(debugLabel: 'other');
  FocusNode _secret = FocusNode(debugLabel: 'secret');
  late int _built = widget.inField ? 1 : 0;
  String _listGot = '';
  String _otherGot = '';
  int _submitted = 0;

  @override
  void dispose() {
    _area.dispose();
    _list.dispose();
    _other.dispose();
    _secret.dispose();
    super.dispose();
  }

  void _choose() {
    TypedIntoField.beginIn(_area);
    if (!widget.comes) {
      // This happens with the next frame, after the keys typed immediately.
      if (widget.toOther) {
        WidgetsBinding.instance.addPostFrameCallback(
          (_) => _other.requestFocus(),
        );
      }
      return;
    }
    final old = _secret;
    setState(() {
      _built++;
      _secret = FocusNode(debugLabel: 'secret $_built');
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      old.dispose();
      _secret.requestFocus();
    });
  }

  /// ↓ in the list or in the password.
  KeyEventResult _onAreaKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.arrowDown) {
      return KeyEventResult.ignored;
    }
    _choose();
    return KeyEventResult.handled;
  }

  KeyEventResult _onListKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final ch = typedCharacter(event);
    if (ch != null) setState(() => _listGot += ch);
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    home: Scaffold(
      body: Column(
        children: [
          Focus(
            focusNode: _area,
            onKeyEvent: _onAreaKey,
            child: Column(
              children: [
                Focus(
                  focusNode: _list,
                  autofocus: !widget.inField,
                  onKeyEvent: _onListKey,
                  child: Text('список: $_listGot'),
                ),
                if (_built > 0)
                  TextField(
                    key: ValueKey('secret $_built'),
                    focusNode: _secret,
                    autofocus: widget.inField && _built == 1,
                    obscureText: true,
                    // The focus stays, as in the login form.
                    onEditingComplete: () {},
                    onSubmitted: (_) => setState(() => _submitted++),
                  ),
              ],
            ),
          ),
          Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onKeyEvent: (_, event) {
              final ch = event is KeyDownEvent ? typedCharacter(event) : null;
              if (ch != null) setState(() => _otherGot += ch);
              return KeyEventResult.ignored;
            },
            child: TextField(key: const Key('other'), focusNode: _other),
          ),
          Text('інше: $_otherGot; Enter: $_submitted'),
        ],
      ),
    ),
  );
}

Future<ScreenHarness> _pumpArea(
  WidgetTester tester, {
  bool comes = true,
  bool toOther = false,
  bool inField = false,
  bool web = true,
}) async {
  refKeepsTypedKeys = web;
  addTearDown(() => refKeepsTypedKeys = kIsWeb);
  final hasFocus = browserTextFieldHasFocus;
  browserTextFieldHasFocus = () => false;
  addTearDown(() => browserTextFieldHasFocus = hasFocus);
  await tester.pumpWidget(
    _AreaScreen(comes: comes, toOther: toOther, inField: inField),
  );
  TypedWhileLoading.watch();
  final screen = ScreenHarness(tester);
  await screen.settle();
  return screen;
}

void main() {
  testWidgets('Ctrl+F and the letters at once: every letter is in the '
      'search, the old query replaced', (tester) async {
    final screen = await _pump(tester, _Way.ctrlF, query: 'каса');
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'єсв');
    expect(_search(screen).hasFocus, isTrue);
    expect(_search(screen).text, 'єсв');
    expect(screen, showsText('список: ; Enter: 0'));
  });

  testWidgets('the field comes with the next frame: the letters typed '
      'before it wait for it', (tester) async {
    final screen = await _pump(tester, _Way.ctrlFLater);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'ндфо');
    expect(_search(screen).hasFocus, isTrue);
    expect(_search(screen).text, 'ндфо');
    // None of them reached the list the keyboard was in.
    expect(screen, showsText('список: ; Enter: 0'));
  });

  testWidgets('the same on the desktop: the field that comes later gets '
      'what was typed before it', (tester) async {
    final screen = await _pump(tester, _Way.ctrlFLater, web: false);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'ндфо');
    expect(_search(screen).text, 'ндфо');
  });

  testWidgets('a letter that starts the search: it and the next ones go '
      'after the query', (tester) async {
    final screen = await _pump(tester, _Way.letter, query: 'бан');
    await screen.keys.typeKeys('ки', settle: false);
    await screen.settle();
    expect(_search(screen).hasFocus, isTrue);
    expect(_search(screen).text, 'банки');
  });

  testWidgets('Backspace typed at once takes a letter off', (tester) async {
    final screen = await _pump(tester, _Way.ctrlFLater);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'ндфу');
    await screen.keys.send(LogicalKeyboardKey.backspace);
    await screen.keys.typeKeys('о', settle: false);
    await screen.settle();
    expect(_search(screen).text, 'ндфо');
  });

  // A Backspace kept before the field had the focus, with nothing typed before
  // it, must not be dropped, or the query stays.
  testWidgets('Ctrl+F and Backspace at once: the query Ctrl+F selected is '
      'taken off', (tester) async {
    final screen = await _pump(tester, _Way.ctrlFLater, query: 'каса');
    await screen.keys.down(LogicalKeyboardKey.controlLeft);
    await screen.keys.send(LogicalKeyboardKey.keyF);
    await screen.keys.up(LogicalKeyboardKey.controlLeft);
    await screen.keys.send(LogicalKeyboardKey.backspace);
    await screen.settle();
    expect(_search(screen).hasFocus, isTrue);
    expect(_search(screen).text, '');
  });

  testWidgets('a letter that starts the search and two Backspace at once: '
      'the second takes a letter of the query off', (tester) async {
    final screen = await _pump(tester, _Way.letter, query: 'бан');
    await screen.keys.typeKeys('к', settle: false);
    await screen.keys.send(LogicalKeyboardKey.backspace);
    await screen.keys.send(LogicalKeyboardKey.backspace);
    await screen.settle();
    expect(_search(screen).text, 'ба');
  });

  testWidgets('the keyboard goes into another text field: what was kept is '
      'not typed there', (tester) async {
    final screen = await _pump(tester, _Way.ctrlFLater, focusesOther: true);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'аб');
    expect(screen, showsText('інше: '));
    expect(screen, showsText('список: ; Enter: 0'));
    expect(_search(screen).text, '');
    expect(TypedIntoField.active, isFalse);
  });

  testWidgets('the browser\'s input may be the field\'s two frames after the '
      'focus, not one', (tester) async {
    final screen = await _pump(tester, _Way.ctrlF);
    await screen.keys.down(LogicalKeyboardKey.controlLeft);
    await screen.keys.send(LogicalKeyboardKey.keyF);
    await screen.keys.up(LogicalKeyboardKey.controlLeft);
    await screen.pump();
    browserTextFieldHasFocus = () => true;
    // One frame after the focus: the client still types the key.
    await screen.keys.typeKeys('є', settle: false);
    expect(_search(screen).text, 'є');
    expect(TypedIntoField.active, isTrue);
    await screen.pump();
    // The browser types this one itself (a test types nothing for a key).
    await screen.keys.typeKeys('с', settle: false);
    await screen.settle();
    expect(_search(screen).text, 'є');
    expect(TypedIntoField.active, isFalse);
  });

  testWidgets('Enter typed at once comes after the letters, as the field\'s '
      'Enter', (tester) async {
    final screen = await _pump(tester, _Way.ctrlF);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'єсв');
    await screen.keys.send(LogicalKeyboardKey.enter);
    await screen.settle();
    expect(_search(screen).text, 'єсв');
    expect(screen, showsText('список: ; Enter: 1'));
  });

  testWidgets('once the browser\'s input is the field\'s, the keys are the '
      'browser\'s: nothing is typed twice', (tester) async {
    final screen = await _pump(tester, _Way.ctrlF);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'єс');
    browserTextFieldHasFocus = () => true;
    // The browser types this one itself (a test types nothing for a key).
    await screen.keys.typeKeys('в');
    expect(_search(screen).text, 'єс');
    expect(TypedIntoField.active, isFalse);
  });

  testWidgets('the field never gets the focus: the letters go on where they '
      'were going', (tester) async {
    final screen = await _pump(tester, _Way.ctrlF, focusesField: false);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'аб');
    expect(screen, showsText('список: аб; Enter: 0'));
    expect(_search(screen).text, '');
  });

  testWidgets('a field one cannot type into or that hides what is typed '
      'gets nothing', (tester) async {
    for (final (readOnly, secret) in [(true, false), (false, true)]) {
      final screen = await _pump(
        tester,
        _Way.ctrlF,
        readOnly: readOnly,
        secret: secret,
      );
      await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'аб');
      expect(_search(screen).text, '', reason: 'readOnly $readOnly');
    }
  });

  testWidgets('Esc right after the key: the letters before it go to the '
      'field, nothing after it', (tester) async {
    final screen = await _pump(tester, _Way.ctrlFLater);
    await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'аб');
    await screen.keys.send(LogicalKeyboardKey.escape);
    await screen.keys.typeKeys('в', settle: false);
    await screen.settle();
    expect(_search(screen).text, 'аб');
    expect(TypedIntoField.active, isFalse);
  });

  // Covers keys typed immediately after a click into a field: on the web the
  // browser's input becomes the field's a frame or two after the click, so the
  // keys typed in between reach the field as bare keys.
  group('a click into a text field and the keys at once', () {
    TextFieldHarness other(ScreenHarness screen) =>
        screen.byKey(TextFieldHarness.kind, const Key('other'));

    testWidgets('every letter is in the field it took the keyboard into', (
      tester,
    ) async {
      final screen = await _pump(tester, _Way.ctrlF);
      await other(screen).tapWithoutSettle();
      await screen.keys.typeKeys('смак', settle: false);
      await screen.settle();
      expect(other(screen).hasFocus, isTrue);
      expect(other(screen).text, 'смак');
      // The client types it and does not also pass it to the field as bare
      // keys.
      expect(screen, showsText('інше: '));
      expect(screen, showsText('список: ; Enter: 0'));
    });

    // «click, Ctrl+A, the new date» kept the old one
    testWidgets('Ctrl+A at once selects all of the field: what is typed '
        'next replaces it', (tester) async {
      final screen = await _pump(tester, _Way.ctrlF, query: 'каса');
      await _search(screen).tapWithoutSettle();
      await screen.keys.down(LogicalKeyboardKey.controlLeft);
      await screen.keys.send(LogicalKeyboardKey.keyA);
      await screen.keys.up(LogicalKeyboardKey.controlLeft);
      await screen.keys.typeKeys('банк', settle: false);
      await screen.settle();
      expect(_search(screen).text, 'банк');
    });

    testWidgets('once the browser\'s input is the field\'s, the keys are the '
        'browser\'s', (tester) async {
      final screen = await _pump(tester, _Way.ctrlF);
      await other(screen).tapWithoutSettle();
      await screen.keys.typeKeys('с', settle: false);
      expect(TypedIntoField.active, isTrue);
      browserTextFieldHasFocus = () => true;
      await screen.settle();
      // The browser types this one itself (a test types nothing for a key).
      await screen.keys.typeKeys('м', settle: false);
      await screen.settle();
      expect(other(screen).text, 'с');
      expect(TypedIntoField.active, isFalse);
    });

    testWidgets('a click into the field that has the keyboard already '
        'begins nothing', (tester) async {
      final screen = await _pump(tester, _Way.ctrlF);
      await other(screen).tap();
      // The browser's input is the field's: a key ends what the click began.
      browserTextFieldHasFocus = () => true;
      await screen.keys.typeKeys('с');
      expect(TypedIntoField.active, isFalse);
      browserTextFieldHasFocus = () => false;
      await other(screen).tapWithoutSettle();
      expect(TypedIntoField.active, isFalse);
      await screen.settle();
    });

    testWidgets('not on the desktop: the platform types the keys itself', (
      tester,
    ) async {
      final screen = await _pump(tester, _Way.ctrlF, web: false);
      await other(screen).tapWithoutSettle();
      await screen.keys.typeKeys('с', settle: false);
      expect(TypedIntoField.active, isFalse);
      await screen.settle();
      expect(screen, showsText('інше: с'));
    });
  });

  // On the login screen the user chosen in «Хто ви?» gets a new password field
  // a frame later. What is typed immediately goes into it, a password included,
  // and never anywhere else.
  group('a field that comes later in an area (beginIn)', () {
    // The field built by the single ↓ of a test.
    TextFieldHarness secret(ScreenHarness screen) =>
        screen.byKey(TextFieldHarness.kind, const Key('secret 1'));

    for (final web in [true, false]) {
      testWidgets('${web ? 'the web' : 'the desktop'}: the password typed '
          'at once is in the field, Enter after it is the field\'s', (
        tester,
      ) async {
        final screen = await _pumpArea(tester, web: web);
        await screen.keys.send(LogicalKeyboardKey.arrowDown);
        await screen.keys.typeKeys('demo', settle: false);
        await screen.keys.send(LogicalKeyboardKey.enter);
        await screen.settle();
        expect(secret(screen).hasFocus, isTrue);
        expect(secret(screen).text, 'demo');
        expect(screen, showsText('список: '));
        expect(screen, showsText('інше: ; Enter: 1'));
      });
    }

    // The field that has the keyboard when beginIn is called is the old one —
    // never the target.
    testWidgets('the keyboard in the old password at the call: the keys '
        'typed before the new one comes go into the new one, not the old', (
      tester,
    ) async {
      final screen = await _pumpArea(tester, inField: true);
      final old = secret(screen);
      expect(old.hasFocus, isTrue);
      await old.enterText('old');
      await screen.keys.send(LogicalKeyboardKey.arrowDown);
      await screen.keys.typeKeys('demo', settle: false);
      await screen.settle();
      final now = screen.byKey(TextFieldHarness.kind, const Key('secret 2'));
      expect(now.hasFocus, isTrue);
      expect(now.text, 'demo');
      expect(screen, showsText('список: '));
    });

    testWidgets('no field comes: what was typed is dropped — neither the '
        'list nor another text field gets it', (tester) async {
      for (final toOther in [false, true]) {
        final screen = await _pumpArea(tester, comes: false, toOther: toOther);
        await screen.keys.send(LogicalKeyboardKey.arrowDown);
        await screen.keys.typeKeys('demo', settle: false);
        await screen.settle();
        expect(screen, showsText('список: '), reason: 'toOther $toOther');
        expect(screen, showsText('інше: ; Enter: 0'));
        expect(
          screen.byKey(TextFieldHarness.kind, const Key('other')).text,
          '',
        );
        expect(TypedIntoField.active, isFalse);
      }
    });
  });
}
