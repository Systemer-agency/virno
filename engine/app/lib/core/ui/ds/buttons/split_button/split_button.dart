import 'package:material_ui/material_ui.dart';

import '../../../actions/back_menu_anchor/back_menu_anchor.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../busy_button/busy_button.dart';
import '../button_style.dart';

/// A split button: the main part runs the default action, and the arrow opens
/// the menu of the other variants.
///
/// - Outlined (the default): both parts share one border and the control
///   radius, as in the print button «Друк ▾».
/// - [filled]: the primary action, like a `FilledButton`: two filled parts with
///   a surface hairline between them and the control radius on the outer
///   corners, as in «Провести ▾» of a document or «Записати і закрити ▾» of a
///   card (`ActionButtons` builds it for an `AppAction` with a `menu`).
///
/// [icon] is optional; a [busy] button shows a spinner in its place (even when
/// it has no icon). The keys go to the Material buttons ([mainKey], [menuKey]);
/// a text key that is not `action-…` is `action:<key>` in the semantics tree,
/// or the identifiers are given ([mainSemanticsId], [menuSemanticsId]).
class SplitButton extends StatelessWidget {
  const SplitButton({
    super.key,
    this.icon,
    required this.label,
    required this.onPressed,
    required this.menuChildren,
    required this.menuEnabled,
    this.filled = false,
    this.tooltip,
    this.menuTooltip,
    this.busy = false,
    this.mainKey,
    this.menuKey,
    this.mainSemanticsId,
    this.menuSemanticsId,
    this.focusNode,
    this.menuFocusNode,
  });

  final IconData? icon;
  final Widget label;

  /// The default action; `null` disables the button.
  final VoidCallback? onPressed;
  final List<Widget> menuChildren;
  final bool menuEnabled;

  /// The main action of the place: filled, not outlined.
  final bool filled;
  final String? tooltip;
  final String? menuTooltip;

  /// The action is running: both parts disabled, a spinner in place of the
  /// icon.
  final bool busy;
  final Key? mainKey;
  final Key? menuKey;

  /// The semantics identifiers of the parts; if `null`, they come from the keys
  /// ([actionIdOf]).
  final String? mainSemanticsId;
  final String? menuSemanticsId;

  /// The focus of the parts, kept by the owner (`ActionButtons` returns the
  /// focus to the button whose action has finished).
  final FocusNode? focusNode;
  final FocusNode? menuFocusNode;

  /// The width of the line between the two parts of a [filled] button.
  static const double _seam = 1;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final radius = Radius.circular(DsShape.of(context).radiusControl);
    final mainEnabled = !busy && onPressed != null;
    final arrowEnabled = !busy && menuEnabled;
    final outlined = DsShape.of(context).outlined;
    final side = !outlined
        ? null
        : BorderSide(
            color: mainEnabled || arrowEnabled
                ? scheme.onSurface
                : scheme.outlineVariant,
          );
    Widget tip(String? message, Widget child) =>
        message == null ? child : Tooltip(message: message, child: child);
    final mainShape = RoundedRectangleBorder(
      borderRadius: BorderRadius.horizontal(left: radius),
    );
    final arrowShape = RoundedRectangleBorder(
      borderRadius: BorderRadius.horizontal(right: radius),
    );
    const mainPadding = EdgeInsets.only(left: DsSpace.lg, right: DsSpace.md);
    final leading = busy
        ? const DsSpinner()
        : icon == null
        ? null
        : Icon(icon);
    final Widget mainButton;
    if (filled) {
      final style = FilledButton.styleFrom(
        shape: mainShape,
        padding: mainPadding,
      );
      mainButton = leading == null
          ? FilledButton(
              key: mainKey,
              style: style,
              focusNode: focusNode,
              onPressed: mainEnabled ? onPressed : null,
              child: label,
            )
          : FilledButton.icon(
              key: mainKey,
              style: style,
              focusNode: focusNode,
              onPressed: mainEnabled ? onPressed : null,
              icon: leading,
              label: label,
            );
    } else {
      final style = OutlinedButton.styleFrom(
        side: side,
        shape: mainShape,
        padding: mainPadding,
      );
      mainButton = leading == null
          ? OutlinedButton(
              key: mainKey,
              style: style,
              focusNode: focusNode,
              onPressed: mainEnabled ? onPressed : null,
              child: label,
            )
          : OutlinedButton.icon(
              key: mainKey,
              style: style,
              focusNode: focusNode,
              onPressed: mainEnabled ? onPressed : null,
              icon: leading,
              label: label,
            );
    }
    final main = withSemanticsId(
      mainSemanticsId ?? actionIdOf(mainKey),
      tip(tooltip, mainButton),
    );
    final arrowSize = Size(DsSize.fieldButton, DsButtonStyle.heightOf(context));
    const arrowPadding = EdgeInsets.symmetric(horizontal: DsSpace.xxs);
    const arrowIcon = Icon(DsIcons.caretDown, size: DsSize.dropdownIcon);
    final menu = BackMenuAnchor(
      menuChildren: menuChildren,
      builder: (context, controller, _) {
        final VoidCallback? toggle = arrowEnabled
            ? () => controller.isOpen ? controller.close() : controller.open()
            : null;
        final arrow = filled
            ? FilledButton(
                key: menuKey,
                focusNode: menuFocusNode,
                style: FilledButton.styleFrom(
                  shape: arrowShape,
                  minimumSize: arrowSize,
                  padding: arrowPadding,
                ),
                onPressed: toggle,
                child: arrowIcon,
              )
            : OutlinedButton(
                key: menuKey,
                focusNode: menuFocusNode,
                style: OutlinedButton.styleFrom(
                  side: side,
                  shape: arrowShape,
                  minimumSize: arrowSize,
                  padding: arrowPadding,
                ),
                onPressed: toggle,
                child: arrowIcon,
              );
        return withSemanticsId(
          menuSemanticsId ?? actionIdOf(menuKey),
          tip(menuTooltip, arrow),
        );
      },
    );
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: filled
          // A hairline of the surface between the two filled parts.
          ? [main, const SizedBox(width: _seam), menu]
          // The arrow shares the border with the main part; without a border a
          // soft line stands between the two.
          : [
              main,
              Transform.translate(
                offset: const Offset(-_seam, 0),
                child: outlined
                    ? menu
                    : DecoratedBox(
                        position: DecorationPosition.foreground,
                        decoration: BoxDecoration(
                          border: Border(
                            left: BorderSide(color: scheme.outlineVariant),
                          ),
                        ),
                        child: menu,
                      ),
              ),
            ],
    );
  }
}
