import 'package:material_ui/material_ui.dart';

/// The logo of virno as vector outlines, from `assets/brand/logo.svg`: the
/// word «virno» whose letter «v» is a check mark («checked»), the mark of the
/// program and the name of the theme «virno» in the list of themes. The check mark is an outline of its own: alone it marks
/// the narrow menu and the icons.
/// `tool/brand_marks.py` makes the file from the master of the brand book
/// (`docs/brand/logos/halochka-litera`); the outlines here are its paths in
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
  static const logoSize = Size(372.9, 150);

  /// The box of the check mark in it.
  static const tickBox = Rect.fromLTRB(0, 0, 121.9, 150);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo after the check mark (the first path of
  /// `logo.svg`).
  static const letters = <double>[
    0, 94.5, 148.5,
    2, 93.3, 148.5, 92.3, 147.5, 92.3, 146.2,
    1, 92.3, 68.9,
    2, 92.3, 67.7, 93.3, 66.7, 94.5, 66.7,
    1, 114.2, 66.7,
    2, 115.5, 66.7, 116.5, 67.7, 116.5, 68.9,
    1, 116.5, 146.2,
    2, 116.5, 147.5, 115.5, 148.5, 114.2, 148.5,
    1, 94.5, 148.5,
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
    1, 137.3, 148.5,
    3,
    0, 200.6, 148.5,
    2, 199.3, 148.5, 198.3, 147.5, 198.3, 146.2,
    1, 198.3, 68.9,
    2, 198.3, 67.7, 199.3, 66.7, 200.6, 66.7,
    1, 220.3, 66.7,
    2, 221.5, 66.7, 222.5, 67.7, 222.5, 68.9,
    1, 222.5, 78,
    2, 227.7, 70, 234.1, 65.2, 243.2, 65.2,
    2, 263.3, 65.2, 274.8, 76.9, 274.8, 97.8,
    1, 274.8, 146.2,
    2, 274.8, 147.5, 273.8, 148.5, 272.5, 148.5,
    1, 252.9, 148.5,
    2, 251.6, 148.5, 250.6, 147.5, 250.6, 146.2,
    1, 250.6, 102.7,
    2, 250.6, 91.2, 245.4, 86.2, 237.4, 86.2,
    2, 228, 86.2, 222.5, 91.2, 222.5, 104.3,
    1, 222.5, 146.2,
    2, 222.5, 147.5, 221.5, 148.5, 220.3, 148.5,
    1, 200.6, 148.5,
    3,
    0, 372.9, 107.6,
    2, 372.9, 132, 355.2, 150, 331.3, 150,
    2, 307.3, 150, 289.6, 132, 289.6, 107.6,
    2, 289.6, 83.2, 307.3, 65.2, 331.3, 65.2,
    2, 355.2, 65.2, 372.9, 83.2, 372.9, 107.6,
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
    2, 50.8, 145.5, 46.1, 150, 38.2, 150,
    2, 30.6, 150, 26.1, 145.5, 23.9, 136.4,
    2, 18.1, 113.8, 9.2, 90.6, 0.2, 69.3,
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
