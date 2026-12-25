// Tests `BrandWordmark`, the word «virno» of the logo in a line of text: its
// proportions at any height, never narrower than the brand book allows, the
// check mark written when asked, and the name a screen reader hears.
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
    expect(line.size.height, BrandWordmark.lineHeight);
    expect(line.size.width, closeTo(BrandWordmark.widthOf(29), 0.01));
    expect(big.size.width, closeTo(BrandWordmark.widthOf(40), 0.01));
    // The brand book: a logo narrower than 72 px does not read.
    expect(line.size.width, greaterThanOrEqualTo(72));
    expect(line.semanticsLabel, 'virno');
    expect(line.logo.written, 1);
  });

  testWidgets('writes the check mark when asked', (tester) async {
    final screen = await pumpComponent(
      tester,
      const BrandWordmark(label: 'virno', writes: true),
      settle: false,
    );
    final word = screen.first(BrandWordmarkHarness.kind);
    expect(word.logo.written, 0);
    await tester.pumpAndSettle();
    expect(word.logo.written, 1);
  });
}
