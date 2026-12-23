// Tests the base of the harness library: lookups, re-querying getters, failure
// messages, state, matchers and the keyboard.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';

import 'harness.dart';

class _Counter extends StatefulWidget {
  const _Counter();

  @override
  State<_Counter> createState() => _CounterState();
}

class _CounterState extends State<_Counter> {
  int _n = 0;

  @override
  Widget build(BuildContext context) => Column(
    children: [
      Text('$_n', key: const Key('count')),
      FilledButton(
        key: const Key('inc'),
        onPressed: () => setState(() => _n++),
        child: const Text('Додати'),
      ),
      const OutlinedButton(
        key: Key('off'),
        onPressed: null,
        child: Text('Вимкнено'),
      ),
      const Tooltip(message: 'Підказка', child: Text('Із підказкою')),
      TextButton(onPressed: () {}, child: const Text('Додати ще')),
    ],
  );
}

Future<ScreenHarness> _pump(WidgetTester tester, Widget child) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: child),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester);
}

void main() {
  testWidgets('lookups by kind, key and condition; getters re-query', (
    tester,
  ) async {
    final screen = await _pump(tester, const _Counter());
    final count = screen.byKey(WidgetHarness.kind, const Key('count'));
    final inc = screen.byKey(ButtonHarness.kind, const Key('inc'));
    expect(count.value, '0');
    await inc.tap();
    await inc.tap();
    // The same harness reads the rebuilt tree.
    expect(count.value, '2');

    expect(screen.count(ButtonHarness.kind), 3);
    expect(screen.all(ButtonHarness.kind).map((b) => b.label), [
      'Додати',
      'Вимкнено',
      'Додати ще',
    ]);
    expect(screen.first(ButtonHarness.kind).label, 'Додати');
    expect(screen.last(ButtonHarness.kind).label, 'Додати ще');
    expect(screen.at(ButtonHarness.kind, 1).label, 'Вимкнено');
    expect(
      screen.where(ButtonHarness.kind, (b) => b.label == 'Додати ще').look,
      ButtonLook.text,
    );
    expect(screen.maybe(DenseTableHarness.kind), isNull);
    expect(screen.has(ButtonHarness.kind), isTrue);
    expect(
      () => screen.single(ButtonHarness.kind),
      throwsA(isA<HarnessFailure>()),
    );
  });

  testWidgets('failures say what, how and under what; and what there is', (
    tester,
  ) async {
    final screen = await _pump(tester, const _Counter());
    final missing = screen.byKey(ButtonHarness.kind, const Key('nope'));
    expect(missing, isNotShown);
    expect(
      missing.tap,
      throwsA(
        isA<HarnessFailure>().having(
          (f) => f.message,
          'message',
          allOf(
            contains('не знайдено «кнопка» за ключем'),
            contains('nope'),
            contains("Тут є «кнопка»: 3, ключі: «[<'inc'>]»"),
          ),
        ),
      ),
    );
    // A nested lookup names its parent.
    final nested = screen
        .byKey(ButtonHarness.kind, const Key('off'))
        .byKey(WidgetHarness.kind, const Key('x'));
    expect(
      () => nested.element,
      throwsA(
        isA<HarnessFailure>().having(
          (f) => f.message,
          'message',
          contains("під «кнопка» за ключем [<'off'>]"),
        ),
      ),
    );
    // A field lookup lists the fields there are.
    expect(
      () => screen.field('counterparty').text,
      throwsA(
        isA<HarnessFailure>().having(
          (f) => f.message,
          'message',
          contains('Тут немає жодного поля'),
        ),
      ),
    );
  });

  testWidgets('state: exists, visible, enabled, focus, text, size', (
    tester,
  ) async {
    final screen = await _pump(tester, const _Counter());
    final inc = screen.byKey(ButtonHarness.kind, const Key('inc'));
    final off = screen.byKey(ButtonHarness.kind, const Key('off'));
    expect(inc.exists, isTrue);
    expect(inc.isVisible, isTrue);
    expect(inc.isEnabled, isTrue);
    expect(off.isEnabled, isFalse);
    expect(inc.size.height, greaterThan(0));
    expect(inc.rect.width, inc.size.width);
    expect(inc.hasFocus, isFalse);
    await inc.focus();
    expect(inc.hasFocus, isTrue);

    expect(screen.countText('Додати'), 1);
    expect(screen.hasText('Додати ще'), isTrue);
    expect(screen.hasTextContaining('Дода'), isTrue);
    expect(screen.countTextContaining('Дода'), 2);
    expect(screen.hasTooltip('Підказка'), isTrue);
    expect(inc.text, 'Додати');
    expect(screen.texts, containsAll(['0', 'Додати', 'Вимкнено']));
  });

  testWidgets('matchers: text, tooltip, presence; mismatches show the text', (
    tester,
  ) async {
    final screen = await _pump(tester, const _Counter());
    expect(screen, showsText('Додати'));
    expect(screen, showsText('Дода', times: 0));
    expect(screen, hidesText('Видалити'));
    expect(screen, showsTextContaining('Дода', times: 2));
    expect(screen, showsTextContaining('Дода', times: null));
    expect(screen, hidesTextContaining('Видал'));
    expect(screen, showsTooltip('Підказка'));
    expect(screen, hidesTooltip('Інша'));
    expect(screen.byKey(ButtonHarness.kind, const Key('inc')), isShown);
    expect(screen.byKey(ButtonHarness.kind, const Key('no')), isNotShown);

    expect(
      () => expect(screen, showsText('Видалити')),
      throwsA(
        isA<TestFailure>().having(
          (f) => f.message,
          'message',
          allOf(contains('знайдено 0 раз'), contains('видно: «0», «Додати»')),
        ),
      ),
    );
  });

  testWidgets('keyboard: named keys of keyboard.md reach the focus', (
    tester,
  ) async {
    final log = <String>[];
    void on(String name) => log.add(name);
    final screen = await _pump(
      tester,
      CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.keyS, control: true): () =>
              on('save'),
          const SingleActivator(LogicalKeyboardKey.enter, control: true): () =>
              on('submit'),
          const SingleActivator(LogicalKeyboardKey.f4, shift: true): () =>
              on('clear'),
          const SingleActivator(LogicalKeyboardKey.f4): () => on('picker'),
          const SingleActivator(
            LogicalKeyboardKey.f4,
            control: true,
            shift: true,
          ): () =>
              on('item'),
          const SingleActivator(LogicalKeyboardKey.insert): () => on('insert'),
          const SingleActivator(LogicalKeyboardKey.f9): () => on('copy'),
          const SingleActivator(LogicalKeyboardKey.delete): () => on('delete'),
          const SingleActivator(LogicalKeyboardKey.keyF, alt: true): () =>
              on('command'),
          const SingleActivator(LogicalKeyboardKey.digit4, alt: true): () =>
              on('section 4'),
          const SingleActivator(
            LogicalKeyboardKey.pageDown,
            control: true,
          ): () =>
              on('next tab'),
          const SingleActivator(
            LogicalKeyboardKey.keyD,
            control: true,
            shift: true,
          ): () =>
              on('postings'),
        },
        child: const Focus(autofocus: true, child: SizedBox.expand()),
      ),
    );
    final keys = screen.keys;
    await keys.save();
    await keys.submit();
    await keys.post();
    await keys.clear();
    await keys.openPicker();
    await keys.openItem();
    await keys.insertRow();
    await keys.copyRow();
    await keys.deleteRow();
    await keys.firstCommand();
    await keys.section(4);
    await keys.nextTab();
    await keys.togglePostings();
    expect(log, [
      'save',
      'submit',
      'submit',
      'clear',
      'picker',
      'item',
      'insert',
      'copy',
      'delete',
      'command',
      'section 4',
      'next tab',
      'postings',
    ]);
  });

  testWidgets('typing: key by key (Cyrillic too) and the IME way', (
    tester,
  ) async {
    final typed = StringBuffer();
    final screen = await _pump(
      tester,
      Column(
        children: [
          Focus(
            key: const Key('keys'),
            autofocus: true,
            onKeyEvent: (_, e) {
              if (e is KeyDownEvent && e.character != null) {
                typed.write(e.character);
              }
              return KeyEventResult.handled;
            },
            child: const SizedBox(width: 100, height: 40),
          ),
          const TextField(decoration: InputDecoration(labelText: 'Назва')),
        ],
      ),
    );
    // Key events with characters: what grids and pickers react to.
    await screen.typeKeys('Ціна 12');
    expect(typed.toString(), 'Ціна 12');
    // A text field takes its text from the input method.
    final field = screen.textField('Назва');
    await field.enterText('ще раз');
    expect(field.text, 'ще раз');
    await screen.typeText('замінено');
    expect(field.text, 'замінено');
    expect(field.label, 'Назва');
    expect(field.hasFocus, isTrue);
  });

  testWidgets('the mouse: hover enters, a click lands where it hovers', (
    tester,
  ) async {
    var entered = 0;
    var clicks = 0;
    final screen = await _pump(
      tester,
      MouseRegion(
        key: const Key('region'),
        onEnter: (_) => entered++,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => clicks++,
          child: const SizedBox(width: 120, height: 40),
        ),
      ),
    );
    final region = screen.byKey(WidgetHarness.kind, const Key('region'));
    await region.hover();
    expect(entered, 1);
    await region.click();
    expect(clicks, 1);
    // It is the same mouse, so there is no second enter.
    expect(entered, 1);
  });

  test('keyOfCharacter: Latin, digits, signs and ЙЦУКЕН', () {
    expect(keyOfCharacter('a'), LogicalKeyboardKey.keyA);
    expect(keyOfCharacter('Z'), LogicalKeyboardKey.keyZ);
    expect(keyOfCharacter('7'), LogicalKeyboardKey.digit7);
    expect(keyOfCharacter('+'), LogicalKeyboardKey.add);
    expect(keyOfCharacter('т'), LogicalKeyboardKey.keyN);
    expect(keyOfCharacter('Ц'), LogicalKeyboardKey.keyW);
    expect(keyOfCharacter('с'), LogicalKeyboardKey.keyC);
    expect(keyOfCharacter('є'), LogicalKeyboardKey.quote);
    expect(() => keyOfCharacter('€'), throwsArgumentError);
  });
}
