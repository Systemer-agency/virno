// Tests screenshot marks burned into the PNG (`burnMarks`): the full resolution
// is kept, red appears where the marks are and nothing else changes; the size
// is read from the PNG header; and the mark colour is readable on both the
// light and the dark theme.
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../support/png.dart';

/// The contrast ratio of WCAG 2.1 between two colours.
double _contrast(Color a, Color b) {
  final la = a.computeLuminance();
  final lb = b.computeLuminance();
  final hi = la > lb ? la : lb;
  final lo = la > lb ? lb : la;
  return (hi + 0.05) / (lo + 0.05);
}

void main() {
  testWidgets('the size of a PNG comes from its header', (tester) async {
    final png = (await tester.runAsync(() => solidPng(320, 200)))!;
    expect(pngPixelSize(png), const Size(320, 200));
    expect(pngPixelSize(Uint8List.fromList([1, 2, 3])), isNull);
    expect(pngPixelSize(Uint8List(40)), isNull);
  });

  testWidgets('without marks the PNG goes as it was taken', (tester) async {
    final png = (await tester.runAsync(() => solidPng(320, 200)))!;
    final same = await tester.runAsync(() => burnMarks(png, const []));
    expect(identical(same, png), isTrue);
  });

  testWidgets('a rectangle, an oval and an arrow are burned into the '
      'pixels they cover, at the full resolution', (tester) async {
    // A 1600 × 1000 screen: the line is 1000 / 180 ≈ 5.6 px wide.
    const w = 1600, h = 1000;
    final stroke = DsMarkup.strokeOf(const Size(1600, 1000));
    expect(stroke, closeTo(5.56, 0.01));
    final result = await tester.runAsync(() async {
      final png = await solidPng(w, h);
      final burned = await burnMarks(png, const [
        ScreenshotMark(MarkTool.rect, Offset(100, 100), Offset(500, 300)),
        ScreenshotMark(MarkTool.oval, Offset(800, 100), Offset(1200, 500)),
        ScreenshotMark(MarkTool.arrow, Offset(200, 900), Offset(600, 600)),
      ]);
      return (await decodePng(png), await decodePng(burned));
    });
    final (before, after) = result!;
    expect((after.width, after.height), (w, h));
    // The rectangle: its edges red, its inside and the outside untouched.
    expect(after.isRed(100, 200), isTrue, reason: 'left edge');
    expect(after.isRed(500, 200), isTrue, reason: 'right edge');
    expect(after.isRed(300, 100), isTrue, reason: 'top edge');
    expect(after.isRed(300, 300), isTrue, reason: 'bottom edge');
    expect(after.isWhite(300, 200), isTrue, reason: 'inside');
    expect(after.isWhite(50, 50), isTrue, reason: 'outside');
    // The oval: the middles of its sides, not its corners or centre.
    expect(after.isRed(1000, 100), isTrue, reason: 'oval top');
    expect(after.isRed(800, 300), isTrue, reason: 'oval left');
    expect(after.isRed(1200, 300), isTrue, reason: 'oval right');
    expect(after.isWhite(1000, 300), isTrue, reason: 'oval centre');
    expect(after.isWhite(805, 105), isTrue, reason: 'oval corner');
    // The arrow: the shaft and the filled head near its tip.
    expect(after.isRed(400, 750), isTrue, reason: 'shaft middle');
    expect(after.isRed(590, 610), isTrue, reason: 'head');
    expect(after.isWhite(600, 900), isTrue, reason: 'beside the arrow');
    // The rest of the picture is unchanged.
    final changed = after.differingFrom(before);
    expect(changed, greaterThan(0));
    expect(changed, lessThan(w * h ~/ 20));
  });

  // The renderer of the Linux build filled a stroked oval larger than about 500
  // px (its fast path for ovals). `flutter_test` paints with a software canvas
  // that has no such fault, so the pixels are checked on a real build
  // (`integration_test/markup_render_test.dart`), and this test checks that no
  // mark, whatever its size, takes that fast path.
  test('an oval of any size is a general path, never the oval of the '
      'engine', () {
    for (final size in const [
      Size(40, 30),
      Size(1160, 885),
      Size(2800, 1720),
    ]) {
      final marks = [
        ScreenshotMark(
          MarkTool.oval,
          Offset.zero,
          Offset(size.width, size.height),
        ),
        ScreenshotMark(
          MarkTool.rect,
          Offset.zero,
          Offset(size.width, size.height),
        ),
        ScreenshotMark(
          MarkTool.arrow,
          Offset.zero,
          Offset(size.width, size.height),
        ),
      ];
      void paint(Canvas canvas) => paintMarks(canvas, marks, 10);
      expect(paint, paintsExactlyCountTimes(#drawOval, 0), reason: '$size');
      expect(paint, paintsExactlyCountTimes(#drawRRect, 0), reason: '$size');
      expect(paint, paintsExactlyCountTimes(#drawDRRect, 0), reason: '$size');
      // The oval: the halo and the red line; the head of the arrow: its halo,
      // its fill and its red outline (the shaft is a line, the rectangle a
      // rectangle).
      expect(paint, paintsExactlyCountTimes(#drawPath, 2 + 3));
    }
    // The path goes through the midpoints of the sides of its box.
    final path = ovalPath(const Rect.fromLTWH(0, 0, 1160, 885));
    expect(path.getBounds(), const Rect.fromLTWH(0, 0, 1160, 885));
    expect(path.contains(const Offset(580, 442)), isTrue);
    expect(path.contains(const Offset(5, 5)), isFalse);
  });

  test('the red of the marks reads on a light and a dark surface', () {
    // A dark surface: the editor of Monokai, the surface of «Вечірня».
    const dark = Color(0xFF272822);
    // WCAG 2.1, 1.4.11 requires 3 : 1 for graphics; the colour meets it on the
    // surface of every theme, including the dark «Вечірня» (the halo also keeps
    // the line distinct on any background).
    for (final v in AppThemeVariant.values) {
      final surface = AppTheme.of(v).colorScheme.surface;
      expect(
        _contrast(DsMarkup.color, surface),
        greaterThanOrEqualTo(3),
        reason: v.label,
      );
    }
    expect(_contrast(DsMarkup.color, dark), greaterThanOrEqualTo(3));
    expect(
      _contrast(DsMarkup.color, const Color(0xFFFFFFFF)),
      greaterThan(4.5),
    );
    // The same red in every theme: it is burned into the picture, so it is its
    // own constant, not a theme red.
    expect(DsMarkup.color, const Color(0xFFDC2626));
  });
}
