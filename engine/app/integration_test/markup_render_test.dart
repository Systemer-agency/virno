// The marks of a screenshot on the renderer of a real build. `flutter_test`
// paints with its own software canvas, where a stroked oval of any size comes
// out right, while the Linux build can fill an oval larger than about 500 px
// with red blocks. The engine of the build burns the picture that the
// developers get (`burnMarks`), and the same function paints the marks on the
// screen at the scale of the window. Both are checked here at the size of a
// 1440 × 900 window at the scale 2.0.
//
// Run: `flutter test integration_test/markup_render_test.dart -d linux` (no
// server needed).
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../test/support/png.dart';

/// The screenshot of a report: a 1440 × 900 window at the scale 2.0.
const _w = 2880, _h = 1800;

/// The red samples of [p] on a 10 px grid.
int _redSamples(PngPixels p) {
  var n = 0;
  for (var y = 0; y < p.height; y += 10) {
    for (var x = 0; x < p.width; x += 10) {
      if (p.isRed(x, y)) n++;
    }
  }
  return n;
}

/// Paints the marks as the screen does: [paintMarks] under a scale.
Future<PngPixels> _onScreen(List<ScreenshotMark> marks, double scale) async {
  final w = (_w * scale).round(), h = (_h * scale).round();
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder)
    ..drawRect(
      Rect.fromLTWH(0, 0, w.toDouble(), h.toDouble()),
      Paint()..color = const Color(0xFFFFFFFF),
    )
    ..scale(scale);
  paintMarks(
    canvas,
    marks,
    MarkedImage.screenStrokeOf(const Size(1.0 * _w, 1.0 * _h), scale) / scale,
  );
  final picture = recorder.endRecording();
  final image = await picture.toImage(w, h);
  final data = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  picture.dispose();
  return decodePng(data!.buffer.asUint8List());
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  // From a small mark to one covering most of the screen: the oval that showed
  // the defect was 1 160 × 885 px.
  const boxes = [
    Rect.fromLTWH(200, 200, 260, 200),
    Rect.fromLTWH(200, 200, 780, 600),
    Rect.fromLTWH(1270, 195, 1160, 885),
    Rect.fromLTWH(40, 40, 2800, 1720),
  ];

  for (final box in boxes) {
    testWidgets('an oval, a rectangle and an arrow of ${box.size} stay '
        'lines, burned and on the screen', (tester) async {
      final c = box.center;
      for (final tool in MarkTool.values) {
        final mark = ScreenshotMark(tool, box.topLeft, box.bottomRight);
        final burned = await tester.runAsync(() async {
          final png = await solidPng(_w, _h);
          return decodePng(await burnMarks(png, [mark]));
        });
        final screens = <PngPixels>[
          for (final scale in [0.5, 2.0])
            (await tester.runAsync(() => _onScreen([mark], scale)))!,
        ];
        for (final p in [burned!, ...screens]) {
          final k = p.width / _w;
          int at(double v) => (v * k).round();
          final where = '$tool ${box.size} at ${p.width} × ${p.height}';
          // A line, not a filled shape: the red is a thin band along the
          // outline (the outline of the box is 2 (w + h) long).
          final outline = 2 * (box.width + box.height) * k / 10;
          expect(
            _redSamples(p),
            lessThan(outline * 3),
            reason: '$where: filled',
          );
          if (tool == MarkTool.arrow) {
            expect(p.isRed(at(c.dx), at(c.dy)), isTrue, reason: where);
            continue;
          }
          expect(p.isWhite(at(c.dx), at(c.dy)), isTrue, reason: where);
          // The middles of the four sides are on the line.
          for (final side in [
            Offset(c.dx, box.top),
            Offset(c.dx, box.bottom),
            Offset(box.left, c.dy),
            Offset(box.right, c.dy),
          ]) {
            expect(
              p.isRed(at(side.dx), at(side.dy)),
              isTrue,
              reason: '$where: no line at $side',
            );
          }
        }
      }
    });
  }
}
