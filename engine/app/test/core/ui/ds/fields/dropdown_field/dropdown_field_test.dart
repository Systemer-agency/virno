// `DsDropdownField`: a list with a label; the menu opens, a choice closes
// it and shows the value.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _years = [
  DropdownMenuItem(value: 2025, child: Text('2025')),
  DropdownMenuItem(value: 2026, child: Text('2026')),
];

void main() {
  testWidgets('opens, chooses, shows the value', (tester) async {
    int? year;
    final screen = await pumpComponent(
      tester,
      StatefulBuilder(
        builder: (context, setState) => SizedBox(
          width: 300,
          child: DsDropdownField<int>(
            key: const Key('year'),
            label: 'Рік',
            value: year,
            items: _years,
            onChanged: (v) => setState(() => year = v),
          ),
        ),
      ),
    );
    final list = screen.byKey(DsDropdownHarness.kind, const Key('year'));
    expect((list.label, list.value, list.isEnabled), ('Рік', '', true));
    expect(list.options, ['2025', '2026']);
    await list.open();
    expect(list.isOpen, isTrue);
    await list.choose('2025');
    expect(list.isOpen, isFalse);
    expect(list.value, '2025');
    expect(year, 2025);
  });

  testWidgets('the field is a focusable node of the semantics tree that '
      'follows the focus; the focus action focuses it, so F4 reaches it '
      '(the web with semantics)', (tester) async {
    final semantics = tester.ensureSemantics();
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: Column(
          children: [
            for (final k in ['a', 'b'])
              DsDropdownField<int>(
                key: Key(k),
                label: k,
                value: 2025,
                items: _years,
                onChanged: (_) {},
              ),
          ],
        ),
      ),
    );
    final a = screen.byKey(DsDropdownHarness.kind, const Key('a'));
    final b = screen.byKey(DsDropdownHarness.kind, const Key('b'));
    expect(a.semanticsNode, isSemantics(isFocusable: true, isFocused: false));
    await b.focusBySemantics();
    expect(b.semanticsNode, isSemantics(isFocusable: true, isFocused: true));
    expect(a.semanticsNode, isSemantics(isFocused: false));
    await b.press(LogicalKeyboardKey.f4);
    expect(b.isOpen, isTrue);
    semantics.dispose();
  });

  // The type filter of a journal (an item is a Tooltip over its
  // text) read «Вид документа fop_declaration» to a screen reader.
  testWidgets('an item wrapped in a tooltip is read and found by its text, '
      'not by its value', (tester) async {
    String? type = 'fop.declaration';
    final screen = await pumpComponent(
      tester,
      StatefulBuilder(
        builder: (context, setState) => SizedBox(
          width: 300,
          child: DsDropdownField<String>(
            key: const Key('type'),
            label: 'Вид документа',
            value: type,
            items: const [
              DropdownMenuItem(
                value: 'fop.declaration',
                child: Tooltip(
                  message: 'Декларації платника ЄП',
                  child: Text('Декларації платника ЄП'),
                ),
              ),
              DropdownMenuItem(
                value: 'cash.bank_receipt',
                child: Tooltip(
                  message: 'Надходження на банківський рахунок',
                  child: Text('Надходження на банківський рахунок'),
                ),
              ),
            ],
            onChanged: (v) => setState(() => type = v),
          ),
        ),
      ),
    );
    final list = screen.byKey(DsDropdownHarness.kind, const Key('type'));
    expect(list.value, 'Декларації платника ЄП');
    await list.focus();
    await list.keys.pressCharacter(LogicalKeyboardKey.keyY, 'н');
    expect(type, 'cash.bank_receipt', reason: 'a letter finds the label');
    expect(list.value, 'Надходження на банківський рахунок');
  });

  // «Частково в оподатковуваних о…» in a 220 px field.
  testWidgets('the open list is as wide as its longest variant', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: 220,
          child: DsDropdownField<String>(
            key: const Key('use'),
            label: 'Використання придбання',
            value: null,
            items: const [
              DropdownMenuItem(value: 'A', child: Text('В оподатковуваних')),
              DropdownMenuItem(
                value: 'B',
                child: Text(
                  'Частково в оподатковуваних операціях, частково — ні',
                ),
              ),
            ],
            onChanged: (_) {},
          ),
        ),
      ),
    );
    final list = screen.byKey(DsDropdownHarness.kind, const Key('use'));
    await list.open();
    expect(list.listWidth, greaterThan(300));
    expect(list.size.width, 220);
  });

  // What a contract kind means, at the bottom of the open list.
  testWidgets('the open list explains the variant under the cursor', (
    tester,
  ) async {
    const hints = {'SALE': 'Розрахунки з покупцем: 361', 'OTHER': null};
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: DsDropdownField<String>(
          key: const Key('kind'),
          label: 'Вид договору',
          value: 'SALE',
          items: const [
            DropdownMenuItem(value: 'SALE', child: Text('З покупцем')),
            DropdownMenuItem(value: 'OTHER', child: Text('Інший')),
          ],
          optionHint: (v) => hints[v],
          onChanged: (_) {},
        ),
      ),
    );
    final list = screen.byKey(DsDropdownHarness.kind, const Key('kind'));
    expect(list.optionHint, '');
    await list.open();
    expect(list.shownOptions, ['З покупцем', 'Інший']);
    expect(list.optionHint, 'Розрахунки з покупцем: 361');
    await list.press(LogicalKeyboardKey.arrowDown);
    expect(list.optionHint, '', reason: '«Інший» has no explanation');
    await list.press(LogicalKeyboardKey.arrowUp);
    expect(list.optionHint, 'Розрахунки з покупцем: 361');
  });

  // An option with an explanation is wrapped in a tooltip: its node in the
  // semantics tree keeps the name as the label and the explanation as the
  // tooltip. The web writes both into the page («explanation\nname»), and the
  // Playwright harness (`oblik.js`, `select`) finds the option by the line with
  // its name.
  testWidgets('a variant with an explanation is named by its label in the '
      'semantics tree, the explanation is its tooltip', (tester) async {
    final semantics = tester.ensureSemantics();
    const hints = {'SALE': 'Розрахунки з покупцем: 361', 'OTHER': null};
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: DsDropdownField<String>(
          key: const Key('kind'),
          label: 'Вид договору',
          value: 'SALE',
          items: const [
            DropdownMenuItem(value: 'SALE', child: Text('З покупцем')),
            DropdownMenuItem(value: 'OTHER', child: Text('Інший')),
          ],
          optionHint: (v) => hints[v],
          onChanged: (_) {},
        ),
      ),
    );
    final list = screen.byKey(DsDropdownHarness.kind, const Key('kind'));
    await list.open();
    expect(list.optionSemantics, [
      (label: 'З покупцем', tooltip: 'Розрахунки з покупцем: 361'),
      (label: 'Інший', tooltip: ''),
    ]);
    semantics.dispose();
  });

  // A script and a screen reader tell the chosen variant of the open list by
  // its node, not only by the value of the field (`option:<value>`).
  testWidgets('the open list says which variant is chosen', (tester) async {
    final semantics = tester.ensureSemantics();
    var value = 'SALE';
    final screen = await pumpComponent(
      tester,
      StatefulBuilder(
        builder: (context, setState) => SizedBox(
          width: 300,
          child: DsDropdownField<String>(
            key: const Key('kind'),
            label: 'Вид договору',
            value: value,
            items: const [
              DropdownMenuItem(value: 'SALE', child: Text('З покупцем')),
              DropdownMenuItem(
                value: 'PURCHASE',
                child: Text('З постачальником'),
              ),
              DropdownMenuItem(value: 'OTHER', child: Text('Інший')),
            ],
            onChanged: (v) => setState(() => value = v!),
          ),
        ),
      ),
    );
    final list = screen.byKey(DsDropdownHarness.kind, const Key('kind'));
    await list.open();
    expect(list.optionChoice, {
      'option:SALE': true,
      'option:PURCHASE': false,
      'option:OTHER': false,
    });
    await list.choose('Інший');
    await list.open();
    expect(list.optionChoice, {
      'option:SALE': false,
      'option:PURCHASE': false,
      'option:OTHER': true,
    });
    semantics.dispose();
  });

  // With «Вид операції» (20 options) and «Податкова група» (11) the list
  // scrolls: the option under the cursor must not be painted in the list's own
  // colour (as it was in «Сучасна»), and a mouse resting over the list must not
  // take the cursor when ↓ scrolls an option under it.
  for (final variant in AppThemeVariant.values) {
    testWidgets('a long list shows the variant under the cursor of ↑ ↓ '
        '(${variant.label})', (tester) async {
      final items = [
        for (var i = 1; i <= 20; i++)
          DropdownMenuItem(value: i, child: Text('Варіант $i')),
      ];
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 300,
          child: DsDropdownField<int>(
            key: const Key('op'),
            label: 'Вид операції',
            value: 2,
            items: items,
            onChanged: (_) {},
          ),
        ),
        theme: AppTheme.of(variant),
      );
      final list = screen.byKey(DsDropdownHarness.kind, const Key('op'));
      await list.open();
      expect(list.cursorRow, (label: 'Варіант 2', whole: true));
      // The cursor stands out from the list: it is not in the list's own
      // colour.
      final cursorColor = list.cursorColor!;
      final background = list.listBackground!;
      expect(
        (cursorColor.computeLuminance() - background.computeLuminance()).abs(),
        greaterThan(0.04),
        reason: 'cursor $cursorColor on the list $background',
      );
      // A mouse resting over the middle of the list.
      await list.restMouseOnList();
      for (var i = 0; i < 12; i++) {
        await list.press(LogicalKeyboardKey.arrowDown);
      }
      expect(list.cursorRow, (label: 'Варіант 14', whole: true));
      for (var i = 0; i < 6; i++) {
        await list.press(LogicalKeyboardKey.arrowDown);
      }
      expect(list.cursorRow, (label: 'Варіант 20', whole: true));
      await list.press(LogicalKeyboardKey.arrowUp);
      expect(list.cursorRow, (label: 'Варіант 19', whole: true));
      await list.press(LogicalKeyboardKey.home);
      expect(list.cursorRow, (label: 'Варіант 1', whole: true));
    });
  }

  testWidgets('without onChanged the list is disabled', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 300,
        child: DsDropdownField<int>(
          label: 'Рік',
          value: 2026,
          items: _years,
          onChanged: null,
        ),
      ),
    );
    final list = screen.first(DsDropdownHarness.kind);
    expect(list.value, '2026');
    expect(list.isEnabled, isFalse);
    // Its value is read as any other: full ink on the grey of a read-only
    // field, not the pale text of a control that is off.
    expect(list.valueInk, list.colorScheme.onSurface);
    expect(list.fill, DsColors.of(list.element).fieldReadOnlyFill);
  });
}
