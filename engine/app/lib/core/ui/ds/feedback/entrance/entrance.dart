import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';
import '../appear/appear.dart' show DsFade;

/// A block of a page coming in with the page: it rises a few pixels
/// ([DsMotion.entranceRise]) and becomes visible, once, when it is first built.
/// The blocks of one page come one after another ([order]: 0, 1, 2 …), so the
/// eye goes over the page from its first block to its last.
///
/// Only a page that is a set of independent blocks uses it (the dashboard, the
/// workplace of a section, the login): a form and a table are there immediately.
/// The motion delays nothing: a block takes clicks, the keyboard and the reader
/// from its first frame, and only its drawing moves. With system animations off
/// it is in place immediately.
class DsEntrance extends StatefulWidget {
  const DsEntrance({super.key, this.order = 0, required this.child});

  /// The place of the block among those that come in together; from
  /// [lastOrder] on they come together.
  final int order;
  final Widget child;

  /// The blocks after this one do not wait longer, so a long page is never kept
  /// back by its number of blocks.
  static const int lastOrder = 7;

  @override
  State<DsEntrance> createState() => DsEntranceState();
}

class DsEntranceState extends State<DsEntrance>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller = AnimationController(vsync: this);
  late Animation<double> _curve = _controller;
  bool _started = false;

  /// Whether the block is still on its way.
  bool get isMoving => _controller.isAnimating;

  /// How far the block has come, 0…1.
  double get progress => _curve.value;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    if (DsMotion.reduced(context)) {
      _controller.value = 1;
      return;
    }
    // The wait of the block is a part of the one animation, not a timer: a page
    // that is closed at once leaves nothing behind.
    final wait =
        DsDuration.entranceStep * widget.order.clamp(0, DsEntrance.lastOrder);
    final whole = wait + DsDuration.entrance;
    _controller.duration = whole;
    _curve = CurvedAnimation(
      parent: _controller,
      curve: Interval(
        wait.inMicroseconds / whole.inMicroseconds,
        1,
        curve: DsMotion.enter,
      ),
    );
    _controller.forward();
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _curve,
    builder: (context, child) => Transform.translate(
      offset: Offset(0, DsMotion.entranceRise * (1 - _curve.value)),
      // The block is where it belongs for the mouse from the first frame.
      transformHitTests: false,
      child: child,
    ),
    child: DsFade(opacity: _curve, child: widget.child),
  );
}

/// The [children] of a page, each in its [DsEntrance], in their order from
/// [from].
List<Widget> dsEntrances(List<Widget> children, {int from = 0}) => [
  for (final (i, child) in children.indexed)
    DsEntrance(key: child.key, order: from + i, child: child),
];
