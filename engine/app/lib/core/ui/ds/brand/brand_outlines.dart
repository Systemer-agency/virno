import 'package:material_ui/material_ui.dart';

/// The logo of virno as vector outlines, from `assets/brand/logo.svg`: the
/// word «virno» on one line with a long check mark in place of the letter «v»
/// («checked»), the mark of the program and the name of the theme «virno» in
/// the list of themes. The check mark is an outline of its own: alone it marks
/// the narrow menu and the icons.
/// `tool/brand_marks.py` makes the file from the master of the brand book
/// (`docs/brand/logos/halochka-dovha`); the outlines here are its paths in
/// absolute coordinates (`brand_outlines_test.dart` reads the file and
/// compares). `BrandLogo` and `BrandWordmark` paint them at any size: there is
/// no image to load, the logo appears in the first frame, and no number is
/// parsed at run time. `tool/brand_outlines.py` generates this file: change the
/// SVG file, not these numbers.
///
/// An outline is a flat list of segments: [move] x y, [line] x y, [cubic] x1 y1
/// x2 y2 x y, [close].
abstract final class BrandOutlines {
  /// Outline segment codes.
  static const move = 0.0;
  static const line = 1.0;
  static const cubic = 2.0;
  static const close = 3.0;

  /// The view box of the logo.
  static const logoSize = Size(485.9, 150);

  /// The box of the check mark in it.
  static const tickBox = Rect.fromLTRB(0, 0, 125.6, 150);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo after the check mark (the first path of
  /// `logo.svg`).
  static const letters = <double>[
    0, 127.9, 146.7,
    1, 127.9, 30.7,
    1, 154.6, 30.7,
    1, 154.6, 146.7,
    3,
    0, 184.5, 30.7,
    1, 203.5, 30.7,
    1, 208.2, 51.5,
    2, 208.5, 48.7, 214.5, 28.2, 231.5, 28.2,
    2, 237.6, 28.2, 247.1, 30.9, 249.5, 31.6,
    1, 247, 50.5,
    2, 244.7, 49.8, 234.4, 47.2, 228.3, 47.2,
    2, 216.8, 47.2, 211.6, 61, 211.2, 63.5,
    1, 211.2, 146.7,
    1, 184.5, 146.7,
    3,
    0, 265.1, 30.7,
    1, 286.6, 30.7,
    1, 290.3, 40.7,
    2, 292.2, 38.3, 303, 28.4, 323.9, 28.4,
    2, 347.2, 28.4, 359.5, 40.9, 359.5, 67.4,
    1, 359.5, 146.7,
    1, 332.8, 146.7,
    1, 332.8, 72.8,
    2, 332.8, 52.4, 327.7, 45.6, 314.7, 45.6,
    2, 301.3, 45.6, 291.7, 54.3, 291.7, 54.9,
    1, 291.7, 146.7,
    1, 265.1, 146.7,
    3,
    0, 380.4, 88.7,
    2, 380.4, 50.1, 399.2, 28.2, 433.1, 28.2,
    2, 467.2, 28.2, 485.9, 50.1, 485.9, 88.7,
    2, 485.9, 127, 466.1, 149.2, 433.1, 149.2,
    2, 399.2, 149.2, 380.4, 127.3, 380.4, 88.7,
    3,
    0, 457.1, 88.7,
    2, 457.1, 55, 450.6, 42.2, 433.1, 42.2,
    2, 415.5, 42.2, 409, 55, 409, 88.5,
    2, 409, 122.4, 415.8, 135.4, 433.1, 135.4,
    2, 450.3, 135.4, 457.1, 122.5, 457.1, 88.7,
    3,
  ];

  /// The check mark, the «v» of the logo (the second path of `logo.svg`).
  static const tick = <double>[
    0, 125.6, 0,
    2, 86.2, 51.8, 66.2, 115.1, 61.8, 126.8,
    2, 58.5, 135.6, 51.7, 151.4, 40, 149.9,
    2, 32.6, 148.9, 28.7, 141.3, 27, 134.2,
    2, 21.2, 110.5, 10.7, 76.4, 0.7, 53.9,
    2, -3.4, 44.6, 11.7, 38.3, 21.1, 33.5,
    2, 29.5, 29.2, 32.7, 42.7, 32.7, 42.5,
    2, 36.4, 58.8, 42.8, 82.3, 48.7, 100.6,
    2, 76.8, 40.7, 119.7, 4.9, 125.6, 0,
    3,
  ];
  // dart format on

  /// [outline] as a [Path].
  static Path pathOf(List<double> outline) {
    final path = Path();
    var i = 0;
    while (i < outline.length) {
      final code = outline[i];
      final at = i + 1;
      if (code == move) {
        path.moveTo(outline[at], outline[at + 1]);
        i = at + 2;
      } else if (code == line) {
        path.lineTo(outline[at], outline[at + 1]);
        i = at + 2;
      } else if (code == cubic) {
        path.cubicTo(
          outline[at],
          outline[at + 1],
          outline[at + 2],
          outline[at + 3],
          outline[at + 4],
          outline[at + 5],
        );
        i = at + 6;
      } else {
        path.close();
        i = at;
      }
    }
    return path;
  }
}
