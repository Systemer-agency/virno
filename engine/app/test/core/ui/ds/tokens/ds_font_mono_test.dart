// Tests that `DsFont.mono` is a font bundled with the client: the browser has
// no monospace font of its own (CanvasKit draws «monospace» with the
// proportional fallback), and a monospace font without Cyrillic draws the
// Ukrainian letters of a JSON or an XML in another font, with other widths. The
// family the code requests is Liberation Mono, whose Ukrainian letters are
// exactly as wide as the Latin ones; `LateFonts` loads it after the first frame.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/late_fonts.dart';
import 'package:oblik/core/ui/ds/ds.dart';

double _width(String text) {
  final painter = TextPainter(
    text: TextSpan(
      text: text,
      style: const TextStyle(fontFamily: DsFont.mono, fontSize: 13),
    ),
    textDirection: TextDirection.ltr,
  )..layout();
  final w = painter.width;
  painter.dispose();
  return w;
}

void main() {
  test('the client ships the family of DsFont.mono as Liberation Mono', () {
    final assets = LateFonts.files[DsFont.mono]!;
    expect(assets, [
      'assets/fonts/LiberationMono-Regular.ttf',
      'assets/fonts/LiberationMono-Bold.ttf',
    ]);
    for (final a in assets) {
      expect(File(a).existsSync(), isTrue, reason: a);
    }
    expect(
      File('assets/fonts/LICENSE-OFL.txt').readAsStringSync(),
      contains('Liberation Mono'),
    );
  });

  testWidgets('every Ukrainian letter is as wide as a Latin one: the font '
      'has them all', (tester) async {
    final loader = FontLoader(DsFont.mono);
    final bytes = File('assets/fonts/LiberationMono-Regular.ttf')
        .readAsBytesSync();
    loader.addFont(Future.value(ByteData.sublistView(bytes)));
    await loader.load();
    const latin = 'abcdefghijklmnopqrstuvwxyz{}[]":,0123456789';
    final one = _width(latin) / latin.length;
    // Liberation Mono, not the square glyphs of the test font (as wide as
    // the size): a letter the font lacks would fall back to those.
    expect(one, moreOrLessEquals(0.6 * 13, epsilon: 0.05));
    const ukrainian =
        'абвгґдеєжзиіїйклмнопрстуфхцчшщьюяАБВГҐДЕЄЖЗИІЇЙКЛМНОПРСТУФХЦЧШЩЬЮЯʼ’«»—№';
    for (final ch in ukrainian.split('')) {
      expect(_width(ch), moreOrLessEquals(one, epsilon: 0.01), reason: ch);
    }
  });
}
