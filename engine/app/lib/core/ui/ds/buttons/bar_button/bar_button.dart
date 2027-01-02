// The key goes to the Material button this component builds, so tests find that
// button by `Key(…)` (see `../button_style.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../button_style.dart';

/// A button of a bar or a menu of the shell: an entry of the phone bar, «+» on it,
/// «Згорнути меню» under the sections. The bar says how high it is and what it
/// shows (a picture over a word, beside it or alone); the focus, the mouse and a
/// disabled state are those of every button.
///
/// With a text key the button is `action:<key>` in the semantics tree.
class BarButton extends StatelessWidget {
  const BarButton({
    required Key key,
    required this.onPressed,
    required this.height,
    required this.child,
    this.fill,
    this.ink,
    this.radius,
  }) : kind = DsButtonKind.text,
       width = null,
       _key = key;

  /// The one main action of the bar, [width] wide.
  const BarButton.main({
    required Key key,
    required this.onPressed,
    required this.height,
    required double this.width,
    required this.child,
    this.radius,
  }) : kind = DsButtonKind.filled,
       fill = null,
       ink = null,
       _key = key;

  final Key _key;
  final DsButtonKind kind;
  final VoidCallback? onPressed;
  final double height;

  /// `null`: as wide as the bar gives.
  final double? width;

  /// The mark of the entry that is open now.
  final Color? fill;
  final Color? ink;

  /// `null`: the corners of a tile, less the gap between it and the edge of the
  /// bar.
  final double? radius;
  final Widget child;

  @override
  Widget build(BuildContext context) => dsButton(
    kind: kind,
    key: _key,
    onPressed: onPressed,
    label: child,
    style: ButtonStyle(
      minimumSize: WidgetStatePropertyAll(Size(width ?? 0, height)),
      maximumSize: WidgetStatePropertyAll(
        Size(width ?? double.infinity, height),
      ),
      padding: const WidgetStatePropertyAll(EdgeInsets.zero),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(
            radius ?? DsShape.of(context).radiusCard - DsSpace.sm,
          ),
        ),
      ),
      backgroundColor: fill == null ? null : WidgetStatePropertyAll(fill),
      foregroundColor: ink == null ? null : WidgetStatePropertyAll(ink),
    ),
  );
}
