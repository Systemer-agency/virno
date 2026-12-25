import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

/// [child] as with the system animations off.
Widget _still(Widget child) => MediaQuery(
  data: const MediaQueryData(disableAnimations: true),
  child: child,
);

const _panel = BrandPanel(
  title: 'Бухгалтерія',
  text: 'Від документа до звітності',
  points: [
    (Icons.receipt_long_outlined, 'Проводки видно одразу'),
    (Icons.lock_outline, 'База на вашому комп’ютері'),
  ],
);

void main() {
  testWidgets('the logo writes itself, then the words come in one after '
      'another, and everything stands still', (tester) async {
    final screen = await pumpComponent(tester, _panel, settle: false);
    final panel = screen.first(BrandPanelHarness.kind);
    expect(panel.logo.shown, 0);
    await tester.pump(DsDuration.draw ~/ 2);
    expect(panel.logo.shown, inExclusiveRange(0, 1));
    final orders = [for (final b in panel.blocks) b.index];
    expect(orders, [...orders]..sort());
    await tester.pumpAndSettle();
    expect(panel.logo.shown, 1);
    expect(panel, showsText('Бухгалтерія'));
    for (final p in panel.points) {
      expect(panel, showsText(p));
    }
  });

  testWidgets('system animations off: all of it is there at once', (
    tester,
  ) async {
    final screen = await pumpComponent(tester, _still(_panel), settle: false);
    final panel = screen.first(BrandPanelHarness.kind);
    expect(panel.logo.shown, 1);
    expect([for (final b in panel.blocks) b.isMoving], everyElement(isFalse));
  });

  testWidgets('in a low window it scrolls and nothing is cut', (tester) async {
    final screen = await pumpComponent(
      tester,
      _panel,
      window: const Size(700, 260),
    );
    expect(tester.takeException(), isNull);
    final last = screen.first(BrandPanelHarness.kind).blocks.last;
    await last.ensureVisible();
    expect(last.isVisible, isTrue);
  });

  testWidgets('the backdrop and the logo work without the panel: the first '
      'start puts its card on them', (tester) async {
    final screen = await pumpComponent(
      tester,
      const BrandBackdrop(
        child: Center(
          child: BrandLogoWriting(
            height: 40,
            color: Colors.white,
            tickColor: Colors.white,
          ),
        ),
      ),
    );
    final backdrop = screen.first(BrandBackdropHarness.kind);
    expect(backdrop.surface, DsColors.of(backdrop.element).navSurface);
    final logo = screen.first(BrandLogoWritingHarness.kind);
    expect(logo.shown, 1);
    expect(backdrop.rect.center.dy, closeTo(logo.rect.center.dy, 1));
  });
}
