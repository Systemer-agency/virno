// Drives the «Нещодавні» block of a section's workplace.
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/sections/section_page/recent_block/recent_block.dart';

import '../../../../harness_core/harness.dart';

class RecentBlockHarness extends Harness {
  RecentBlockHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RecentBlockHarness>(
    'блок «Нещодавні»',
    _isBlock,
    RecentBlockHarness.new,
  );

  static bool _isBlock(Widget w) => w is RecentBlock;

  SectionTitleHarness get title =>
      byKey(SectionTitleHarness.kind, const Key('ws-recent-title'));

  /// «Останні в розділі» — shown with «Усі».
  WidgetHarness get caption =>
      byKey(WidgetHarness.kind, const Key('ws-recent-caption'));

  /// «Тут з'являться документи, які ви відкриватимете», shown while the user
  /// has opened no document of the section.
  WidgetHarness get hint =>
      byKey(WidgetHarness.kind, const Key('ws-recent-hint'));

  /// The switch «Мої · Усі».
  AppSegmentedHarness get mode => first(AppSegmentedHarness.kind);

  /// «Усі документи розділу».
  ButtonHarness get allDocuments => button(const Key('ws-recent-all'));

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// Puts a finger on the first row (card) of the block and moves it [by] in
  /// steps of a frame each, as a hand moves, then lifts it without a fling.
  Future<void> swipe(Offset by) async {
    await HarnessFinger.press(() async {
      final finger = await tester.startGesture(
        table.row(0).center,
        kind: PointerDeviceKind.touch,
      );
      const steps = 20;
      for (var i = 0; i < steps; i++) {
        await finger.moveBy(by / steps.toDouble());
        await tester.pump(const Duration(milliseconds: 16));
      }
      await tester.pump(const Duration(milliseconds: 200));
      await finger.up();
    });
    await settle();
  }
}
