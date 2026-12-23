// Tests `MarkedImage`: the screenshot with its marks at the size the area
// allows, with proportions kept; it is drawn on only with a tool.
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/png.dart';
import '../../gallery_harness.dart';

const _marks = [
  ScreenshotMark(MarkTool.rect, Offset(100, 100), Offset(500, 300)),
];

void main() {
  late Uint8List png;

  testWidgets('a preview 140 px high at the start of its row, as wide as '
      'its proportions; the marks it is given; no drawing', (tester) async {
    png = (await tester.runAsync(() => solidPng(1600, 1000)))!;
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 600,
        child: SizedBox(
          height: DsSize.screenshotPreview,
          child: MarkedImage(
            key: const Key('preview'),
            png: png,
            marks: _marks,
            alignment: AlignmentDirectional.centerStart,
          ),
        ),
      ),
    );
    final image = screen.byKey(MarkedImageHarness.kind, const Key('preview'));
    expect(image.pixelSize, const Size(1600, 1000));
    expect(image.pictureRect, const Rect.fromLTWH(0, 0, 224, 140));
    expect(image.marks, _marks);
    expect(image.isDrawable, isFalse);
    await image.draw(const Offset(10, 10), const Offset(1500, 900));
    expect(image.marks, _marks);
  });

  testWidgets('with a tool a drag gives the mark in pixels of the picture', (
    tester,
  ) async {
    png = (await tester.runAsync(() => solidPng(1600, 1000)))!;
    final made = <ScreenshotMark>[];
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 800,
        height: 600,
        child: MarkedImage(
          key: const Key('canvas'),
          png: png,
          tool: MarkTool.oval,
          onMark: made.add,
        ),
      ),
    );
    final image = screen.byKey(MarkedImageHarness.kind, const Key('canvas'));
    // Centred in its place: 800 × 500 in 800 × 600.
    expect(image.pictureRect, const Rect.fromLTWH(0, 50, 800, 500));
    expect(image.scale, 0.5);
    await image.dragOnScreen(const Offset(100, 200), const Offset(300, 400));
    expect(made, [
      const ScreenshotMark(MarkTool.oval, Offset(200, 300), Offset(600, 700)),
    ]);
  });
}
