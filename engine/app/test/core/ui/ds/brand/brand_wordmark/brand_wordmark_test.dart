// Tests `BrandWordmark`, the word «virno» of the logo in a line of text: its
// proportions at any height, the colour of the surrounding text or the given
// ones, and the name a screen reader hears.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('keeps the proportions of the word, a line of text high by '
      'default; a screen reader hears the label', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          BrandWordmark(key: Key('line'), label: 'virno'),
          BrandWordmark(key: Key('big'), label: 'virno', height: 40),
        ],
      ),
    );
    final line = screen.byKey(BrandWordmarkHarness.kind, const Key('line'));
    final big = screen.byKey(BrandWordmarkHarness.kind, const Key('big'));
    // The view box of logo.svg: 592,9 × 150.
    expect(line.size.height, BrandWordmark.lineHeight);
    expect(line.size.width, closeTo(12 * 592.9 / 150, 0.01));
    expect(big.size.width, closeTo(40 * 592.9 / 150, 0.01));
    expect(line.semanticsLabel, 'virno');
  });

  testWidgets('takes the colour of the text around it, or the one given', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          DefaultTextStyle(
            style: TextStyle(color: Color(0xFF123456)),
            child: BrandWordmark(key: Key('text'), label: 'virno'),
          ),
          BrandWordmark(
            key: Key('given'),
            label: 'virno',
            color: Color(0xFF654321),
          ),
          BrandWordmark(
            key: Key('two'),
            label: 'virno',
            color: Color(0xFF654321),
            tickColor: Color(0xFF5A3FBF),
          ),
        ],
      ),
    );
    (Color, Color) painted(String key) {
      final word = screen.byKey(BrandWordmarkHarness.kind, Key(key));
      return (word.color, word.tickColor);
    }

    const text = Color(0xFF123456), given = Color(0xFF654321);
    expect(painted('text'), (text, text));
    expect(painted('given'), (given, given));
    expect(painted('two'), (given, const Color(0xFF5A3FBF)));
  });
}
