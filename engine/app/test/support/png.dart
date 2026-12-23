// PNG pictures for the tests of the screenshot and its marks: a plain picture
// of a given size and the pixels of a PNG. These make engine calls, so run them
// inside `tester.runAsync`.
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';

/// A [width] × [height] PNG filled with [color] (white by default).
Future<Uint8List> solidPng(
  int width,
  int height, {
  Color color = const Color(0xFFFFFFFF),
}) async {
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawRect(
    Rect.fromLTWH(0, 0, width.toDouble(), height.toDouble()),
    Paint()..color = color,
  );
  final picture = recorder.endRecording();
  final image = await picture.toImage(width, height);
  final data = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  picture.dispose();
  return data!.buffer.asUint8List();
}

/// The decoded pixels of a PNG.
class PngPixels {
  PngPixels._(this.width, this.height, this._rgba);

  final int width;
  final int height;
  final ByteData _rgba;

  /// The colour of the pixel at [x], [y].
  Color at(int x, int y) {
    final i = (y * width + x) * 4;
    return Color.fromARGB(
      _rgba.getUint8(i + 3),
      _rgba.getUint8(i),
      _rgba.getUint8(i + 1),
      _rgba.getUint8(i + 2),
    );
  }

  /// Whether the pixel at [x], [y] is clearly red (the colour of a mark).
  bool isRed(int x, int y) {
    final c = at(x, y);
    return c.r > 0.7 && c.g < 0.35 && c.b < 0.35;
  }

  /// Whether the pixel at [x], [y] is (nearly) white.
  bool isWhite(int x, int y) {
    final c = at(x, y);
    return c.r > 0.95 && c.g > 0.95 && c.b > 0.95;
  }

  /// The number of pixels that differ from [other], a picture of the same size.
  int differingFrom(PngPixels other) {
    var n = 0;
    for (var i = 0; i < _rgba.lengthInBytes; i += 4) {
      if (_rgba.getUint32(i) != other._rgba.getUint32(i)) n++;
    }
    return n;
  }
}

/// Decodes [png].
Future<PngPixels> decodePng(Uint8List png) async {
  final codec = await ui.instantiateImageCodec(png);
  final image = (await codec.getNextFrame()).image;
  final data = await image.toByteData();
  final pixels = PngPixels._(image.width, image.height, data!);
  image.dispose();
  codec.dispose();
  return pixels;
}
