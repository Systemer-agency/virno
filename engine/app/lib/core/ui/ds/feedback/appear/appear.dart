import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// A banner, strip or note that appears and disappears in place: it grows from
/// nothing and becomes visible ([DsDuration.bannerIn], [DsMotion.enter]), and
/// when [child] becomes `null` it fades and folds away ([DsDuration.bannerOut],
/// [DsMotion.exitReverse]), so the content below moves smoothly and the form
/// does not jerk («Стани, банери, статуси», «Поява банера»).
///
/// A [child] present at the first build is shown without animation, unless
/// [animateFirst] is set: a page opens with its banners in place, and a banner
/// that appears later animates in. While it goes away, the old child takes no
/// taps, holds no focus and is not read by a screen reader. With system
/// animations off it appears and disappears immediately. [onGone] is called
/// when a child that went away is no longer drawn.
class DsAppear extends StatefulWidget {
  const DsAppear({
    super.key,
    required this.child,
    this.animateFirst = false,
    this.onGone,
  });

  /// What is shown; `null` for nothing (after the exit motion).
  final Widget? child;

  /// Whether a [child] present at the first build animates in.
  final bool animateFirst;
  final VoidCallback? onGone;

  @override
  State<DsAppear> createState() => DsAppearState();
}

class DsAppearState extends State<DsAppear>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller = AnimationController(
    vsync: this,
    duration: DsDuration.bannerIn,
    reverseDuration: DsDuration.bannerOut,
    value: widget.child != null && !widget.animateFirst ? 1 : 0,
  )..addStatusListener(_onStatus);

  late final Animation<double> _curve = CurvedAnimation(
    parent: _controller,
    curve: DsMotion.enter,
    reverseCurve: DsMotion.exitReverse,
  );

  /// The child being drawn: the last one given, even while it disappears.
  Widget? _shown;

  /// How far the child has appeared, 0…1: at 0 it is not drawn, at 1 it is
  /// fully there.
  double get presence => _controller.value;

  /// Whether the child is appearing or disappearing right now.
  bool get isMoving => _controller.isAnimating;

  bool get _leaving =>
      _controller.status == AnimationStatus.reverse ||
      _controller.status == AnimationStatus.dismissed;

  @override
  void initState() {
    super.initState();
    _shown = widget.child;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _controller
      ..duration = DsMotion.of(context, DsDuration.bannerIn)
      ..reverseDuration = DsMotion.of(context, DsDuration.bannerOut);
    if (_shown != null && widget.animateFirst && _controller.isDismissed) {
      _forward();
    }
  }

  @override
  void didUpdateWidget(DsAppear oldWidget) {
    super.didUpdateWidget(oldWidget);
    final child = widget.child;
    if (child != null) {
      _shown = child;
      if (_controller.status != AnimationStatus.completed &&
          _controller.status != AnimationStatus.forward) {
        _forward();
      }
    } else if (oldWidget.child != null) {
      if (_controller.reverseDuration == Duration.zero) {
        // No motion: it disappears immediately. (A controller created at 1
        // reports no «dismissed» on a jump to 0: its last reported status is
        // still the initial «dismissed».)
        _controller.value = 0;
        _shown = null;
        widget.onGone?.call();
      } else {
        _controller.reverse();
      }
    }
  }

  void _forward() {
    if (DsMotion.reduced(context)) {
      _controller.value = 1;
    } else {
      _controller.forward();
    }
  }

  void _onStatus(AnimationStatus status) {
    if (!mounted) return;
    if (status == AnimationStatus.dismissed && widget.child == null) {
      setState(() => _shown = null);
      widget.onGone?.call();
      return;
    }
    // The taps, the focus and the semantics follow the direction.
    setState(() {});
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final leaving = _leaving;
    return SizeTransition(
      sizeFactor: _curve,
      alignment: Alignment.topCenter,
      child: DsFade(
        opacity: _curve,
        child: IgnorePointer(
          ignoring: leaving,
          // While it comes in, Tab passes it by: the strip is cut then, and its
          // buttons would lie over the first field under it.
          child: Focus(
            canRequestFocus: false,
            skipTraversal: true,
            includeSemantics: false,
            descendantsAreFocusable: !leaving,
            descendantsAreTraversable: !isMoving,
            child: ExcludeSemantics(
              excluding: leaving,
              child: _shown ?? const SizedBox.shrink(),
            ),
          ),
        ),
      ),
    );
  }
}

/// The strips above a form or a page, top to bottom (the notes above a document
/// header, the strips above a catalog card). Each strip that appears after the
/// first build animates in, and each one removed from [children] animates out
/// in place ([DsAppear]), so the form below moves smoothly instead of jumping.
///
/// A strip is identified by its key; strips without a key, by their type and
/// their order among the strips of that type. Strips present at the first build
/// are shown without animation.
class DsBannerStack extends StatefulWidget {
  const DsBannerStack({super.key, required this.children});

  final List<Widget> children;

  @override
  State<DsBannerStack> createState() => DsBannerStackState();
}

class _Strip {
  _Strip(this.key, Widget child, {required this.isNew}) : _child = child;

  final Object key;
  Widget? _child;

  /// The strip; `null` once it is no longer in [DsBannerStack.children].
  Widget? get child => _child;
  set child(Widget? value) {
    _child = value;
    if (value != null) gone = false;
  }

  /// Appeared after the first build, so it animates in.
  final bool isNew;

  /// It has disappeared and is no longer drawn; it is forgotten at the next
  /// build.
  bool gone = false;
}

class DsBannerStackState extends State<DsBannerStack> {
  late List<_Strip> _strips = [
    for (final (key, child) in _keyed(widget.children))
      _Strip(key, child, isNew: false),
  ];

  /// The keys of the strips drawn now, including those that are disappearing.
  List<Object> get keys => [
    for (final s in _strips)
      if (!s.gone) s.key,
  ];

  /// [children] with the key each is known by.
  static List<(Object, Widget)> _keyed(List<Widget> children) {
    final turns = <Type, int>{};
    return [
      for (final c in children)
        (
          c.key ??
              (
                c.runtimeType,
                turns.update(c.runtimeType, (n) => n + 1, ifAbsent: () => 0),
              ),
          c,
        ),
    ];
  }

  @override
  void didUpdateWidget(DsBannerStack oldWidget) {
    super.didUpdateWidget(oldWidget);
    final next = _keyed(widget.children);
    final byKey = {for (final (k, c) in next) k: c};
    final known = {for (final s in _strips) s.key};
    final placed = <Object>{};
    final merged = <_Strip>[];
    var i = 0;
    // The new order, with the strips that went away kept where they stood.
    for (final s in _strips) {
      if (!byKey.containsKey(s.key)) {
        merged.add(s..child = null);
        continue;
      }
      if (placed.contains(s.key)) continue;
      while (i < next.length) {
        final (k, c) = next[i++];
        if (placed.contains(k)) continue;
        placed.add(k);
        merged.add(
          k == s.key ? (s..child = c) : _Strip(k, c, isNew: !known.contains(k)),
        );
        if (k == s.key) break;
      }
    }
    for (; i < next.length; i++) {
      final (k, c) = next[i];
      if (placed.add(k)) merged.add(_Strip(k, c, isNew: !known.contains(k)));
    }
    _strips = merged;
  }

  /// A strip that has disappeared is no longer drawn and is forgotten at the
  /// next build: after this frame if it disappeared while this stack was
  /// building (with animations off).
  void _gone(_Strip strip) {
    if (strip.child != null) return;
    strip.gone = true;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) setState(() {});
      });
    } else if (mounted) {
      setState(() {});
    }
  }

  @override
  Widget build(BuildContext context) {
    _strips.removeWhere((s) => s.gone);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final s in _strips)
          DsAppear(
            key: ValueKey<Object>(s.key),
            animateFirst: s.isNew,
            onGone: () => _gone(s),
            child: s.child,
          ),
      ],
    );
  }
}

/// [child] at the opacity of [opacity], for something that fades in or out
/// (`DsAppear`). Unlike `FadeTransition` it keeps no separate layer once fully
/// visible: a layer would stay around a banner for good after it appeared, and
/// the pixels inside a layer are snapped differently (the golden images of the
/// themes would shift by a pixel). While the opacity is between 0 and 1 the
/// child is drawn through an opacity layer; at 0 it is not drawn at all.
class DsFade extends SingleChildRenderObjectWidget {
  const DsFade({super.key, required this.opacity, super.child});

  final Animation<double> opacity;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      RenderDsFade(opacity);

  @override
  void updateRenderObject(BuildContext context, RenderDsFade renderObject) {
    renderObject.opacity = opacity;
  }
}

/// The render object of [DsFade].
class RenderDsFade extends RenderProxyBox {
  RenderDsFade(this._opacity);

  Animation<double> _opacity;
  bool _composited = false;

  /// The current opacity, 0…1.
  double get value => _opacity.value;

  set opacity(Animation<double> value) {
    if (identical(value, _opacity)) return;
    if (attached) _opacity.removeListener(_changed);
    _opacity = value;
    if (attached) _opacity.addListener(_changed);
    _changed();
  }

  int get _alpha => Color.getAlphaFromOpacity(_opacity.value.clamp(0, 1));

  void _changed() {
    final composited = _alpha > 0 && _alpha < 255;
    if (composited != _composited) {
      _composited = composited;
      markNeedsCompositingBitsUpdate();
    }
    markNeedsPaint();
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _opacity.addListener(_changed);
    _composited = _alpha > 0 && _alpha < 255;
  }

  @override
  void detach() {
    _opacity.removeListener(_changed);
    super.detach();
  }

  @override
  bool get alwaysNeedsCompositing => child != null && _composited;

  @override
  void paint(PaintingContext context, Offset offset) {
    final alpha = _alpha;
    if (child == null || alpha == 0) {
      layer = null;
      return;
    }
    if (alpha == 255) {
      layer = null;
      super.paint(context, offset);
      return;
    }
    layer = context.pushOpacity(
      offset,
      alpha,
      super.paint,
      oldLayer: layer as OpacityLayer?,
    );
  }
}
