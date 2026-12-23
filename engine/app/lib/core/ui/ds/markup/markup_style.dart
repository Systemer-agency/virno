import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../tokens/ds_tokens.dart';

/// The look of the marks drawn on a screenshot (for the bug report:
/// engine/docs/help/01-platform.md, «Повідомлення про проблему»).
///
/// The marks are burned into the picture the developers receive, so their
/// colour does not follow the theme, like the ink of [DsPaper]: a separate red
/// (#DC2626) on a light halo rather than a colour of a theme palette, so a
/// theme that changes its red does not change the marks. The red has a contrast
/// of 4,8 : 1 on white and over 3 : 1 on a dark surface (WCAG 2.1, 1.4.11 asks
/// 3 : 1 of graphics); the halo separates the line from a red, grey or busy
/// background.
abstract final class DsMarkup {
  /// The colour of the line of a mark.
  static const color = Color(0xFFDC2626);

  /// The light edge under the line.
  static const halo = Color(0xD9FFFFFF);

  /// The thinnest line, in pixels of the screenshot.
  static const double minStroke = 4;

  /// The line width is the shorter side of the screenshot divided by this:
  /// about 6 px on a 1080 px high screen, 12 px on a 2160 px one. It looks like
  /// a marker pen stroke and stays readable when the picture is shown smaller.
  static const double strokeDivisor = 180;

  /// The halo is this many times wider than the line.
  static const double haloFactor = 1.8;

  /// The size of an arrowhead: its length and half-width in stroke widths.
  static const double arrowHeadLength = 4.5;
  static const double arrowHeadHalfWidth = 2.6;

  /// The thinnest line on screen, in logical pixels, so that a mark stays
  /// visible on the small preview in the report.
  static const double minScreenStroke = 2;

  /// A drag shorter than this (logical pixels) is a click, not a mark.
  static const double minDrag = 4;

  /// The line width for a screenshot of [size] (in pixels of the picture).
  static double strokeOf(Size size) =>
      math.max(minStroke, size.shortestSide / strokeDivisor);
}
