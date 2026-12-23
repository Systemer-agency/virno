import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// How a dialog appears and disappears («Рух» and «Діалоги»).
enum DialogMotionKind {
  /// A window over the page (a desktop, a tablet, a short question on a phone):
  /// it appears, growing slightly from [DsMotion.dialogScale]
  /// ([DsDuration.dialogOpen], [DsMotion.enter]), and fades away, shrinking
  /// back to it ([DsDuration.dialogClose], [DsMotion.exitReverse]).
  pop(
    open: DsDuration.dialogOpen,
    close: DsDuration.dialogClose,
    curve: DsMotion.enter,
    reverseCurve: DsMotion.exitReverse,
  ),

  /// A phone page or a bottom sheet: it slides up from the bottom edge
  /// ([DsDuration.sheetOpen], [DsMotion.sheetCurve]) and back down
  /// ([DsDuration.sheetClose], [DsMotion.sheetReverseCurve]). It is opaque from
  /// the first frame: no fade over a whole page.
  sheet(
    open: DsDuration.sheetOpen,
    close: DsDuration.sheetClose,
    curve: DsMotion.sheetCurve,
    reverseCurve: DsMotion.sheetReverseCurve,
  );

  const DialogMotionKind({
    required this.open,
    required this.close,
    required this.curve,
    required this.reverseCurve,
  });

  /// How long the motion takes in and out.
  final Duration open;
  final Duration close;

  /// The curve on the way in, and the one for the reverse run on the way out.
  final Curve curve;
  final Curve reverseCurve;
}

/// Hands a dialog's route animation to its content. The route of the dialog
/// seam (`showAppDialog`) adds no transition, so the container of the content
/// ([DialogTransition] in `AppDialog`, `AppCard`, `AppSheet`) animates itself:
/// only it knows whether it is a window or a phone page. [open] and [close] are
/// how long the route runs forward and back: the seam takes them from the
/// window it opens in ([DialogMotionKind.sheet] on a phone,
/// [DialogMotionKind.pop] elsewhere), or zero when the system asks for no
/// animations.
class DialogMotionScope extends InheritedWidget {
  const DialogMotionScope({
    super.key,
    required Animation<double> this.animation,
    required this.open,
    required this.close,
    required super.child,
  });

  /// Below a [DialogTransition]: the motion is taken, a container nested in
  /// the content does not move again.
  const DialogMotionScope._taken({required super.child})
    : animation = null,
      open = Duration.zero,
      close = Duration.zero;

  /// The route animation (0 is closed, 1 is open); `null` if already taken.
  final Animation<double>? animation;
  final Duration open;
  final Duration close;

  static DialogMotionScope? _of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<DialogMotionScope>();

  @override
  bool updateShouldNotify(DialogMotionScope old) =>
      old.animation != animation || old.open != open || old.close != close;
}

/// Animates the container of a dialog in and out on the animation of its route
/// ([DialogMotionScope]): [DialogMotionKind.pop] for a window,
/// [DialogMotionKind.sheet] for a phone page and a bottom sheet.
///
/// The route of a phone page runs longer than the motion of a window on it (a
/// short question stays a window). The motion takes the first part of the route
/// going forward and the last part going back, so each kind keeps its own
/// duration however long the route runs.
///
/// The motion never blocks the keyboard: the route takes the focus immediately
/// and the content is built, laid out and hit-tested from the first frame, so
/// typing while the dialog comes in lands in its field. Outside a route of the
/// seam (a test that pumps the container on a page, a route whose content moves
/// itself) it shows [child] as it is.
///
/// The widget tree is the same for both kinds (a fade, a scale and a slide, the
/// unused ones at rest), so the content keeps its state when rotating a phone
/// switches a dialog between a window and a page.
class DialogTransition extends StatefulWidget {
  const DialogTransition({
    super.key,
    required this.kind,
    required this.child,
    this.origin = Alignment.center,
  });

  final DialogMotionKind kind;
  final Widget child;

  /// Where in the area of the route the window grows from: its middle
  /// (`AppCard` of the cascade, a frame under the top edge).
  final Alignment origin;

  @override
  State<DialogTransition> createState() => _DialogTransitionState();
}

class _DialogTransitionState extends State<DialogTransition> {
  CurvedAnimation? _curved;
  Animation<double>? _parent;
  DialogMotionKind? _kind;
  (Duration, Duration)? _route;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(DialogTransition old) {
    super.didUpdateWidget(old);
    _sync();
  }

  @override
  void dispose() {
    _curved?.dispose();
    super.dispose();
  }

  /// The fraction of the route duration [routeTime] that a motion lasting [own]
  /// takes.
  static double _share(Duration own, Duration routeTime) {
    if (routeTime <= Duration.zero || own >= routeTime) return 1;
    return own.inMicroseconds / routeTime.inMicroseconds;
  }

  void _sync() {
    final scope = DialogMotionScope._of(context);
    final parent = scope?.animation;
    final kind = widget.kind;
    final route = (scope?.open ?? Duration.zero, scope?.close ?? Duration.zero);
    if (parent == _parent && kind == _kind && route == _route) return;
    _curved?.dispose();
    _curved = null;
    _parent = parent;
    _kind = kind;
    _route = route;
    if (parent == null) return;
    final open = _share(kind.open, route.$1);
    final close = _share(kind.close, route.$2);
    _curved = CurvedAnimation(
      parent: parent,
      curve: Interval(0, open, curve: kind.curve),
      // A reverse run reads the curve from 1 to 0, so the exit motion takes the
      // first part of the time on the way back: the end of the value range.
      reverseCurve: Interval(1 - close, 1, curve: kind.reverseCurve),
    );
  }

  @override
  Widget build(BuildContext context) {
    final curved = _curved;
    final child = DialogMotionScope._taken(child: widget.child);
    final Animation<double> shown = curved ?? kAlwaysCompleteAnimation;
    final pop = widget.kind == DialogMotionKind.pop;
    return FadeTransition(
      opacity: pop ? shown : kAlwaysCompleteAnimation,
      child: ScaleTransition(
        alignment: widget.origin,
        scale: pop
            ? shown.drive(Tween(begin: DsMotion.dialogScale, end: 1.0))
            : kAlwaysCompleteAnimation,
        child: SlideTransition(
          position: pop
              ? const AlwaysStoppedAnimation(Offset.zero)
              : shown.drive(Tween(begin: const Offset(0, 1), end: Offset.zero)),
          child: child,
        ),
      ),
    );
  }
}
