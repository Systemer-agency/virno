import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';
import '../appear/appear.dart';

/// The content of a page when it is first shown: it becomes visible in
/// [DsDuration.blockIn] ([DsMotion.enter]), all of it at once and in its place.
/// Nothing flies in; the only thing that moves on a page of virno is the check
/// mark (`CheckMark`).
///
/// The [child] is built, laid out, read by a screen reader and takes taps and
/// the keyboard from the first frame, so nothing waits for it. It happens once; a
/// rebuild, new data or a return to a page kept under another one shows the
/// content as it is. Content whose route is itself coming in (the page of an
/// object slides, a dialog scales up) does not fade a second time, and with
/// system animations off it is there at once. After the motion it keeps no layer
/// ([DsFade]).
class DsEnter extends StatefulWidget {
  const DsEnter({super.key, required this.child});

  final Widget child;

  @override
  State<DsEnter> createState() => DsEnterState();
}

class DsEnterState extends State<DsEnter> with SingleTickerProviderStateMixin {
  AnimationController? _controller;
  Animation<double> _curve = kAlwaysCompleteAnimation;

  /// How far the content has come in, 0…1.
  double get presence => _curve.value;

  /// Whether the content is coming in right now.
  bool get isMoving => _controller?.isAnimating ?? false;

  bool _decided = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Decided once, at the first build: later the content is simply there.
    if (_decided) return;
    _decided = true;
    if (DsMotion.reduced(context) || _routeComesIn(ModalRoute.of(context))) {
      return;
    }
    final controller = AnimationController(
      vsync: this,
      duration: DsDuration.blockIn,
    );
    _controller = controller;
    _curve = CurvedAnimation(parent: controller, curve: DsMotion.enter);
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
  Widget build(BuildContext context) =>
      DsFade(opacity: _curve, child: widget.child);
}
