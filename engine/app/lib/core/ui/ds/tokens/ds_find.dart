import 'package:material_ui/material_ui.dart';

/// The marks of a search on an open page (Ctrl+F in the help): every match is
/// lit as with a highlighter on paper, the current one more strongly and with a
/// frame.
///
/// The marks are painted see-through over the text, so a match in a table
/// header or a code span (both have their own background) stays visible and the
/// letters under the mark stay readable in every theme. The colour is the
/// accent of the theme ([ColorScheme.primary]), the same role as the keyboard
/// focus frame on a link of the page.
abstract final class DsFind {
  /// The opacity of the fill of a match that is not the current one.
  static const double matchOpacity = 0.18;

  /// The opacity of the fill of the current match.
  static const double currentOpacity = 0.42;

  /// The width of the frame round the current match.
  static const double currentEdge = 1.5;

  /// How far a mark reaches past the letters on each side.
  static const double pad = 1;

  /// The fill of a match.
  static Color match(ColorScheme scheme) =>
      scheme.primary.withValues(alpha: matchOpacity);

  /// The fill of the current match.
  static Color current(ColorScheme scheme) =>
      scheme.primary.withValues(alpha: currentOpacity);

  /// The frame of the current match.
  static Color currentFrame(ColorScheme scheme) => scheme.primary;
}
