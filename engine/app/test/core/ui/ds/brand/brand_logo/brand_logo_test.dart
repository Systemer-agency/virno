// Tests `BrandLogo`, the logo «virno»: its proportions at any height, the theme
// colour or the given one, and the name a screen reader hears.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('keeps the proportions of the logo, 24 px high by default', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          BrandLogo(key: Key('default')),
          BrandLogo(key: Key('big'), height: 60),
        ],
      ),
    );
    final small = screen.byKey(BrandLogoHarness.kind, const Key('default'));
    final big = screen.byKey(BrandLogoHarness.kind, const Key('big'));
    // The view box of logo.svg: 485,9 × 150.
    expect(small.size.height, BrandLogo.minHeight);
    expect(small.size.width, closeTo(24 * 485.9 / 150, 0.01));
    expect(big.size.width, closeTo(60 * 485.9 / 150, 0.01));
    // The brand book: a logo narrower than 72 px does not read.
    expect(small.size.width, greaterThanOrEqualTo(72));
    expect(small.markOnly, isFalse);
  });

  testWidgets('the mark is the check mark alone, in its own proportions; a '
      'screen reader still hears the name', (tester) async {
    final handle = tester.ensureSemantics();
    final screen = await pumpComponent(tester, const BrandLogo.mark());
    final mark = screen.first(BrandLogoHarness.kind);
    const box = BrandOutlines.tickBox;
    expect(mark.markOnly, isTrue);
    expect(mark.size.height, BrandLogo.compactHeight);
    expect(
      mark.size.width,
      closeTo(BrandLogo.compactHeight * box.width / box.height, 0.01),
    );
    expect(mark.semanticsLabel, 'virno');
    handle.dispose();
  });

  testWidgets('is painted in the brand colour of the theme, the text colour '
      'where that would not read, or the colour given', (tester) async {
    Future<Color> colorIn(AppThemeVariant variant) async {
      final screen = await pumpComponent(
        tester,
        const BrandLogo(),
        theme: AppTheme.of(variant),
      );
      return screen.first(BrandLogoHarness.kind).color;
    }

    // The identity: the white logo of the menu is fir on a sheet.
    expect(await colorIn(AppThemeVariant.virno), const Color(0xFF12382F));
    expect(
      await colorIn(AppThemeVariant.inkwell),
      DsThemes.inkwell.colors.navBrand,
    );
    // The white mark of the navy menu would vanish on a white card.
    expect(
      await colorIn(AppThemeVariant.treasury),
      DsThemes.treasury.scheme.onSurface,
    );
    final screen = await pumpComponent(
      tester,
      const BrandLogo(color: Colors.white),
    );
    expect(screen.first(BrandLogoHarness.kind).color, Colors.white);
  });

  testWidgets('a screen reader hears «virno»', (tester) async {
    final handle = tester.ensureSemantics();
    final screen = await pumpComponent(tester, const BrandLogo());
    expect(screen.first(BrandLogoHarness.kind).semanticsLabel, 'virno');
    handle.dispose();
  });
}
