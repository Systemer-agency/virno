// Tests `BrandLogo`, the logo «virno»: its proportions at any height, its two
// colours on a sheet and on the side panel, the check mark that is written once,
// and the name a screen reader hears.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('keeps the proportions of the logo at any height', (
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
    const size = BrandOutlines.logoSize;
    expect(small.size.height, BrandLogo.panelHeight);
    for (final logo in [small, big]) {
      expect(
        logo.size.width,
        closeTo(logo.size.height * size.width / size.height, 0.01),
      );
      expect(logo.markOnly, isFalse);
    }
    // The brand book: a logo narrower than 72 px does not read.
    expect(small.size.width, greaterThanOrEqualTo(72));
  });

  testWidgets('the mark is the check mark alone, in its own proportions; a '
      'screen reader still hears the name', (tester) async {
    final handle = tester.ensureSemantics();
    final screen = await pumpComponent(tester, const BrandLogo.mark());
    final mark = screen.first(BrandLogoHarness.kind);
    const box = BrandOutlines.tickBox;
    expect(mark.markOnly, isTrue);
    expect(mark.size.height, BrandLogo.markHeight);
    expect(
      mark.size.width,
      closeTo(BrandLogo.markHeight * box.width / box.height, 0.01),
    );
    expect(mark.semanticsLabel, 'virno');
    handle.dispose();
  });

  testWidgets('green check mark and ink letters on a sheet, the colours of '
      'the panel on the panel', (tester) async {
    for (final variant in AppThemeVariant.values) {
      final screen = await pumpComponent(
        tester,
        const Column(
          children: [
            BrandLogo(key: Key('sheet')),
            BrandLogo(key: Key('panel'), onPanel: true),
          ],
        ),
        theme: AppTheme.of(variant),
      );
      final sheet = screen.byKey(BrandLogoHarness.kind, const Key('sheet'));
      final panel = screen.byKey(BrandLogoHarness.kind, const Key('panel'));
      final spec = variant.spec;
      expect(sheet.letters, spec.scheme.onSurface, reason: variant.name);
      expect(sheet.check, spec.colors.check, reason: variant.name);
      expect(panel.letters, spec.colors.navBrand, reason: variant.name);
      expect(panel.check, spec.colors.navCheck, reason: variant.name);
    }
  });

  testWidgets('the check mark is written once, after the letters are there', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const BrandLogo(writes: true),
      settle: false,
    );
    final logo = screen.first(BrandLogoHarness.kind);
    expect(logo.written, 0);
    await tester.pump(DsDuration.check ~/ 4);
    expect(logo.written, inExclusiveRange(0, 1));
    await tester.pump(DsDuration.check);
    expect(logo.written, 1);
    expect(tester.hasRunningAnimations, isFalse);
  });

  testWidgets('with system animations off, and without being asked to write, '
      'the logo is whole at once', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Column(
        children: [
          BrandLogo(key: Key('plain')),
          MediaQuery(
            data: MediaQueryData(disableAnimations: true),
            child: BrandLogo(key: Key('still'), writes: true),
          ),
        ],
      ),
      settle: false,
    );
    for (final key in ['plain', 'still']) {
      expect(screen.byKey(BrandLogoHarness.kind, Key(key)).written, 1);
    }
  });

  testWidgets('a screen reader hears «virno»', (tester) async {
    final handle = tester.ensureSemantics();
    final screen = await pumpComponent(tester, const BrandLogo());
    expect(screen.first(BrandLogoHarness.kind).semanticsLabel, 'virno');
    handle.dispose();
  });
}
