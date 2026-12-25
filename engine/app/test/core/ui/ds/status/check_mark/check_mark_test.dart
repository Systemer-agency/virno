// Tests `CheckMark`, the signature motion of the program: a mark that becomes
// shown is written from left to right, one that was there is simply there, and
// nothing around it moves.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  Future<CheckMarkHarness> pump(WidgetTester tester, Widget mark) async =>
      (await pumpComponent(
        tester,
        mark,
        settle: false,
      )).first(CheckMarkHarness.kind);

  testWidgets('a mark that was there is simply there, in the green of the '
      'check mark', (tester) async {
    final mark = await pump(tester, const CheckMark());
    expect(mark.written, 1);
    expect(tester.hasRunningAnimations, isFalse);
    expect(mark.color, DsColors.virno.check);
    expect(mark.size, const Size.square(DsStatus.icon));
  });

  testWidgets('shown in answer to an action, it is written in 420 ms and '
      'keeps its place', (tester) async {
    final mark = await pump(tester, const CheckMark(shown: false));
    final place = mark.rect;
    expect(mark.written, 0);
    await pump(tester, const CheckMark());
    expect(mark.written, 0);
    var before = 0.0;
    for (var i = 0; i < 4; i++) {
      await tester.pump(DsDuration.check ~/ 5);
      expect(mark.written, greaterThan(before));
      before = mark.written;
    }
    await tester.pump(DsDuration.check ~/ 4);
    expect(mark.written, 1);
    expect(tester.hasRunningAnimations, isFalse);
    expect(mark.rect, place);
    // The brand book: 420 ms.
    expect(DsDuration.check, const Duration(milliseconds: 420));
    // What was undone is gone at once.
    await pump(tester, const CheckMark(shown: false));
    expect(mark.written, 0);
  });

  testWidgets('«writes» asks for the motion from the first frame; with system '
      'animations off the mark is there at once', (tester) async {
    final mark = await pump(tester, const CheckMark(writes: true));
    expect(mark.written, 0);
    await tester.pumpAndSettle();
    expect(mark.written, 1);
    // A new tree: the theme of the test page does not animate between the two.
    await tester.pumpWidget(const SizedBox.shrink());
    final still = await pump(
      tester,
      const MediaQuery(
        key: Key('still'),
        data: MediaQueryData(disableAnimations: true),
        child: CheckMark(writes: true),
      ),
    );
    expect(still.written, 1);
    expect(tester.hasRunningAnimations, isFalse);
  });

  testWidgets('a screen reader hears its word only while it is shown', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final mark = await pump(tester, const CheckMark(semanticLabel: 'Звірено'));
    expect(mark.semanticsLabel, 'Звірено');
    await pump(tester, const CheckMark(shown: false, semanticLabel: 'Звірено'));
    expect(mark.semanticsLabel, isEmpty);
    handle.dispose();
  });
}
