import 'package:material_ui/material_ui.dart';

/// The logo of virno as vector outlines, from `assets/brand/logo.svg`: the
/// word «virno» on one line with a small check mark in place of the letter «v»
/// («checked»), the mark of the program and the name of the theme «virno» in
/// the list of themes. The check mark is an outline of its own: it has its own
/// colour, and alone it marks the narrow menu and the icons.
/// `tool/brand_marks.py` makes the file from the master of the brand book
/// (`docs/brand/logos/halochka-mala`); the outlines here are its paths in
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
  static const logoSize = Size(592.9, 150);

  /// The box of the check mark in it.
  static const tickBox = Rect.fromLTRB(0, 3.1, 130.3, 150);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo after the check mark (the first path of
  /// `logo.svg`).
  static const letters = <double>[
    0, 151.8, 146,
    1, 151.8, 3.1,
    1, 184.7, 3.1,
    1, 184.7, 146,
    3,
    0, 221.5, 3.1,
    1, 244.9, 3.1,
    1, 250.7, 28.7,
    2, 251.1, 25.3, 258.5, 0, 279.4, 0,
    2, 287, 0, 298.7, 3.3, 301.6, 4.2,
    1, 298.6, 27.5,
    2, 295.7, 26.6, 283.1, 23.4, 275.6, 23.4,
    2, 261.4, 23.4, 254.9, 40.4, 254.4, 43.5,
    1, 254.4, 146,
    1, 221.5, 146,
    3,
    0, 320.8, 3.1,
    1, 347.4, 3.1,
    1, 352, 15.4,
    2, 354.2, 12.4, 367.6, 0.2, 393.3, 0.2,
    2, 422.1, 0.2, 437.1, 15.6, 437.1, 48.2,
    1, 437.1, 146,
    1, 404.3, 146,
    1, 404.3, 54.9,
    2, 404.3, 29.7, 398, 21.4, 382, 21.4,
    2, 365.4, 21.4, 353.6, 32.1, 353.6, 32.8,
    1, 353.6, 146,
    1, 320.8, 146,
    3,
    0, 462.9, 74.5,
    2, 462.9, 27, 486.1, 0, 527.8, 0,
    2, 569.9, 0, 592.9, 27, 592.9, 74.5,
    2, 592.9, 121.7, 568.6, 149.1, 527.8, 149.1,
    2, 486.1, 149.1, 462.9, 122.1, 462.9, 74.5,
    3,
    0, 557.5, 74.5,
    2, 557.5, 33, 549.5, 17.2, 527.8, 17.2,
    2, 506.2, 17.2, 498.2, 33, 498.2, 74.3,
    2, 498.2, 116, 506.6, 132.1, 527.8, 132.1,
    2, 549.1, 132.1, 557.5, 116.2, 557.5, 74.5,
    3,
  ];

  /// The check mark, the «v» of the logo (the second path of `logo.svg`).
  static const tick = <double>[
    0, 130.3, 3.1,
    2, 108, 37.4, 89.1, 74.5, 73.7, 114,
    2, 66.8, 131.7, 59.4, 150, 44.5, 150,
    2, 34.8, 150, 30.2, 142, 25.7, 130.6,
    2, 19.4, 114.6, 11.4, 99.1, 2.2, 85.4,
    2, -1.8, 79.4, -0.1, 75.1, 4.8, 72,
    2, 11.4, 67.7, 15.4, 65.1, 20.5, 62.5,
    2, 27.1, 59.4, 32, 62.2, 34.8, 70,
    2, 39.4, 81.4, 44, 90, 48.8, 99.7,
    2, 64.3, 64.8, 82.3, 30.5, 102.9, 3.1,
    2, 102.9, 3.1, 130.3, 3.1, 130.3, 3.1,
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
