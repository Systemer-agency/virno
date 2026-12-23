import 'package:material_ui/material_ui.dart';

import '../../typed_ahead.dart' show TypedWhileLoading;
import '../page_back_keys/back_layers.dart';

/// A `MenuAnchor` whose open menu is a «назад» layer ([BackLayers]): the
/// browser's «Назад», however pressed (and the system «назад» in a build with
/// its own window), closes the open menu first, not the layer under it or the
/// page, at every width. A menu closed by a choice, Esc or an outside click
/// removes its browser entry.
///
/// The menu of a `MenuAnchor` is an overlay, not a route: no navigator sees it
/// (the route menus, `showMenu` and `PopupMenuButton`, are layers through
/// `MenuRouteLayers`). So every `MenuAnchor` of the client is this one
/// (`test/architecture/dialog_seam_test.dart`). Its submenus (`SubmenuButton`)
/// close with it.
///
/// Esc closes the open menu, and only it. A menu opened by a click leaves the
/// focus where it was, in a field of the form under it, so Esc would go there
/// and close the form together with the menu («⋮» of a form, «Друк ▾»,
/// «Провести ▾»). So a menu that opens while the focus is elsewhere moves it
/// onto its anchor (where the menu keys, Esc and ↓ onto the first entry, work)
/// and returns it to where it was when the menu closes without a choice that
/// moved it. A menu opened from the keyboard on its button leaves the focus
/// there.
class BackMenuAnchor extends StatefulWidget {
  const BackMenuAnchor({
    super.key,
    required this.menuChildren,
    this.builder,
    this.child,
    this.controller,
    this.style,
    this.alignmentOffset,
    this.onOpen,
    this.onClose,
  });

  final List<Widget> menuChildren;
  final MenuAnchorChildBuilder? builder;
  final Widget? child;

  /// The menu controller; `null` makes the widget use its own.
  final MenuController? controller;
  final MenuStyle? style;
  final Offset? alignmentOffset;
  final VoidCallback? onOpen;
  final VoidCallback? onClose;

  @override
  State<BackMenuAnchor> createState() => _BackMenuAnchorState();
}

class _BackMenuAnchorState extends State<BackMenuAnchor> {
  MenuController? _own;
  MenuController get _controller =>
      widget.controller ?? (_own ??= MenuController());

  BackLayer? _layer;

  /// Around the anchor, under the keys of the open menu: the keyboard
  /// waits here while the menu is open ([_opened]).
  final _anchor = FocusNode(debugLabel: 'menu-anchor', skipTraversal: true);

  /// Where the keyboard was when the menu took it.
  FocusNode? _before;

  void _opened() {
    _layer ??= BackLayers.open(onBack: _controller.close);
    if (!_anchor.hasFocus) {
      _before = FocusManager.instance.primaryFocus;
      _anchor.requestFocus();
    }
    widget.onOpen?.call();
  }

  void _closed() {
    _layer?.close();
    _layer = null;
    final before = _before;
    _before = null;
    // The focus is still on the anchor: Esc, an outside click or a choice,
    // whose action runs after this with the focus back where it was.
    final back =
        before != null &&
        _anchor.hasPrimaryFocus &&
        before.context != null &&
        before.canRequestFocus;
    if (back) before.requestFocus();
    // Input typed immediately waits for the dialog a chosen entry may open
    // («Набір одразу після відкриття діалогу»).
    TypedWhileLoading.menuClosed(back ? before : null);
    widget.onClose?.call();
  }

  @override
  void dispose() {
    // `MenuAnchor` does not call `onClose` when it is removed with its menu
    // open.
    _layer?.close();
    _layer = null;
    _anchor.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final builder = widget.builder;
    final child = widget.child;
    return MenuAnchor(
      controller: _controller,
      menuChildren: widget.menuChildren,
      builder: builder == null
          ? null
          : (context, controller, child) => Focus(
              focusNode: _anchor,
              includeSemantics: false,
              child: builder(context, controller, child),
            ),
      style: widget.style,
      alignmentOffset: widget.alignmentOffset,
      onOpen: _opened,
      onClose: _closed,
      child: builder != null || child == null
          ? child
          : Focus(focusNode: _anchor, includeSemantics: false, child: child),
    );
  }
}
