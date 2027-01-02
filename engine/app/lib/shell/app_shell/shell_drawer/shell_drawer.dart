import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/page_back_keys/page_back_keys.dart';
import '../../../core/ui/ds/ds.dart';

/// The side menu over the page: the «☰» drawer of a phone, and on a wider
/// window the menu slid out from the panel of icons. It is the shell's own
/// drawer, built on the motion tokens, instead of the standard
/// `Scaffold.drawer`, whose 246 ms and curve are Flutter's own.
///
/// * **In and out.** [drawer] slides in from the left edge over [child] over
///   [DsDuration.drawerOpen] with [DsMotion.standard] and back over
///   [DsDuration.drawerClose] with [DsMotion.standardReverse]; the scrim
///   (`ColorScheme.scrim` at [DsOpacity.scrim]) fades in and out with it, and
///   the panel casts a card shadow (`DsShape.elevationCard`). With system
///   animations off, it appears and disappears immediately.
/// * **Closed by** a tap on the scrim, a leftward swipe of the panel or the
///   scrim (it follows the finger; released past halfway or flung left, it
///   closes, otherwise it comes back), Esc, the system «назад» ([BackLayers]:
///   the drawer closes, not the page under it) and [close].
/// * **The keyboard.** When opened, it takes the focus immediately, without
///   waiting for the motion: the focus goes to the first menu entry, and Tab
///   cycles inside the drawer; when closed, the focus goes back where it was
///   (the «☰» button). The shell's keys (Alt+1…9) work from it.
/// * While the drawer is open, the page under it takes no taps and is not read
///   by a screen reader.
///
/// The shell builds it at every width, so the page keeps its place in the tree
/// when the window changes; without [drawer] (the panel is pinned beside the
/// page) nothing is over the page, and an open drawer disappears immediately.
class ShellDrawer extends StatefulWidget {
  const ShellDrawer({
    super.key,
    required this.child,
    required this.drawer,
    this.width = 200,
    this.onChanged,
  });

  /// The page and its bars, under the drawer.
  final Widget child;

  /// The menu in the drawer; `null` if there is no drawer at this width.
  final Widget? drawer;

  /// The width of the panel.
  final double width;

  /// The drawer has opened or closed: what stands beside it says so (the bar of a
  /// phone).
  final VoidCallback? onChanged;

  @override
  State<ShellDrawer> createState() => ShellDrawerState();
}

class ShellDrawerState extends State<ShellDrawer>
    with SingleTickerProviderStateMixin {
  late final AnimationController _motion = AnimationController(
    vsync: this,
    duration: DsDuration.drawerOpen,
    reverseDuration: DsDuration.drawerClose,
  )..addStatusListener(_onStatus);

  late final CurvedAnimation _curve = CurvedAnimation(
    parent: _motion,
    curve: DsMotion.standard,
    reverseCurve: DsMotion.standardReverse,
  );

  final _scope = FocusScopeNode(debugLabel: 'ShellDrawer');

  /// Where the focus was when the drawer opened.
  FocusNode? _before;

  /// The system «назад» layer while the drawer is open.
  BackLayer? _layer;

  /// A finger drags the panel: the motion follows it, no curve.
  bool _dragging = false;

  /// Set when a finger has moved the panel: after the finger lifts, the panel
  /// goes on from where it was left without the curve, until it rests. Applying
  /// the curve to the controller's value would draw it elsewhere in the first
  /// frame: released at 0.4, it would jump to 0.8 and then slide out.
  bool _linear = false;

  /// Whether the drawer is open or opening (a close may be on its way).
  bool get isOpen =>
      _motion.status == AnimationStatus.forward ||
      _motion.status == AnimationStatus.completed;

  /// Whether the drawer is moving now.
  bool get isMoving => _motion.isAnimating;

  /// How far the panel is in, 0…1, as drawn (after the curve).
  double get position => _linear ? _motion.value : _curve.value;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _motion
      ..duration = DsMotion.of(context, DsDuration.drawerOpen)
      ..reverseDuration = DsMotion.of(context, DsDuration.drawerClose);
  }

  @override
  void didUpdateWidget(ShellDrawer oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The window has become wide, so the menu is now beside the page.
    if (widget.drawer == null && !_motion.isDismissed) {
      close();
      _motion.value = 0;
    }
  }

  @override
  void dispose() {
    _layer?.close();
    _motion.dispose();
    _curve.dispose();
    _scope.dispose();
    super.dispose();
  }

  /// Opens the drawer and puts the keyboard in its menu at once.
  void open() {
    if (isOpen || widget.drawer == null) return;
    final focus = FocusManager.instance.primaryFocus;
    if (focus != null && !_scope.hasFocus) _before = focus;
    _layer ??= BackLayers.open(onBack: close);
    if (DsMotion.reduced(context)) {
      _motion.value = 1;
    } else {
      unawaited(_motion.forward());
    }
    setState(() {});
    widget.onChanged?.call();
    // The focus does not wait for the motion: what is typed goes to the
    // menu from the first frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !isOpen) return;
      _scope.requestFocus();
      if (_scope.focusedChild == null) _scope.nextFocus();
    });
  }

  /// Closes the drawer; [navigates] means a section was chosen and another page
  /// is coming ([BackLayer.close]).
  void close({bool navigates = false}) {
    if (_motion.isDismissed && _layer == null) return;
    _layer?.close(navigates: navigates);
    _layer = null;
    final back = _before;
    _before = null;
    if (_scope.hasFocus) {
      if (back != null && back.context != null && back.canRequestFocus) {
        back.requestFocus();
      } else {
        _scope.unfocus();
      }
    }
    if (DsMotion.reduced(context) || _motion.isDismissed) {
      _motion.value = 0;
    } else {
      unawaited(_motion.reverse());
    }
    setState(() {});
    widget.onChanged?.call();
  }

  void _onStatus(AnimationStatus status) {
    if (!mounted) return;
    if (status.isCompleted || status.isDismissed) _linear = false;
    // Built only while it shows.
    if (status == AnimationStatus.dismissed) setState(() {});
  }

  void _dragStart(DragStartDetails _) {
    if (!isOpen) return;
    _motion.stop();
    // Keeps the panel where it is drawn now; it then follows the finger.
    _motion.value = _curve.value;
    setState(() => _dragging = _linear = true);
  }

  void _dragUpdate(DragUpdateDetails d) {
    if (!_dragging) return;
    _motion.value = (_motion.value + d.primaryDelta! / widget.width).clamp(
      0.0,
      1.0,
    );
  }

  /// The fling speed that closes the drawer regardless of its position (logical
  /// pixels per second; Flutter's `DrawerController` uses the same).
  static const double _fling = 365;

  void _dragEnd(DragEndDetails d) {
    if (!_dragging) return;
    setState(() => _dragging = false);
    final speed = d.primaryVelocity ?? 0;
    if (speed < -_fling || (speed <= _fling && _motion.value < 0.5)) {
      close();
    } else {
      unawaited(_motion.forward());
    }
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is KeyDownEvent &&
        event.logicalKey == LogicalKeyboardKey.escape) {
      close();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final drawer = widget.drawer;
    final shown = drawer != null && !_motion.isDismissed;
    final open = isOpen;
    final scheme = Theme.of(context).colorScheme;
    return Stack(
      children: [
        Positioned.fill(
          child: ExcludeSemantics(excluding: open, child: widget.child),
        ),
        if (shown) ...[
          // While the drawer slides away, the page under it takes taps again:
          // the motion never holds up the next action.
          Positioned.fill(
            child: IgnorePointer(
              ignoring: !open,
              child: GestureDetector(
                key: const Key('nav-drawer-scrim'),
                behavior: HitTestBehavior.opaque,
                onTap: close,
                // From where the finger went down: the panel follows it
                // exactly, without the slop of the start.
                dragStartBehavior: DragStartBehavior.down,
                onHorizontalDragStart: _dragStart,
                onHorizontalDragUpdate: _dragUpdate,
                onHorizontalDragEnd: _dragEnd,
                child: AnimatedBuilder(
                  animation: _motion,
                  builder: (context, _) => ColoredBox(
                    color: scheme.scrim.withValues(
                      alpha: DsOpacity.scrim * position,
                    ),
                  ),
                ),
              ),
            ),
          ),
          Positioned(
            top: 0,
            bottom: 0,
            left: 0,
            width: widget.width,
            child: AnimatedBuilder(
              animation: _motion,
              builder: (context, panel) => FractionalTranslation(
                translation: Offset(position - 1, 0),
                child: panel,
              ),
              child: GestureDetector(
                // From where the finger went down: the panel follows it
                // exactly, without the slop of the start.
                dragStartBehavior: DragStartBehavior.down,
                onHorizontalDragStart: _dragStart,
                onHorizontalDragUpdate: _dragUpdate,
                onHorizontalDragEnd: _dragEnd,
                child: IgnorePointer(
                  ignoring: !open,
                  child: ExcludeFocus(
                    excluding: !open,
                    child: FocusScope(
                      node: _scope,
                      onKeyEvent: _onKey,
                      child: Semantics(
                        scopesRoute: true,
                        explicitChildNodes: true,
                        child: Material(
                          key: const Key('nav-drawer'),
                          child: drawer,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }
}
