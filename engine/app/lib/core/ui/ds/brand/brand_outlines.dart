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
  static const logoSize = Size(565.5, 150);

  /// The box of the check mark in it.
  static const tickBox = Rect.fromLTRB(0, 0, 145, 147.1);

  /// The view box of the check mark for small sizes.
  static const smallSize = Size(94.7, 96);

  // The numbers of the outlines stay as generated: a segment code and its
  // coordinates on a line, not one number on a line.
  // dart format off

  /// The letters of the logo after the check mark (the first path of
  /// `logo.svg`).
  static const letters = <double>[
    0, 140.9, 147.1,
    1, 169.8, 147.1,
    2, 172.1, 147.1, 173.9, 145.2, 173.9, 143,
    1, 173.9, 47.7,
    2, 173.9, 45.4, 172.1, 43.5, 169.8, 43.5,
    1, 140.9, 43.5,
    2, 138.6, 43.5, 136.7, 45.4, 136.7, 47.7,
    1, 136.7, 143,
    2, 136.7, 145.2, 138.6, 147.1, 140.9, 147.1,
    3,
    0, 192.6, 43.5,
    1, 222, 43.5,
    2, 224.3, 43.5, 226.5, 45.3, 226.8, 47.6,
    1, 230.8, 71,
    2, 232.5, 65.9, 234.8, 61.2, 237.5, 57,
    2, 240.8, 51.9, 245, 47.8, 249.9, 44.9,
    2, 254.9, 41.9, 260.9, 40.4, 268.1, 40.4,
    2, 270.1, 40.4, 272.2, 40.5, 274.4, 40.8,
    2, 275.6, 40.9, 276.8, 41.1, 278, 41.3,
    2, 279.6, 41.6, 280.9, 43.7, 280.9, 46,
    1, 280.9, 69.3,
    2, 280.9, 71.6, 279, 73.1, 276.7, 72.7,
    2, 274.6, 72.3, 272.6, 72.1, 270.7, 71.9,
    2, 267.5, 71.6, 264.6, 71.4, 261.9, 71.4,
    2, 256.6, 71.4, 251.7, 72.5, 247.2, 74.6,
    2, 242.7, 76.7, 239.1, 80.2, 236.4, 85.1,
    2, 233.7, 89.9, 232.3, 96.4, 232.3, 104.5,
    1, 232.3, 143,
    2, 232.3, 145.2, 230.5, 147.1, 228.2, 147.1,
    1, 199.5, 147.1,
    2, 197.2, 147.1, 195.3, 145.2, 195.3, 143,
    1, 195.3, 78.3,
    1, 189.2, 47.6,
    2, 188.8, 45.3, 190.3, 43.5, 192.6, 43.5,
    3,
    0, 295.5, 43.5,
    1, 324.4, 43.5,
    2, 326.6, 43.5, 328.8, 45.3, 329.2, 47.6,
    1, 332, 65.1,
    2, 332.3, 64.5, 332.7, 63.9, 333, 63.4,
    2, 337.7, 55.8, 343.6, 50.1, 350.4, 46.2,
    2, 357.3, 42.4, 365, 40.4, 373.3, 40.4,
    2, 383.2, 40.4, 391.7, 42.4, 398.7, 46.4,
    2, 405.7, 50.4, 411.1, 56, 414.8, 63.3,
    2, 418.4, 70.5, 420.3, 79.1, 420.3, 89,
    1, 420.3, 143,
    2, 420.3, 145.2, 418.4, 147.1, 416.1, 147.1,
    1, 387.4, 147.1,
    2, 385.1, 147.1, 383.3, 145.2, 383.3, 143,
    1, 383.3, 94.5,
    2, 383.3, 86.7, 381.3, 80.8, 377.4, 76.7,
    2, 373.5, 72.6, 367.8, 70.5, 360.4, 70.5,
    2, 355.3, 70.5, 350.9, 71.6, 347.1, 73.8,
    2, 343.3, 76, 340.4, 79.1, 338.3, 83.1,
    2, 336.2, 87.1, 335.2, 91.8, 335.2, 97.2,
    1, 335.2, 143,
    2, 335.2, 145.2, 333.4, 147.1, 331.1, 147.1,
    1, 302.3, 147.1,
    2, 300.1, 147.1, 298.2, 145.2, 298.2, 143,
    1, 298.2, 79.3,
    1, 292.1, 47.6,
    2, 291.7, 45.3, 293.2, 43.5, 295.5, 43.5,
    3,
    0, 499.1, 150,
    2, 485.8, 150, 474.2, 147.7, 464.3, 143.2,
    2, 454.4, 138.7, 446.6, 132.3, 441.1, 124,
    2, 435.5, 115.7, 432.7, 106.2, 432.7, 95.4,
    2, 432.7, 84.4, 435.5, 74.8, 441.1, 66.6,
    2, 446.6, 58.3, 454.4, 51.9, 464.3, 47.3,
    2, 474.2, 42.7, 485.8, 40.4, 499.1, 40.4,
    2, 512.3, 40.4, 523.9, 42.7, 533.9, 47.3,
    2, 543.8, 51.9, 551.6, 58.3, 557.2, 66.6,
    2, 562.7, 74.8, 565.5, 84.4, 565.5, 95.4,
    2, 565.5, 106.2, 562.7, 115.7, 557.2, 124,
    2, 551.6, 132.3, 543.8, 138.7, 533.9, 143.2,
    2, 523.9, 147.7, 512.3, 150, 499.1, 150,
    3,
    0, 499.1, 122.6,
    2, 505.2, 122.6, 510.3, 121.5, 514.6, 119.3,
    2, 518.9, 117.2, 522.2, 114, 524.5, 109.9,
    2, 526.8, 105.8, 528, 101, 528, 95.4,
    2, 528, 89.6, 526.8, 84.7, 524.5, 80.6,
    2, 522.2, 76.6, 518.9, 73.4, 514.6, 71.3,
    2, 510.3, 69.1, 505.2, 68, 499.1, 68,
    2, 493.1, 68, 487.9, 69.1, 483.5, 71.3,
    2, 479.2, 73.4, 475.8, 76.6, 473.5, 80.6,
    2, 471.2, 84.7, 470.1, 89.5, 470.1, 95.2,
    2, 470.1, 100.9, 471.2, 105.8, 473.5, 109.9,
    2, 475.8, 114, 479.2, 117.2, 483.5, 119.3,
    2, 487.9, 121.5, 493.1, 122.6, 499.1, 122.6,
    3,
  ];

  /// The check mark, the «v» of the logo (the second path of `logo.svg`).
  static const tick = <double>[
    0, 27.4, 69.8,
    1, 57, 105,
    1, 116.2, 7.5,
    2, 120.7, 0.1, 130.2, -2.2, 137.5, 2.3,
    2, 144.9, 6.7, 147.2, 16.3, 142.8, 23.6,
    1, 72.3, 139.6,
    2, 69.7, 143.9, 65.2, 146.7, 60.2, 147.1,
    2, 55.2, 147.4, 50.4, 145.4, 47.1, 141.6,
    1, 3.6, 89.8,
    2, -1.9, 83.2, -1, 73.4, 5.5, 67.9,
    2, 12.1, 62.3, 21.9, 63.2, 27.4, 69.8,
    3,
  ];

  /// The check mark for small sizes (`check.svg`).
  static const small = <double>[
    0, 21.47, 44.02,
    1, 37.44, 63.04,
    1, 72.16, 5.85,
    2, 75.65, 0.11, 83.13, -1.72, 88.87, 1.77,
    2, 94.61, 5.25, 96.44, 12.73, 92.95, 18.47,
    1, 49.43, 90.15,
    2, 47.4, 93.5, 43.88, 95.66, 39.97, 95.96,
    2, 36.06, 96.26, 32.25, 94.66, 29.73, 91.66,
    1, 2.85, 59.66,
    2, -1.47, 54.52, -0.8, 46.85, 4.34, 42.53,
    2, 9.48, 38.21, 17.15, 38.88, 21.47, 44.02,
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
