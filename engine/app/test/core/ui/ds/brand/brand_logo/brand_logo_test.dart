// Tests `BrandLogo`, the vertical «chek / chek» of the brand identity: its
// proportions at any height, the theme colour or the given one, and the name a
// screen reader hears.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('keeps the proportions of the logo, 32 px high by default', (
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
    // The view box of logo.svg: 437,1 × 300.
    expect(small.size.height, BrandLogo.minHeight);
    expect(small.size.width, closeTo(32 * 437.1 / 300, 0.01));
    expect(big.size.width, closeTo(60 * 437.1 / 300, 0.01));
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

    expect(await colorIn(AppThemeVariant.chekchek), const Color(0xFF6C1021));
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

  testWidgets('a screen reader hears «chekchek»', (tester) async {
    final handle = tester.ensureSemantics();
    final screen = await pumpComponent(tester, const BrandLogo());
    expect(screen.first(BrandLogoHarness.kind).semanticsLabel, 'chekchek');
    handle.dispose();
  });
}
