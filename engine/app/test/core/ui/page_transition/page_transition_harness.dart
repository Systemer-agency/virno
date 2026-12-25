import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/page_transition/page_transition.dart';

import '../../../harness_core/core.dart';

/// A page during a route transition (`PageWipeTransitionsBuilder`): what the
/// eye sees of it while the page of an object opens or goes back, that is, how
/// much of it is uncovered, what it stands on and whether it covers another
/// page.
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

  /// How much of the page is uncovered, from its left edge: 0 is none of it, 1
  /// is all of it (a page at rest, a page of a section).
  double get shown {
    var shown = 1.0;
    for (final a in _ancestors) {
      if (a.widget case ClipRect(clipper: PageWipe(shown: final w))) shown *= w;
    }
    return shown;
  }

  /// The part of the page the eye sees now.
  Rect get shownRect =>
      Rect.fromLTWH(rect.left, rect.top, rect.width * shown, rect.height);

  /// Whether the uncovered part of this page covers [under]: at every probe
  /// point of it a touch reaches this page and not [under].
  bool covers(PageTransitionHarness under) {
    final b = _backdrop;
    if (b == null) return false;
    final top = b.renderObject!;
    final bottom = under.element.renderObject!;
    final overlap = shownRect.intersect(under.rect);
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
}
