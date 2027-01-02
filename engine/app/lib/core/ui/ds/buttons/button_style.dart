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

import '../../input_mode/input_mode.dart';
import '../semantics_id.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_hover.dart';
import '../tokens/ds_shape.dart';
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

  /// The label of a button.
  static const _label = TextStyle(
    fontFamily: DsFont.text,
    fontFamilyFallback: [DsFont.fallback],
    fontSize: DsFontSize.body,
    fontWeight: DsFontWeight.strong,
  );

  /// The label of a button of a compact bar ([inBar]).
  static const _compactLabel = TextStyle(
    fontFamily: DsFont.text,
    fontFamilyFallback: [DsFont.fallback],
    fontSize: DsFontSize.caption,
    fontWeight: DsFontWeight.strong,
  );

  /// The one thing to do on a screen: a block of ink with the letters of the
  /// paper. Under the mouse the ink is a step lighter; a button that does not
  /// answer now is a pale block with muted letters. With the keyboard it gets a
  /// ring lighter than the ink.
  static ButtonStyle filled(ColorScheme scheme) => ButtonStyle(
    elevation: const WidgetStatePropertyAll(0),
    textStyle: const WidgetStatePropertyAll(_label),
    overlayColor: WidgetStateProperty.resolveWith(
      (states) => states.contains(WidgetState.pressed)
          ? Colors.transparent
          : states.contains(WidgetState.hovered)
          ? scheme.onPrimary.withValues(alpha: DsHover.onInk)
          : null,
    ),
    side: WidgetStateProperty.resolveWith(
      (states) => states.contains(WidgetState.focused)
          ? BorderSide(color: scheme.outline, width: DsLine.focus)
          : BorderSide.none,
    ),
  );

  /// An outlined button, the other actions of a screen: a white sheet with an
  /// outline and letters of ink.
  static ButtonStyle outlined(
    ColorScheme scheme,
    DsColors colors, {
    required Color fill,
    required bool outlined,
  }) => ButtonStyle(
    textStyle: const WidgetStatePropertyAll(_label),
    foregroundColor: WidgetStateProperty.resolveWith(
      (states) => _ink(scheme.onSurface, scheme, states),
    ),
    iconColor: WidgetStateProperty.resolveWith(
      (states) => _ink(scheme.onSurface, scheme, states),
    ),
    backgroundColor: WidgetStateProperty.resolveWith(
      (states) => states.contains(WidgetState.disabled)
          ? (outlined ? Colors.transparent : fill.withValues(alpha: 0.5))
          : fill,
    ),
    side: WidgetStateProperty.resolveWith(
      (states) => states.contains(WidgetState.disabled)
          ? (outlined
                ? BorderSide(color: scheme.outlineVariant)
                : BorderSide.none)
          : states.contains(WidgetState.focused)
          ? BorderSide(color: colors.focusRing, width: DsLine.focus)
          : outlined
          ? BorderSide(color: scheme.onSurface)
          : BorderSide.none,
    ),
    overlayColor: DsHover.overlay(scheme.onSurface),
  );

  /// A text button, a small action or a way out («Скасувати»): underlined ink,
  /// as a link of the brand book.
  static ButtonStyle text(ColorScheme scheme, DsColors colors) => ButtonStyle(
    textStyle: const WidgetStatePropertyAll(_label),
    foregroundColor: WidgetStateProperty.resolveWith(
      (states) => states.contains(WidgetState.disabled)
          ? scheme.onSurface.withValues(alpha: DsOpacity.disabled)
          : scheme.onSurface,
    ),
    side: WidgetStateProperty.resolveWith(
      (states) => states.contains(WidgetState.focused)
          ? BorderSide(color: colors.focusRing, width: DsLine.focus)
          : BorderSide.none,
    ),
    overlayColor: DsHover.overlay(scheme.onSurface),
  );

  /// The buttons of the bar over the page inside [child]: each text and icon
  /// button is a tile on the colour of the section, [side] high.
  static Widget onTopBar({required Widget child, required double side}) =>
      Builder(
        builder: (context) {
          final theme = Theme.of(context);
          final scheme = theme.colorScheme;
          final shape = DsShape.ofTheme(theme);
          final edge = WidgetStateProperty.resolveWith(
            (Set<WidgetState> states) => states.contains(WidgetState.focused)
                ? BorderSide(
                    color: DsColors.of(context).focusRing,
                    width: DsLine.focus,
                  )
                : shape.tileSide(scheme),
          );
          final fill = WidgetStatePropertyAll(scheme.secondaryContainer);
          final form = WidgetStatePropertyAll(
            RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(shape.radiusControl),
            ),
          );
          final ink = WidgetStatePropertyAll(scheme.onSurface);
          return _BarGround(
            side: side,
            text: TextButtonTheme.of(context),
            icon: IconButtonTheme.of(context),
            child: TextButtonTheme(
              data: TextButtonThemeData(
                style: ButtonStyle(
                  textStyle: const WidgetStatePropertyAll(_label),
                  foregroundColor: ink,
                  iconColor: ink,
                  backgroundColor: fill,
                  minimumSize: WidgetStatePropertyAll(Size(0, side)),
                  padding: const WidgetStatePropertyAll(
                    EdgeInsets.symmetric(horizontal: DsSpace.lg),
                  ),
                  shape: form,
                  side: edge,
                  overlayColor: DsHover.overlay(scheme.onSurface),
                ).merge(TextButtonTheme.of(context).style),
              ),
              child: IconButtonTheme(
                data: IconButtonThemeData(
                  style: ButtonStyle(
                    foregroundColor: ink,
                    backgroundColor: fill,
                    minimumSize: WidgetStatePropertyAll(Size.square(side)),
                    shape: form,
                    side: edge,
                  ).merge(IconButtonTheme.of(context).style),
                ),
                child: child,
              ),
            ),
          );
        },
      );

  /// The height of a tile of the bar [context] is in.
  static double heightOfBar(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_BarGround>()?.side ??
      DsSize.barTile;

  /// A text button inside a tile of the bar: no fill of its own, [side] of room
  /// before and after its words.
  static ButtonStyle bare(double side) => ButtonStyle(
    backgroundColor: const WidgetStatePropertyAll(Colors.transparent),
    side: const WidgetStatePropertyAll(BorderSide.none),
    padding: WidgetStatePropertyAll(EdgeInsets.symmetric(horizontal: side)),
  );

  /// The icon buttons inside a tile of the bar: no fill of their own.
  static Widget bareIcons({required Widget child}) => Builder(
    builder: (context) => IconButtonTheme(
      data: IconButtonThemeData(
        style: const ButtonStyle(
          backgroundColor: WidgetStatePropertyAll(Colors.transparent),
          side: WidgetStatePropertyAll(BorderSide.none),
        ).merge(IconButtonTheme.of(context).style),
      ),
      child: child,
    ),
  );

  /// Gives the buttons of the page back to what opens from the bar ([onTopBar]):
  /// a dialog is a sheet of its own, where a tile of the bar would not be seen.
  /// [from] is read at once: it may be gone while the dialog is still open.
  static Widget Function(Widget child) offBar(BuildContext from) {
    final bar = from.getInheritedWidgetOfExactType<_BarGround>();
    return (child) => bar == null
        ? child
        : TextButtonTheme(
            data: bar.text,
            child: IconButtonTheme(data: bar.icon, child: child),
          );
  }

  /// The buttons of a row of commands inside [child]: [DsSize.barButton] high and,
  /// all but the filled one, with the edge of a field ([ColorScheme.outline]). In
  /// touch mode a button keeps its full height.
  static Widget inBar(
    BuildContext context,
    Widget child, {
    bool compact = false,
  }) {
    final scheme = Theme.of(context).colorScheme;
    // A finger keeps its full target.
    final touch = InputModeScope.of(context) == InputMode.touch;
    final small = compact && !touch;
    final height = touch
        ? DsSize.button
        : (small ? DsSize.compactButton : DsSize.barButton);
    final size = ButtonStyle(
      minimumSize: WidgetStatePropertyAll(Size(DsSize.buttonMinWidth, height)),
      padding: WidgetStatePropertyAll(
        EdgeInsets.symmetric(horizontal: small ? DsSpace.md : DsSpace.lg),
      ),
      // As the label of the theme, so that a resize can animate between them.
      textStyle: small ? const WidgetStatePropertyAll(_compactLabel) : null,
    );
    final outlined = OutlinedButtonTheme.of(context).style;
    final side = outlined?.side;
    return FilledButtonTheme(
      data: FilledButtonThemeData(
        style: size.merge(FilledButtonTheme.of(context).style),
      ),
      child: OutlinedButtonTheme(
        data: OutlinedButtonThemeData(
          style: size
              .copyWith(
                side: WidgetStateProperty.resolveWith(
                  (states) =>
                      states.contains(WidgetState.focused) ||
                          states.contains(WidgetState.disabled)
                      ? side?.resolve(states)
                      : DsShape.of(context).outlined
                      ? BorderSide(color: scheme.outline)
                      : BorderSide.none,
                ),
              )
              .merge(outlined),
        ),
        child: TextButtonTheme(
          data: TextButtonThemeData(
            style: size.merge(TextButtonTheme.of(context).style),
          ),
          child: IconButtonTheme(
            data: IconButtonThemeData(
              style: ButtonStyle(
                minimumSize: WidgetStatePropertyAll(Size.square(height)),
              ).merge(IconButtonTheme.of(context).style),
            ),
            child: SegmentedButtonTheme(
              data: SegmentedButtonThemeData(
                style: ButtonStyle(
                  // A SegmentedButton takes its height from the density alone.
                  visualDensity: VisualDensity(vertical: (height - 40) / 4),
                ).merge(SegmentedButtonTheme.of(context).style),
              ),
              child: child,
            ),
          ),
        ),
      ),
    );
  }

  /// The links of the title of a sheet inside [child]: as low as the title, so
  /// sheets side by side start on one line, and with little room at the sides, so
  /// a link ends at the edge of the sheet. A finger gets the full button.
  static Widget inTitle(BuildContext context, Widget child) {
    if (InputModeScope.of(context) == InputMode.touch) return child;
    return TextButtonTheme(
      data: TextButtonThemeData(
        style: const ButtonStyle(
          minimumSize: WidgetStatePropertyAll(Size(0, DsSize.iconButtonDense)),
          padding: WidgetStatePropertyAll(
            EdgeInsets.symmetric(horizontal: DsSpace.xs),
          ),
        ).merge(TextButtonTheme.of(context).style),
      ),
      child: child,
    );
  }

  /// The height of the buttons around [context]: that of a row of commands
  /// inside one ([inBar]), of a form elsewhere.
  static double heightOf(BuildContext context) =>
      FilledButtonTheme.of(context).style?.minimumSize
          ?.resolve(const {})
          ?.height ??
      DsSize.button;

  static Color _ink(Color color, ColorScheme scheme, Set<WidgetState> states) =>
      states.contains(WidgetState.disabled)
      ? scheme.onSurface.withValues(alpha: DsOpacity.disabled)
      : color;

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
          OutlinedButton.styleFrom(
            foregroundColor: scheme.error,
            iconColor: scheme.error,
          ).copyWith(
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

/// Keeps the height of the tiles of the bar, and the buttons of the page for what
/// leaves it ([DsButtonStyle.offBar]).
class _BarGround extends InheritedWidget {
  const _BarGround({
    required this.side,
    required this.text,
    required this.icon,
    required super.child,
  });

  final double side;
  final TextButtonThemeData text;
  final IconButtonThemeData icon;

  @override
  bool updateShouldNotify(_BarGround old) =>
      side != old.side || text != old.text || icon != old.icon;
}
