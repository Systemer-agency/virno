/// Design system buttons («Кнопки»).
///
/// Plain actions use the Material buttons themselves (`FilledButton`,
/// `OutlinedButton`, `TextButton` and their `.icon` forms), styled once by the
/// theme: the same height ([DsSize.button]) for every kind, the same icon size
/// ([DsSize.iconMd]) and the same radius. The components in the folders next to
/// this file cover what the theme cannot: a destructive action, a button with
/// progress inside, an icon button with a mandatory tooltip, a split button, a
/// toolbar row and the two actions that must look the same on every screen
/// («Створити (Ins)», «Сформувати (Ctrl+Enter)»).
///
/// Every component passes its `key` to the Material button it builds, so a test
/// can still find the actual `FilledButton` / `OutlinedButton` / `IconButton`
/// by its `Key('…')` and read `onPressed`. That is why the constructors take
/// `key` without passing it to `super`.
library;

import 'package:material_ui/material_ui.dart';

import '../semantics_id.dart';
import '../tokens/ds_hover.dart';
import '../tokens/ds_tokens.dart';

/// Button weight: [filled] is the primary action of a screen or dialog (only
/// one in each), [outlined] the other actions of a toolbar, [text] dismissive
/// and minor actions («Скасувати», «Закрити»).
enum DsButtonKind { filled, outlined, text }

/// Builds the Material button of [kind] (with an icon if [icon] is set). The
/// button components in this folder share it; `ds.dart` hides it, so screens
/// never build a button through it. A button with a text key is `action:<key>`
/// in the semantics tree ([actionIdOf]).
Widget dsButton({
  required DsButtonKind kind,
  required Key? key,
  required VoidCallback? onPressed,
  required Widget label,
  Widget? icon,
  ButtonStyle? style,
  bool autofocus = false,
  FocusNode? focusNode,
}) => withSemanticsId(
  actionIdOf(key),
  _materialButton(
    kind: kind,
    key: key,
    onPressed: onPressed,
    label: label,
    icon: icon,
    style: style,
    autofocus: autofocus,
    focusNode: focusNode,
  ),
);

Widget _materialButton({
  required DsButtonKind kind,
  required Key? key,
  required VoidCallback? onPressed,
  required Widget label,
  Widget? icon,
  ButtonStyle? style,
  bool autofocus = false,
  FocusNode? focusNode,
}) => switch ((kind, icon)) {
  (DsButtonKind.filled, null) => FilledButton(
    key: key,
    onPressed: onPressed,
    style: style,
    autofocus: autofocus,
    focusNode: focusNode,
    child: label,
  ),
  (DsButtonKind.filled, final Widget i) => FilledButton.icon(
    key: key,
    onPressed: onPressed,
    style: style,
    autofocus: autofocus,
    focusNode: focusNode,
    icon: i,
    label: label,
  ),
  (DsButtonKind.outlined, null) => OutlinedButton(
    key: key,
    onPressed: onPressed,
    style: style,
    autofocus: autofocus,
    focusNode: focusNode,
    child: label,
  ),
  (DsButtonKind.outlined, final Widget i) => OutlinedButton.icon(
    key: key,
    onPressed: onPressed,
    style: style,
    autofocus: autofocus,
    focusNode: focusNode,
    icon: i,
    label: label,
  ),
  (DsButtonKind.text, null) => TextButton(
    key: key,
    onPressed: onPressed,
    style: style,
    autofocus: autofocus,
    focusNode: focusNode,
    child: label,
  ),
  (DsButtonKind.text, final Widget i) => TextButton.icon(
    key: key,
    onPressed: onPressed,
    style: style,
    autofocus: autofocus,
    focusNode: focusNode,
    icon: i,
    label: label,
  ),
};

/// Styles of the button components. Screens never build a `ButtonStyle`:
/// the architecture test (`engine/app/test/architecture/button_style_test.dart`)
/// fails on `styleFrom` / `ButtonStyle` outside `lib/core/ui/ds/`.
abstract final class DsButtonStyle {
  /// The theme's padding of filled and outlined buttons.
  static const padding = EdgeInsets.symmetric(horizontal: DsSpace.lg);

  /// The theme padding of text buttons: tighter, but the same height.
  static const textPadding = EdgeInsets.symmetric(horizontal: DsSpace.md);

  static const _minimumSize = Size(DsSize.buttonMinWidth, DsSize.button);

  /// Shared geometry of the theme's filled, outlined and text buttons, with the
  /// theme's corner [radius] (`DsShape.radiusControl`). The tokens already
  /// include the density: the theme's «compact» would cut another 8 px of
  /// height.
  static ButtonStyle base({
    required EdgeInsetsGeometry padding,
    required double radius,
  }) => ButtonStyle(
    padding: WidgetStatePropertyAll(padding),
    minimumSize: const WidgetStatePropertyAll(_minimumSize),
    iconSize: const WidgetStatePropertyAll(DsSize.iconMd),
    shape: WidgetStatePropertyAll(
      RoundedRectangleBorder(borderRadius: BorderRadius.circular(radius)),
    ),
    visualDensity: VisualDensity.standard,
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
  );

  /// Icon buttons of the theme: a [DsSize.button] square, a
  /// [DsSize.iconMd] glyph.
  static const ButtonStyle icon = ButtonStyle(
    padding: WidgetStatePropertyAll(EdgeInsets.zero),
    minimumSize: WidgetStatePropertyAll(Size.square(DsSize.button)),
    iconSize: WidgetStatePropertyAll(DsSize.iconMd),
    visualDensity: VisualDensity.standard,
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
  );

  /// A dense icon button: grid rows, panel headers.
  static const ButtonStyle iconDense = ButtonStyle(
    padding: WidgetStatePropertyAll(EdgeInsets.zero),
    minimumSize: WidgetStatePropertyAll(Size.square(DsSize.iconButtonDense)),
    fixedSize: WidgetStatePropertyAll(Size.square(DsSize.iconButtonDense)),
    iconSize: WidgetStatePropertyAll(DsSize.iconSm),
    visualDensity: VisualDensity.standard,
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
  );

  /// Adapts [style] (the theme's if `null`) to a finger: the button takes a
  /// [DsSize.touchTarget] square, the visible fixed-size button ([iconDense])
  /// stays centred in it, and a press anywhere in the square presses it
  /// (`MaterialTapTargetSize.padded` with the standard density, which pads to
  /// `kMinInteractiveDimension` = [DsSize.touchTarget]).
  static ButtonStyle fingerTarget(ButtonStyle? style) =>
      (style ?? const ButtonStyle()).copyWith(
        tapTargetSize: MaterialTapTargetSize.padded,
        visualDensity: VisualDensity.standard,
      );

  /// A destructive action of [kind] in the error colours.
  static ButtonStyle danger(ColorScheme scheme, DsButtonKind kind) =>
      switch (kind) {
        DsButtonKind.filled => FilledButton.styleFrom(
          backgroundColor: scheme.error,
          foregroundColor: scheme.onError,
        ),
        DsButtonKind.outlined =>
          OutlinedButton.styleFrom(foregroundColor: scheme.error).copyWith(
            overlayColor: DsHover.overlay(scheme.error),
            side: WidgetStateProperty.resolveWith(
              (states) => BorderSide(
                color: states.contains(WidgetState.disabled)
                    ? scheme.onSurface.withValues(alpha: 0.12)
                    : scheme.error,
              ),
            ),
          ),
        DsButtonKind.text => TextButton.styleFrom(
          foregroundColor: scheme.error,
        ).copyWith(overlayColor: DsHover.overlay(scheme.error)),
      };
}
