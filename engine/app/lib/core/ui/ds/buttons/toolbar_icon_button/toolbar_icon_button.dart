// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../button_style.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../../input_mode/input_mode.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_tokens.dart';
import '../button_style.dart';

/// An icon-only command of a toolbar, panel header or grid. The tooltip is
/// mandatory: it is the only name of the command that the user sees (with its
/// key, e.g. «Оновити (F5)»).
class ToolbarIconButton extends StatelessWidget {
  const ToolbarIconButton({
    Key? key,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.dense = false,
    this.color,
    this.focusNode,
    this.autofocus = false,
    this.inTabOrder = true,
    this.touchTarget = false,
    this.face,
  }) : _key = key;

  final Key? _key;
  final IconData icon;
  final String tooltip;
  final VoidCallback? onPressed;

  /// The small form for grid rows and panel headers.
  final bool dense;

  /// Only a colour that carries meaning (`scheme.toneColor(...)`, the favourite
  /// star); if `null`, the theme's colour.
  final Color? color;
  final FocusNode? focusNode;
  final bool autofocus;

  /// `false` for a mouse button whose command has its own key (the delete
  /// button of a row: Del on the row). Tab and Enter skip it, so the Enter that
  /// moves from field to field never presses it.
  final bool inTabOrder;

  /// `true` for a button that a finger presses on a phone (the star of a list
  /// row). In the touch mode ([InputMode.touch]) it takes at least a
  /// [DsSize.touchTarget] square with the same icon (a [dense] one keeps its
  /// small square centred in it); with the mouse it keeps its size.
  final bool touchTarget;

  /// A face drawn instead of [icon], within the size of the button: the mark a
  /// module gives the button of its panel on the top bar (`ShellMark`). [icon]
  /// remains its name where no face is drawn.
  final Widget? face;

  /// `action:<key>` with a text key ([actionIdOf]).
  @override
  Widget build(BuildContext context) {
    final finger = touchTarget && InputModeScope.of(context) == InputMode.touch;
    final button = _button(finger);
    return withSemanticsId(
      actionIdOf(_key),
      inTabOrder ? button : ExcludeFocus(child: button),
    );
  }

  Widget _button(bool finger) {
    final style = dense ? DsButtonStyle.iconDense : null;
    return IconButton(
      key: _key,
      tooltip: tooltip,
      onPressed: onPressed,
      color: color,
      focusNode: focusNode,
      autofocus: autofocus,
      style: finger ? DsButtonStyle.fingerTarget(style) : style,
      icon: switch (face) {
        final face? => _Face(child: face),
        null => Icon(icon),
      },
    );
  }
}

/// A button's face ([ToolbarIconButton.face]). It fills the button, so the
/// Material highlight under it is barely visible, and the face shows the state
/// itself: a 2 px [DsColors.focusRing] ring around it while the button has the
/// keyboard focus, and a light layer over it under the mouse.
class _Face extends StatefulWidget {
  const _Face({required this.child});

  final Widget child;

  /// The key of the focus ring (tests).
  static const ringKey = Key('toolbar-face-ring');

  @override
  State<_Face> createState() => _FaceState();
}

class _FaceState extends State<_Face> {
  FocusNode? _button;
  bool _hover = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final node = Focus.maybeOf(context);
    if (identical(node, _button)) return;
    _button?.removeListener(_changed);
    _button = node?..addListener(_changed);
  }

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addHighlightModeListener(_mode);
  }

  @override
  void dispose() {
    _button?.removeListener(_changed);
    FocusManager.instance.removeHighlightModeListener(_mode);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  void _mode(FocusHighlightMode _) => _changed();

  @override
  Widget build(BuildContext context) {
    // As Material shows the focus of a button: by the keyboard, not after
    // a touch.
    final focused =
        (_button?.hasFocus ?? false) &&
        FocusManager.instance.highlightMode == FocusHighlightMode.traditional;
    final scheme = Theme.of(context).colorScheme;
    return MouseRegion(
      onEnter: (_) => setState(() => _hover = true),
      onExit: (_) => setState(() => _hover = false),
      child: DecoratedBox(
        key: focused ? _Face.ringKey : null,
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          color: _hover ? scheme.surface.withValues(alpha: 0.16) : null,
          border: focused
              ? Border.all(
                  color: DsColors.of(context).focusRing,
                  width: 2,
                  strokeAlign: BorderSide.strokeAlignOutside,
                )
              : null,
        ),
        child: widget.child,
      ),
    );
  }
}
