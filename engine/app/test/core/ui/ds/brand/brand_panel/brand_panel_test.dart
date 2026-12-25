// Tests `BrandPanel`, the green band of the login window: the large check mark
// is written once and nothing else moves; the words read; in a low window
// everything can be scrolled to.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _panel = BrandPanel(
  title: 'Бухгалтерія',
  text: 'Від документа до звітності',
  points: ['Проводки видно одразу', 'База на вашому комп’ютері'],
);

void main() {
  testWidgets('the check mark is written once; the words are there from the '
      'first frame', (tester) async {
    final screen = await pumpComponent(tester, _panel, settle: false);
    final panel = screen.first(BrandPanelHarness.kind);
    expect(panel.mark.written, 0);
    expect(panel, showsText('Бухгалтерія'));
    final places = [for (final p in panel.points) panel.textOf(p).rect];
    await tester.pump(DsDuration.check ~/ 2);
    expect(panel.mark.written, inExclusiveRange(0, 1));
    await tester.pumpAndSettle();
    expect(panel.mark.written, 1);
    expect([for (final p in panel.points) panel.textOf(p).rect], places);
  });

  testWidgets('system animations off: the mark is there at once', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const MediaQuery(
        data: MediaQueryData(disableAnimations: true),
        child: _panel,
      ),
      settle: false,
    );
    expect(screen.first(BrandPanelHarness.kind).mark.written, 1);
  });

  testWidgets('the green of the identity with a white mark on it', (
    tester,
  ) async {
    final screen = await pumpComponent(tester, _panel);
    final panel = screen.first(BrandPanelHarness.kind);
    expect(panel.ground, DsColors.virno.brandGround);
    expect(panel.mark.color, DsColors.virno.brandGroundCheck);
  });

  testWidgets('in a low window it scrolls and nothing is cut', (tester) async {
    final screen = await pumpComponent(
      tester,
      _panel,
      window: const Size(700, 260),
    );
    expect(tester.takeException(), isNull);
    final panel = screen.first(BrandPanelHarness.kind);
    final last = panel.textOf(panel.points.last);
    await last.ensureVisible();
    expect(last.isVisible, isTrue);
  });
}
