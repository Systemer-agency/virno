import 'package:material_ui/material_ui.dart';

/// What the interface does on hover and press («Наведення»).
///
/// Hover feedback is as small as possible. One rule for the whole program, set
/// here and in the theme (`AppTheme.build`), not screen by screen:
/// - no Material ripple (`splashFactory: NoSplash` in the theme): a press
///   changes the fill immediately;
/// - a side menu entry: a fill of [opacity] in the text colour of the panel,
///   immediately ([fade]); the selected entry does not change on hover
///   ([navItem]);
/// - a tab other than the current one: the same light fill as a menu entry
///   ([opacity], drawn by `AppTabBar`) and a slightly darker label; the current
///   tab does not change; no ink of `TabBar` ([none]);
/// - rows of tables, journals and reports: nothing on hover; the row cursor
///   shows where the work is, as in BAS;
/// - buttons, reference fields, cells that open something: a light fill
///   ([overlay]) or the hand cursor, immediately;
/// - none of these touches the keyboard focus, which stays fully visible.
///
/// Touch has no hover at all (a finger is not a pointer that hovers).
abstract final class DsHover {
  /// Opacity of the hover fill, applied to the content colour: barely visible.
  static const double opacity = 0.05;

  /// The light of the paper over a button of ink under the mouse.
  static const double onInk = 0.14;

  /// The fill under a press: as much again as [opacity], so a click is
  /// seen without a wave.
  static const double pressedOpacity = 0.10;

  /// The keyboard focus fill of a button: Material 3's own focus state layer,
  /// kept unchanged so that the keyboard UX keeps its marks.
  static const double focusOpacity = 0.10;

  /// The hover fill appears and disappears immediately, with no fade
  /// (`InkWell.hoverDuration` of the places that set it).
  static const Duration fade = Duration.zero;

  /// The overlay of a button whose content colour is [content]:
  /// [pressedOpacity] on press, [opacity] on hover, [focusOpacity] with
  /// keyboard focus (in the order of Material 3).
  static WidgetStateProperty<Color?> overlay(Color content) =>
      WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.pressed)) {
          return content.withValues(alpha: pressedOpacity);
        }
        if (states.contains(WidgetState.hovered)) {
          return content.withValues(alpha: opacity);
        }
        if (states.contains(WidgetState.focused)) {
          return content.withValues(alpha: focusOpacity);
        }
        return null;
      });

  /// The overlay of a side menu entry, in the text colour [content] of the
  /// panel: [opacity] on hover; nothing on the [selected] entry and nothing on
  /// press (the section opens immediately and the selection fill is the
  /// response). The focus is no fill either: the entry draws a ring (`NavInk`).
  static WidgetStateProperty<Color?> navItem(
    Color content, {
    required bool selected,
  }) => WidgetStateProperty.resolveWith((states) {
    if (states.contains(WidgetState.pressed)) return Colors.transparent;
    if (states.contains(WidgetState.hovered)) {
      return selected ? Colors.transparent : content.withValues(alpha: opacity);
    }
    if (states.contains(WidgetState.focused)) return Colors.transparent;
    return null;
  });

  /// No fill on hover or press (a table header, the ink of a tab, whose light
  /// fill the strip `AppTabBar` draws itself): the hand cursor is the only
  /// response. Focus is left to the theme (`null`).
  static final WidgetStateProperty<Color?> none =
      WidgetStateProperty.resolveWith(
        (states) =>
            states.contains(WidgetState.pressed) ||
                states.contains(WidgetState.hovered)
            ? Colors.transparent
            : null,
      );
}
