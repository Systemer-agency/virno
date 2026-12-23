// Tests the screenshot of the bug report: the whole window at its device pixel
// ratio, scaled down only past the widest size. Otherwise a 1858×986 window at
// 1.55 gives a 2880×1529 PNG with the app in its top-left two thirds only.
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/bug_report/bug_report_scope.dart';

const _fill = Color(0xFF1E5AA8);
const _corner = Color(0xFFE53935);

/// A window of [logical] size at [dpr]: blue, with a red 20×20 square in the
/// bottom-right corner; if that spot is blank, the screenshot is cropped.
Future<GlobalKey> _pumpWindow(
  WidgetTester tester,
  Size logical,
  double dpr,
) async {
  tester.view.devicePixelRatio = dpr;
  tester.view.physicalSize = logical * dpr;
  addTearDown(tester.view.reset);
  final key = GlobalKey();
  await tester.pumpWidget(
    RepaintBoundary(
      key: key,
      child: const ColoredBox(
        color: _fill,
        child: Align(
          alignment: Alignment.bottomRight,
          child: SizedBox.square(
            dimension: 20,
            child: ColoredBox(color: _corner),
          ),
        ),
      ),
    ),
  );
  return key;
}

/// The decoded PNG and its RGBA pixels.
Future<(ui.Image, ByteData)> _decode(Uint8List png) async {
  final codec = await ui.instantiateImageCodec(png);
  final image = (await codec.getNextFrame()).image;
  final rgba = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
  return (image, rgba!);
}

Color _pixel(ui.Image image, ByteData rgba, int x, int y) {
  final i = (y * image.width + x) * 4;
  return Color.fromARGB(
    rgba.getUint8(i + 3),
    rgba.getUint8(i),
    rgba.getUint8(i + 1),
    rgba.getUint8(i + 2),
  );
}

void main() {
  test('the size is the physical size of the window, capped by the width', () {
    expect(screenshotSize(const Size(1858, 986), 1.55), (
      width: 2880,
      height: 1529,
    ));
    expect(screenshotSize(const Size(1280, 700), 1), (
      width: 1280,
      height: 700,
    ));
    expect(screenshotSize(const Size(2560, 1440), 2), (
      width: 3840,
      height: 2160,
    ));
    expect(screenshotSize(const Size(1858, 986), 1.55, maxWidth: 1920), (
      width: 1920,
      height: 1019,
    ));
  });

  testWidgets('the PNG shows the whole window at its device pixel ratio', (
    tester,
  ) async {
    final key = await _pumpWindow(tester, const Size(1858, 986), 1.55);
    await tester.runAsync(() async {
      final png = await captureBoundary(key);
      expect(png, isNotNull);
      final (image, rgba) = await _decode(png!);
      expect((image.width, image.height), (2880, 1529));
      expect(_pixel(image, rgba, 10, 10), _fill);
      expect(_pixel(image, rgba, image.width - 5, image.height - 5), _corner);
      image.dispose();
    });
  });

  testWidgets('a wider window is scaled down, still whole', (tester) async {
    final key = await _pumpWindow(tester, const Size(1858, 986), 1.55);
    await tester.runAsync(() async {
      final png = await captureBoundary(key, maxWidth: 1920);
      final (image, rgba) = await _decode(png!);
      expect((image.width, image.height), (1920, 1019));
      expect(_pixel(image, rgba, 10, 10), _fill);
      expect(_pixel(image, rgba, image.width - 5, image.height - 5), _corner);
      image.dispose();
    });
  });
}
