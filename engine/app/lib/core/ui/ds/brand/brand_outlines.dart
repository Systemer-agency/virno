import 'package:material_ui/material_ui.dart';

/// The logo of virno as vector outlines, from `assets/brand/logo.svg`: the
/// lowercase word «virno» whose first letter is the check mark. The check mark
/// is an outline of its own, because it has a colour of its own, and it appears
/// after the letters. [small] is the check mark for small sizes
/// (`assets/brand/check.svg`), a little heavier: the mark «звірено» of a grid,
/// a step, a month.
/// `tool/brand_marks.py` makes the files from the master of the brand book
/// (`docs/brand/logos/virno`); the outlines here are their paths in absolute
/// coordinates (`brand_outlines_test.dart` reads the files and compares).
/// `BrandLogo`, `BrandWordmark` and `CheckMark` paint them at any size: there
/// is no image to load, the logo appears in the first frame, and no number is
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
  static const logoSize = Size(391, 150);

  /// The box of the check mark in it.
  static const tickBox = Rect.fromLTRB(0, 0, 127.5, 149.7);

  /// The view box of the check mark for small sizes.
  static const smallSize = Size(82.5, 96);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo after the check mark (the first path of
  /// `logo.svg`).
  static const letters = <double>[
    0, 111.1, 148.5,
    2, 109.8, 148.5, 108.8, 147.5, 108.8, 146.2,
    1, 108.8, 68.5,
    2, 108.8, 67.2, 109.8, 66.2, 111.1, 66.2,
    1, 130.9, 66.2,
    2, 132.2, 66.2, 133.2, 67.2, 133.2, 68.5,
    1, 133.2, 146.2,
    2, 133.2, 147.5, 132.2, 148.5, 130.9, 148.5,
    1, 111.1, 148.5,
    3,
    0, 154, 148.5,
    2, 152.8, 148.5, 151.8, 147.5, 151.8, 146.2,
    1, 151.8, 68.5,
    2, 151.8, 67.2, 152.8, 66.2, 154, 66.2,
    1, 173.9, 66.2,
    2, 175.1, 66.2, 176.1, 67.2, 176.1, 68.5,
    1, 176.1, 79.2,
    2, 180.4, 70.5, 187.7, 65.3, 197.5, 65.3,
    1, 199.8, 65.3,
    2, 201, 65.3, 202, 66.3, 202, 67.6,
    1, 202, 85.4,
    2, 202, 86.7, 201, 87.7, 199.8, 87.7,
    1, 195.2, 87.7,
    2, 182.5, 87.7, 176.1, 90.9, 176.1, 107.3,
    1, 176.1, 146.2,
    2, 176.1, 147.5, 175.1, 148.5, 173.9, 148.5,
    1, 154, 148.5,
    3,
    0, 217.7, 148.5,
    2, 216.4, 148.5, 215.4, 147.5, 215.4, 146.2,
    1, 215.4, 68.5,
    2, 215.4, 67.2, 216.4, 66.2, 217.7, 66.2,
    1, 237.5, 66.2,
    2, 238.8, 66.2, 239.8, 67.2, 239.8, 68.5,
    1, 239.8, 77.6,
    2, 245, 69.6, 251.4, 64.7, 260.5, 64.7,
    2, 280.8, 64.7, 292.4, 76.5, 292.4, 97.5,
    1, 292.4, 146.2,
    2, 292.4, 147.5, 291.4, 148.5, 290.1, 148.5,
    1, 270.3, 148.5,
    2, 269, 148.5, 268, 147.5, 268, 146.2,
    1, 268, 102.4,
    2, 268, 90.9, 262.8, 85.9, 254.7, 85.9,
    2, 245.3, 85.9, 239.8, 90.9, 239.8, 104,
    1, 239.8, 146.2,
    2, 239.8, 147.5, 238.8, 148.5, 237.5, 148.5,
    1, 217.7, 148.5,
    3,
    0, 391, 107.3,
    2, 391, 131.9, 373.2, 150, 349.1, 150,
    2, 325, 150, 307.2, 131.9, 307.2, 107.3,
    2, 307.2, 82.8, 325, 64.7, 349.1, 64.7,
    2, 373.2, 64.7, 391, 82.8, 391, 107.3,
    3,
    0, 366.6, 107.3,
    2, 366.6, 95, 359.2, 85.9, 349.1, 85.9,
    2, 339.1, 85.9, 331.6, 95, 331.6, 107.3,
    2, 331.6, 119.7, 339.1, 128.8, 349.1, 128.8,
    2, 359.2, 128.8, 366.6, 119.7, 366.6, 107.3,
    3,
  ];

  /// The check mark, the «v» of the logo (the second path of `logo.svg`).
  static const tick = <double>[
    0, 0.4, 82.9,
    2, -0.3, 81.9, -0.1, 80.5, 1, 79.7,
    1, 18.5, 67.5,
    2, 19.5, 66.8, 20.9, 67, 21.6, 68.1,
    1, 46, 102.9,
    2, 65.6, 69, 85.2, 35.1, 104.8, 1.1,
    2, 105.4, 0, 106.8, -0.3, 107.9, 0.3,
    1, 126.4, 11,
    2, 127.5, 11.6, 127.8, 13, 127.2, 14.1,
    2, 101.3, 58.9, 75.5, 103.7, 49.6, 148.6,
    2, 48.8, 150, 47.4, 150, 46.5, 148.7,
    1, 0.4, 82.9,
    3,
  ];

  /// The check mark for small sizes (`check.svg`).
  static const small = <double>[
    0, 0.3, 54.3,
    2, -0.2, 53.61, -0.06, 52.67, 0.63, 52.17,
    1, 15.88, 41.09,
    2, 16.58, 40.59, 17.52, 40.73, 18.02, 41.42,
    1, 29.55, 57.28,
    2, 40.87, 38.44, 52.2, 19.59, 63.52, 0.75,
    2, 63.96, 0.02, 64.88, -0.22, 65.61, 0.22,
    1, 81.77, 9.93,
    2, 82.51, 10.37, 82.74, 11.3, 82.29, 12.03,
    2, 65.62, 39.78, 48.95, 67.52, 32.28, 95.28,
    2, 31.72, 96.2, 30.78, 96.24, 30.14, 95.37,
    1, 0.3, 54.3,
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
