import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// How the card of a row appears, leaves, expands and folds (the cards layout
/// of a grid), so the user sees what happened instead of having to guess.
///
/// * [appear]: the card was just added (Ins, F9, «+ Рядок»), so it grows from
///   nothing in place and becomes visible ([DsDuration.itemIn],
///   [DsMotion.enter]); then [onShown] is called.
/// * [leave]: the card of a removed row fades and folds away
///   ([DsDuration.itemOut], [DsMotion.exit]); then [onGone] is called and the
///   grid drops it.
/// * a change in the height of [child] (the card expands into the form of its
///   row or folds back) is animated ([DsDuration.expand],
///   [DsDuration.collapse], [DsMotion.standard]); the content changes
///   immediately, so a key typed into the expanding card reaches its field.
///
/// Every duration goes through [DsMotion.of]: with system animations off,
/// everything is in place immediately. Only the card moves, and it never delays
/// a key: the grid acts on its rows immediately and the motion follows.
class RowCardMotion extends StatefulWidget {
  const RowCardMotion({
    super.key,
    required this.child,
    this.appear = false,
    this.leave = false,
    this.onShown,
    this.onGone,
  });

  /// How long the card of a removed row takes to fold away; the grid opens the
  /// next card after that.
  static Duration leaveTime(BuildContext context) =>
      DsMotion.of(context, DsDuration.itemOut);

  /// How long a new card takes to grow in: the grid opens it after that.
  static Duration arriveTime(BuildContext context) =>
      DsMotion.of(context, DsDuration.itemIn);

  /// How long a card takes to unfold.
  static Duration unfoldTime(BuildContext context) =>
      DsMotion.of(context, DsDuration.expand);

  /// The duration and curve of the scroll to a card that appeared or opened.
  static Duration scrollTime(BuildContext context) =>
      DsMotion.of(context, DsDuration.scroll);
  static const Curve scrollCurve = DsMotion.standard;

  final Widget child;
  final bool appear;
  final bool leave;
  final VoidCallback? onShown;
  final VoidCallback? onGone;

  @override
  State<RowCardMotion> createState() => RowCardMotionState();
}

class RowCardMotionState extends State<RowCardMotion>
    with SingleTickerProviderStateMixin {
  late final AnimationController _presence = AnimationController(
    vsync: this,
    value: widget.appear ? 0 : 1,
  );

  /// Whether the card is currently appearing or leaving.
  bool get isMoving => _presence.isAnimating;

  /// How much of the card is shown: from 0 (none) to 1 (all of it).
  double get presence => _presence.value;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (widget.appear && _presence.value == 0 && !_presence.isAnimating) {
      _run(forward: true);
    } else if (widget.leave && !_presence.isAnimating) {
      _run(forward: false);
    }
  }

  @override
  void didUpdateWidget(RowCardMotion oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.leave && !oldWidget.leave) _run(forward: false);
  }

  void _run({required bool forward}) {
    final duration = DsMotion.of(
      context,
      forward ? DsDuration.itemIn : DsDuration.itemOut,
    );
    final done = forward ? widget.onShown : widget.onGone;
    if (duration == Duration.zero) {
      _presence.value = forward ? 1 : 0;
      if (done != null) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) done();
        });
      }
      return;
    }
    final run = forward
        ? _presence.animateTo(1, duration: duration, curve: DsMotion.enter)
        : _presence.animateTo(0, duration: duration, curve: DsMotion.exit);
    run.whenCompleteOrCancel(() {
      if (mounted && done != null) done();
    });
  }

  @override
  void dispose() {
    _presence.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final unfold = DsMotion.of(context, DsDuration.expand);
    // With system animations off the card takes its height immediately, because
    // an `AnimatedSize` with zero duration re-dirties itself in its own layout.
    final Widget sized = unfold == Duration.zero
        ? widget.child
        : AnimatedSize(
            duration: unfold,
            reverseDuration: DsMotion.of(context, DsDuration.collapse),
            curve: DsMotion.standard,
            alignment: Alignment.topCenter,
            child: widget.child,
          );
    return SizeTransition(
      sizeFactor: _presence,
      alignment: Alignment.topCenter,
      child: FadeTransition(opacity: _presence, child: sized),
    );
  }
}
