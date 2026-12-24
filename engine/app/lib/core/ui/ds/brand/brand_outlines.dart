import 'package:material_ui/material_ui.dart';

/// The logo of virno as vector outlines, from `assets/brand/logo.svg`: the
/// word «virno» on one line, the mark of the program and the name of the theme
/// «virno» in the list of themes (the letter «v» on a square is only for the
/// icons). `tool/brand_marks.py` makes the file from the outlines of the font
/// Inter Tight; the outlines here are its path in absolute coordinates
/// (`brand_outlines_test.dart` reads the file and compares). `BrandLogo` and
/// `BrandWordmark` paint them at any size: there is no image to load, the logo
/// appears in the first frame, and no number is parsed at run time.
/// `tool/brand_outlines.py` generates this file: change the SVG file, not
/// these numbers.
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
  static const logoSize = Size(430.7, 150);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo (`logo.svg`).
  static const logo = <double>[
    0, 106.1, 42.9,
    1, 69.5, 147.9,
    1, 36.6, 147.9,
    1, 0, 42.9,
    1, 30.7, 42.9,
    1, 52.8, 118.1,
    1, 53.9, 118.1,
    1, 75.7, 42.9,
    3,
    0, 111, 147.9,
    1, 111, 42.9,
    1, 140, 42.9,
    1, 140, 147.9,
    3,
    0, 125.5, 29.4,
    2, 121.2, 29.4, 117.5, 28, 114.4, 25.1,
    2, 111.3, 22.2, 109.8, 18.7, 109.8, 14.7,
    2, 109.8, 10.6, 111.3, 7.1, 114.4, 4.3,
    2, 117.5, 1.4, 121.2, 0, 125.5, 0,
    2, 129.9, 0, 133.6, 1.4, 136.7, 4.3,
    2, 139.7, 7.1, 141.3, 10.6, 141.3, 14.7,
    2, 141.3, 18.7, 139.7, 22.2, 136.7, 25.1,
    2, 133.6, 28, 129.9, 29.4, 125.5, 29.4,
    3,
    0, 153.3, 147.9,
    1, 153.3, 42.9,
    1, 181.4, 42.9,
    1, 181.4, 61.3,
    1, 182.5, 61.3,
    2, 184.5, 54.8, 187.7, 49.8, 192.2, 46.5,
    2, 196.7, 43.1, 201.9, 41.4, 207.7, 41.4,
    2, 209.2, 41.4, 210.8, 41.5, 212.5, 41.7,
    2, 214.1, 41.8, 215.6, 42.1, 216.9, 42.5,
    1, 216.9, 68.2,
    2, 215.5, 67.8, 213.7, 67.4, 211.2, 67.2,
    2, 208.8, 66.9, 206.6, 66.7, 204.5, 66.7,
    2, 200.3, 66.7, 196.5, 67.7, 193.1, 69.5,
    2, 189.8, 71.4, 187.1, 73.9, 185.2, 77.2,
    2, 183.3, 80.5, 182.3, 84.3, 182.3, 88.5,
    1, 182.3, 147.9,
    3,
    0, 250.9, 87.2,
    1, 250.9, 147.9,
    1, 221.8, 147.9,
    1, 221.8, 42.9,
    1, 250.4, 42.9,
    1, 250.4, 61.6,
    1, 251.4, 61.6,
    2, 253.8, 55.4, 257.6, 50.5, 262.8, 46.9,
    2, 268, 43.3, 274.5, 41.5, 282.3, 41.5,
    2, 289.6, 41.5, 296, 43.1, 301.4, 46.3,
    2, 306.8, 49.5, 311, 54.1, 314, 60,
    2, 317, 65.9, 318.5, 72.9, 318.5, 81.1,
    1, 318.5, 147.9,
    1, 289.5, 147.9,
    1, 289.5, 86.3,
    2, 289.5, 79.9, 287.8, 74.9, 284.5, 71.2,
    2, 281.2, 67.5, 276.6, 65.7, 270.8, 65.7,
    2, 266.9, 65.7, 263.5, 66.6, 260.4, 68.3,
    2, 257.4, 70, 255.1, 72.5, 253.4, 75.7,
    2, 251.7, 78.9, 250.9, 82.7, 250.9, 87.2,
    3,
    0, 379.1, 150,
    2, 368.5, 150, 359.3, 147.7, 351.6, 143.2,
    2, 343.8, 138.6, 337.9, 132.3, 333.7, 124.2,
    2, 329.5, 116.1, 327.5, 106.6, 327.5, 95.9,
    2, 327.5, 85, 329.5, 75.5, 333.7, 67.3,
    2, 337.9, 59.2, 343.8, 52.9, 351.6, 48.4,
    2, 359.3, 43.8, 368.5, 41.5, 379.1, 41.5,
    2, 389.7, 41.5, 398.9, 43.8, 406.6, 48.4,
    2, 414.4, 52.9, 420.3, 59.2, 424.5, 67.3,
    2, 428.7, 75.5, 430.7, 85, 430.7, 95.9,
    2, 430.7, 106.6, 428.7, 116.1, 424.5, 124.2,
    2, 420.3, 132.3, 414.4, 138.6, 406.6, 143.2,
    2, 398.9, 147.7, 389.7, 150, 379.1, 150,
    3,
    0, 379.2, 127.3,
    2, 384.1, 127.3, 388.1, 125.9, 391.4, 123.2,
    2, 394.6, 120.4, 397.1, 116.7, 398.7, 111.9,
    2, 400.4, 107.2, 401.2, 101.8, 401.2, 95.7,
    2, 401.2, 89.5, 400.4, 84.1, 398.7, 79.4,
    2, 397.1, 74.7, 394.6, 71, 391.4, 68.3,
    2, 388.1, 65.6, 384.1, 64.3, 379.2, 64.3,
    2, 374.4, 64.3, 370.3, 65.6, 367, 68.3,
    2, 363.7, 71, 361.2, 74.7, 359.6, 79.4,
    2, 357.9, 84.1, 357.1, 89.5, 357.1, 95.7,
    2, 357.1, 101.8, 357.9, 107.2, 359.6, 111.9,
    2, 361.2, 116.7, 363.7, 120.4, 367, 123.2,
    2, 370.3, 125.9, 374.4, 127.3, 379.2, 127.3,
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
