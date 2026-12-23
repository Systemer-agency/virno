// `OverflowText`: the full text on hover only when it is cut; an explicit
// tooltip always.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/overflow_text/overflow_text.dart';

import '../../../harness_core/harness.dart';
import 'overflow_text_harness.dart';

const _long = 'Вхідна податкова накладна від постачальника послуг';

Future<OverflowTextHarness> _pump(
  WidgetTester tester,
  double width,
  OverflowText text,
) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: Center(
          child: SizedBox(width: width, child: text),
        ),
      ),
    ),
  );
  return ScreenHarness(tester).first(OverflowTextHarness.kind);
}

void main() {
  testWidgets('a text that fits has no tooltip', (tester) async {
    final text = await _pump(tester, 800, const OverflowText('Каса'));
    expect(text.fullText, 'Каса');
    expect(text.tooltip, isNull);
  });

  testWidgets('a cut text shows its full text on hover', (tester) async {
    final text = await _pump(tester, 120, const OverflowText(_long));
    expect(text.tooltip, _long);
  });

  // A cut text must not say its words twice, once as the text and once as a
  // tooltip with the same words; otherwise a table cell in a narrow column
  // would read «312 Поточні…\n312 Поточні…» in the browser.
  testWidgets('a cut text is said once, as when it fits', (tester) async {
    final cut = await _pump(tester, 120, const OverflowText(_long));
    expect(cut.spoken, _long);
    final whole = await _pump(tester, 800, const OverflowText(_long));
    expect(whole.spoken, _long);
  });

  testWidgets('a text with a style to wrap in takes a line more before it is '
      'cut', (tester) async {
    const wrap = TextStyle(fontSize: 10);
    const text = OverflowText(
      _long,
      style: TextStyle(fontSize: 14),
      wrapStyle: wrap,
    );
    // The test font: a letter is as wide as the size of the font.
    final one = await _pump(tester, 14.0 * _long.length + 1, text);
    expect(one.shownLines, 1);
    expect(one.tooltip, isNull);
    final two = await _pump(tester, 10.0 * _long.length * 0.7, text);
    expect(two.shownLines, 2);
    expect(two.tooltip, isNull);
    final cut = await _pump(tester, 10.0 * _long.length * 0.3, text);
    expect(cut.shownLines, 2);
    expect(cut.tooltip, _long);
  });

  testWidgets('an explicit tooltip is shown even when the text fits', (
    tester,
  ) async {
    final text = await _pump(
      tester,
      800,
      const OverflowText('Каса', tooltip: 'Рахунок 301'),
    );
    expect(text.tooltip, 'Рахунок 301');
  });
}
