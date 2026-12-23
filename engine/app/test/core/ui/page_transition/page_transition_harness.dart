import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/page_transition/page_transition.dart';

import '../../../harness_core/core.dart';

/// A page during a route transition (`PageSlideTransitionsBuilder`): what the
/// eye sees of it while the page of an object slides in or back, that is, where
/// it is, what it stands on, what lies over it and whether another page covers
/// it.
///
/// Its root is the page itself: a screen harness ([PageTransitionHarness.of])
/// or a widget of a test page ([kind] by key). The reads stop at the
/// navigator's overlay: what lies above it is the shell, not the page.
class PageTransitionHarness extends Harness {
  PageTransitionHarness(super.tester, super.root, super.description);

  /// A harness for the page of [page], with the same root.
  PageTransitionHarness.of(Harness page)
    : this(page.tester, page.root, page.description);

  /// Any widget as a page (a test page found by its key).
  static const kind = HarnessKind<PageTransitionHarness>(
    'сторінка',
    _any,
    PageTransitionHarness.new,
  );

  static bool _any(Widget _) => true;

  /// Whether the page is drawn: not under an opaque page that has come in
  /// (the navigator keeps such a page offstage).
  bool get onStage => exists;

  /// The ancestors of the page up to the overlay of its navigator, nearest
  /// first.
  List<Element> get _ancestors {
    final up = <Element>[];
    element.visitAncestorElements((a) {
      if (a.widget is Overlay) return false;
      up.add(a);
      return true;
    });
    return up;
  }

  /// The opacity the page is drawn with: the product of every `Opacity` and
  /// `FadeTransition` above it; 1 means fully opaque.
  double get opacity {
    var o = 1.0;
    for (final a in _ancestors) {
      switch (a.widget) {
        case final Opacity w:
          o *= w.opacity;
        case final FadeTransition w:
          o *= w.opacity.value;
        case final SliverOpacity w:
          o *= w.opacity;
      }
    }
    return o;
  }

  /// The fill behind the page: the nearest `Material` or `ColoredBox` with a
  /// colour above it, or `null` if the page has no fill behind it.
  Element? get _backdrop => _ancestors
      .where(
        (a) => switch (a.widget) {
          Material(:final color?) => color.a > 0,
          ColoredBox() => true,
          _ => false,
        },
      )
      .firstOrNull;

  /// The colour of the fill under the page, or `null` if there is none (the
  /// page is see-through).
  Color? get backdrop => switch (_backdrop?.widget) {
    final Material m => m.color,
    final ColoredBox b => b.color,
    _ => null,
  };

  /// Where the fill under the page is on the screen (moved with it).
  Rect get backdropRect {
    final b = _backdrop;
    if (b == null) return Rect.zero;
    return _onScreen(b.renderObject! as RenderBox);
  }

  /// How dark the scrim over the page is: the opacity of every
  /// `PageScrimPainter` painted in front of it; 0 means no scrim.
  double get shade {
    var s = 0.0;
    for (final a in _ancestors) {
      if (a.widget case CustomPaint(
        foregroundPainter: PageScrimPainter(:final color?),
      )) {
        s = 1 - (1 - s) * (1 - color.a);
      }
    }
    return s;
  }

  /// Whether this page covers [under] on screen: at every probe point where
  /// this page's fill and [under] overlap, a touch reaches this page and not
  /// [under], so this page is on top there.
  bool covers(PageTransitionHarness under) {
    final b = _backdrop;
    if (b == null) return false;
    final top = b.renderObject!;
    final bottom = under.element.renderObject!;
    final overlap = backdropRect.intersect(under.rect);
    if (overlap.isEmpty) return true;
    final probe = overlap.deflate(1);
    for (var i = 0; i <= 4; i++) {
      for (var j = 0; j <= 2; j++) {
        final at = Offset(
          probe.left + probe.width * i / 4,
          probe.top + probe.height * j / 2,
        );
        final hit = tester.hitTestOnBinding(at);
        final targets = {for (final e in hit.path) e.target};
        if (!targets.contains(top) || targets.contains(bottom)) return false;
      }
    }
    return true;
  }

  /// How long the page's route takes to come in and to go back.
  (Duration, Duration) get durations {
    final route = ModalRoute.of(element)! as TransitionRoute<Object?>;
    return (route.transitionDuration, route.reverseTransitionDuration);
  }

  static Rect _onScreen(RenderBox box) => MatrixUtils.transformRect(
    box.getTransformTo(null),
    Offset.zero & box.size,
  );
}
