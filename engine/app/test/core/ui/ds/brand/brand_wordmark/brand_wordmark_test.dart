// Tests `BrandWordmark`, the word «chek chek» of the logo in one line
// (`logo-h.svg`): its proportions at any height, the colour of the surrounding
// text or the given one, and the name a screen reader hears.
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
          BrandWordmark(key: Key('line'), label: 'chek chek'),
          BrandWordmark(key: Key('big'), label: 'chek chek', height: 40),
        ],
      ),
    );
    final line = screen.byKey(BrandWordmarkHarness.kind, const Key('line'));
    final big = screen.byKey(BrandWordmarkHarness.kind, const Key('big'));
    // The view box of logo-h.svg: 970,7 × 151,5.
    expect(line.size.height, BrandWordmark.lineHeight);
    expect(line.size.width, closeTo(16 * 970.7 / 151.5, 0.01));
    expect(big.size.width, closeTo(40 * 970.7 / 151.5, 0.01));
    expect(line.semanticsLabel, 'chek chek');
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
            child: BrandWordmark(key: Key('text'), label: 'chek chek'),
          ),
          BrandWordmark(
            key: Key('given'),
            label: 'chek chek',
            color: Color(0xFF654321),
          ),
        ],
      ),
    );
    expect(
      screen.byKey(BrandWordmarkHarness.kind, const Key('text')).color,
      const Color(0xFF123456),
    );
    expect(
      screen.byKey(BrandWordmarkHarness.kind, const Key('given')).color,
      const Color(0xFF654321),
    );
  });
}
