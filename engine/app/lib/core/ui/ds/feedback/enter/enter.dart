import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';
import '../appear/appear.dart';

/// A block of a page that comes in when it is first shown: it becomes visible
/// and rises by [DsMotion.blockRise] ([DsDuration.blockIn], [DsMotion.enter]),
/// so a page opens as one light movement instead of a cut. The blocks of a page
/// start one after another by their [index] ([DsDuration.blockStep]), top to
/// bottom.
///
/// It is motion only: the [child] is built, laid out, read by a screen reader
/// and takes taps and the keyboard from the first frame, so nothing waits for
/// it. It moves once; a rebuild, new data or a return to a page kept under
/// another one shows the block in its place. A block whose route is itself
/// coming in (the page of an object slides, a dialog scales up) does not move
/// a second time, and with system animations off nothing moves. After the
/// motion it keeps no layer ([DsFade]).
class DsEnter extends StatefulWidget {
  const DsEnter({super.key, this.index = 0, required this.child});

  /// The place of the block on the page, from 0: the later, the later it
  /// starts (at most [DsMotion.blockSteps] steps).
  final int index;

  final Widget child;

  @override
  State<DsEnter> createState() => DsEnterState();
}

class DsEnterState extends State<DsEnter> with SingleTickerProviderStateMixin {
  AnimationController? _controller;
  Animation<double> _curve = kAlwaysCompleteAnimation;

  /// How far the block has come in, 0…1.
  double get presence => _curve.value;

  /// Whether the block is coming in right now.
  bool get isMoving => _controller?.isAnimating ?? false;

  bool _decided = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Decided once, at the first build: later the block is simply there.
    if (_decided) return;
    _decided = true;
    if (DsMotion.reduced(context) || _routeComesIn(ModalRoute.of(context))) {
      return;
    }
    final delay =
        DsDuration.blockStep * widget.index.clamp(0, DsMotion.blockSteps);
    final total = delay + DsDuration.blockIn;
    final controller = AnimationController(vsync: this, duration: total);
    _controller = controller;
    _curve = CurvedAnimation(
      parent: controller,
      curve: Interval(
        delay.inMicroseconds / total.inMicroseconds,
        1,
        curve: DsMotion.enter,
      ),
    );
    controller.forward();
  }

  /// Whether [route] is itself in motion. In the first frame of a push the
  /// navigator keeps it offstage with its animation at the end (it measures the
  /// heroes), which counts as coming in too.
  static bool _routeComesIn(ModalRoute<Object?>? route) =>
      route != null &&
      (route.offstage || !(route.animation?.isCompleted ?? true));

  @override
  void dispose() {
    _controller?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _curve,
    builder: (context, child) => Transform.translate(
      offset: Offset(0, DsMotion.blockRise * (1 - _curve.value)),
      child: child,
    ),
    child: DsFade(opacity: _curve, child: widget.child),
  );
}
