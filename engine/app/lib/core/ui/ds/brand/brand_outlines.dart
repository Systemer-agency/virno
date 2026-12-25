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
  static const logoSize = Size(372.9, 150);

  /// The box of the check mark in it.
  static const tickBox = Rect.fromLTRB(0, 0, 121.9, 150);

  /// The view box of the check mark for small sizes.
  static const smallSize = Size(83.3, 96);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo after the check mark (the first path of
  /// `logo.svg`).
  static const letters = <double>[
    0, 94.6, 148.5,
    2, 93.3, 148.5, 92.3, 147.5, 92.3, 146.2,
    1, 92.3, 68.9,
    2, 92.3, 67.7, 93.3, 66.7, 94.6, 66.7,
    1, 114.2, 66.7,
    2, 115.5, 66.7, 116.5, 67.7, 116.5, 68.9,
    1, 116.5, 146.2,
    2, 116.5, 147.5, 115.5, 148.5, 114.2, 148.5,
    3,
    0, 137.3, 148.5,
    2, 136, 148.5, 135, 147.5, 135, 146.2,
    1, 135, 68.9,
    2, 135, 67.7, 136, 66.7, 137.3, 66.7,
    1, 157, 66.7,
    2, 158.2, 66.7, 159.2, 67.7, 159.2, 68.9,
    1, 159.2, 79.5,
    2, 163.5, 70.9, 170.8, 65.8, 180.5, 65.8,
    1, 182.7, 65.8,
    2, 184, 65.8, 185, 66.8, 185, 68,
    1, 185, 85.8,
    2, 185, 87.1, 184, 88.1, 182.7, 88.1,
    1, 178.2, 88.1,
    2, 165.6, 88.1, 159.2, 91.2, 159.2, 107.6,
    1, 159.2, 146.2,
    2, 159.2, 147.5, 158.2, 148.5, 157, 148.5,
    3,
    0, 200.6, 148.5,
    2, 199.3, 148.5, 198.3, 147.5, 198.3, 146.2,
    1, 198.3, 68.9,
    2, 198.3, 67.7, 199.3, 66.7, 200.6, 66.7,
    1, 220.3, 66.7,
    2, 221.6, 66.7, 222.5, 67.7, 222.5, 68.9,
    1, 222.5, 78,
    2, 227.7, 70, 234.1, 65.2, 243.2, 65.2,
    2, 263.3, 65.2, 274.8, 76.9, 274.8, 97.8,
    1, 274.8, 146.2,
    2, 274.8, 147.5, 273.8, 148.5, 272.6, 148.5,
    1, 252.9, 148.5,
    2, 251.6, 148.5, 250.6, 147.5, 250.6, 146.2,
    1, 250.6, 102.7,
    2, 250.6, 91.2, 245.4, 86.2, 237.4, 86.2,
    2, 228, 86.2, 222.5, 91.2, 222.5, 104.3,
    1, 222.5, 146.2,
    2, 222.5, 147.5, 221.6, 148.5, 220.3, 148.5,
    3,
    0, 372.9, 107.6,
    2, 372.9, 132, 355.3, 150, 331.3, 150,
    2, 307.3, 150, 289.6, 132, 289.6, 107.6,
    2, 289.6, 83.2, 307.3, 65.2, 331.3, 65.2,
    2, 355.3, 65.2, 372.9, 83.2, 372.9, 107.6,
    3,
    0, 348.7, 107.6,
    2, 348.7, 95.3, 341.3, 86.2, 331.3, 86.2,
    2, 321.3, 86.2, 313.9, 95.3, 313.9, 107.6,
    2, 313.9, 119.8, 321.3, 128.9, 331.3, 128.9,
    2, 341.3, 128.9, 348.7, 119.8, 348.7, 107.6,
    3,
  ];

  /// The check mark, the «v» of the logo (the second path of `logo.svg`).
  static const tick = <double>[
    0, 0.2, 69.3,
    2, -0.4, 67.8, 0.4, 66.7, 2, 66.7,
    1, 23.4, 66.7,
    2, 24.2, 66.7, 25.1, 67.3, 25.4, 68,
    2, 30.3, 79.1, 34.1, 90.5, 38.5, 101.5,
    2, 51.4, 68.4, 70.8, 30.1, 103, 0.6,
    2, 103.4, 0.3, 104, 0, 104.5, 0,
    1, 120.5, 0,
    2, 122.1, 0, 122.4, 0.8, 121.2, 1.9,
    2, 87.5, 31.7, 65.8, 83, 53, 136.4,
    2, 50.8, 145.4, 46.1, 150, 38.2, 150,
    2, 30.6, 150, 26.1, 145.4, 23.9, 136.4,
    2, 18.1, 113.8, 9.2, 90.6, 0.2, 69.3,
    3,
  ];

  /// The check mark for small sizes (`check.svg`).
  static const small = <double>[
    0, 0.42, 42.18,
    2, 0, 41.2, 0.51, 40.42, 1.57, 40.42,
    1, 19.15, 40.42,
    2, 19.68, 40.42, 20.27, 40.81, 20.5, 41.32,
    2, 23.62, 48.85, 25.21, 58.29, 28.08, 65.68,
    2, 36.6, 43.6, 43.94, 20.02, 65.04, 0.4,
    2, 65.28, 0.18, 65.71, 0, 66.04, 0,
    1, 82.01, 0,
    2, 83.06, 0, 83.29, 0.56, 82.47, 1.25,
    2, 60.44, 21, 48.03, 51.29, 39.64, 86.9,
    2, 38.16, 92.96, 33.07, 96, 27.89, 96,
    2, 22.9, 96, 17.91, 92.96, 16.52, 86.9,
    2, 12.69, 71.86, 6.38, 56.37, 0.42, 42.18,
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
