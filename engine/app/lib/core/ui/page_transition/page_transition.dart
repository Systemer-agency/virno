import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

import '../ds/tokens/ds_tokens.dart';

/// The app's only page transition, used on every platform («Рух» and «Сторінки
/// й вкладки» → «Перехід сторінок»).
///
/// An object page (a document, a catalog card: a route with `builder:`, so a
/// `MaterialPage`) comes in over the page that opened it. It is opaque from the
/// first frame and slides in from the right ([DsDuration.pageOpen],
/// [DsMotion.pageCurve]: smooth, not fast) with a shadow along its left edge.
/// The page under it moves a quarter of its width to the left and darkens under
/// a scrim; it never shows through the new one. Going back mirrors this
/// ([DsDuration.pageClose], [DsMotion.pageReverseCurve]). Only offsets move:
/// nothing over a page's content is see-through.
///
/// The page under may be any route. An object page slides by its own secondary
/// animation, and so does a menu section page ([MenuPage]: it comes without a
/// transition and moves only under a page above). Any other kind of page gets
/// the same motion through [delegatedTransition].
///
/// With system animations off ([DsMotion.reduced]), a page appears and
/// disappears instantly.
class PageSlideTransitionsBuilder extends PageTransitionsBuilder {
  const PageSlideTransitionsBuilder();

  /// The theme's page transitions: this builder on every platform
  /// (`AppTheme.build`).
  static const theme = PageTransitionsTheme(
    builders: {
      TargetPlatform.android: PageSlideTransitionsBuilder(),
      TargetPlatform.fuchsia: PageSlideTransitionsBuilder(),
      TargetPlatform.iOS: PageSlideTransitionsBuilder(),
      TargetPlatform.linux: PageSlideTransitionsBuilder(),
      TargetPlatform.macOS: PageSlideTransitionsBuilder(),
      TargetPlatform.windows: PageSlideTransitionsBuilder(),
    },
  );

  @override
  Duration get transitionDuration => DsDuration.pageOpen;

  @override
  Duration get reverseTransitionDuration => DsDuration.pageClose;

  @override
  DelegatedTransitionBuilder? get delegatedTransition => _under;

  /// Moves a page of another kind under an incoming one: it is already in place
  /// ([kAlwaysCompleteAnimation]) and moves only with the page above
  /// ([secondaryAnimation]). It stays on the shell as at rest: a separate fill
  /// just for the transition would move the ink of its tiles off the shell's
  /// material midway.
  static Widget? _under(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    bool allowSnapshotting,
    Widget? child,
  ) => _PageSlide(
    animation: kAlwaysCompleteAnimation,
    secondaryAnimation: secondaryAnimation,
    backdrop: false,
    child: child ?? const SizedBox.shrink(),
  );

  @override
  Widget buildTransitions<T>(
    PageRoute<T> route,
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) => _PageSlide(
    animation: animation,
    secondaryAnimation: secondaryAnimation,
    child: child,
  );
}

/// The page of a menu section (`pageBuilder:` of its route: a journal, a
/// catalog list, a report, the shell itself). It appears instantly, without a
/// transition, and moves under an object page that comes in over it, as
/// described in [PageSlideTransitionsBuilder].
///
/// go_router's `NoTransitionPage` does not work here. Under an incoming page it
/// gets its motion from that page
/// ([PageSlideTransitionsBuilder.delegatedTransition]), and Flutter wraps the
/// transitions of the page under in it only while the page above moves
/// (`ModalRoute._buildFlexibleTransitions`). So the tree of the page under
/// changes at the start and end of every transition: its global key moves the
/// page to a new place in the tree, and every widget in it that reads an
/// inherited widget (the theme, the screen size) is rebuilt. The first frame of
/// opening a document over a journal of documents then took 45–60 ms, against a
/// frame of 16. Here the page under has the same tree at rest and in motion:
/// only its offset and scrim change. `test/architecture/menu_page_test.dart`
/// keeps `NoTransitionPage` out of `lib/`.
class MenuPage<T> extends Page<T> {
  const MenuPage({
    required this.child,
    super.key,
    super.name,
    super.arguments,
    super.restorationId,
  });

  final Widget child;

  @override
  Route<T> createRoute(BuildContext context) => _SectionRoute<T>(this);
}

class _SectionRoute<T> extends PageRoute<T> {
  _SectionRoute(MenuPage<T> page) : super(settings: page);

  MenuPage<T> get _page => settings as MenuPage<T>;

  @override
  Color? get barrierColor => null;

  @override
  String? get barrierLabel => null;

  @override
  bool get maintainState => true;

  @override
  Duration get transitionDuration => Duration.zero;

  @override
  Duration get reverseTransitionDuration => Duration.zero;

  /// Set when the router gives the page a new configuration while another page
  /// covers it ([changedExternalState]); the page is built with it once it is
  /// on top again.
  bool _stale = false;

  /// The route above is a page of an object (not a dialog, a menu or a
  /// dialog on the whole screen): this page is out of sight under it.
  bool _underPage = false;

  @override
  void didChangeNext(Route<dynamic>? nextRoute) {
    super.didChangeNext(nextRoute);
    _underPage =
        nextRoute is PageRoute<dynamic> &&
        nextRoute.opaque &&
        !nextRoute.fullscreenDialog;
    // The page above went away without a pop (an address without it).
    if (!_underPage) _applyStale();
  }

  /// Builds the page with the newest widget the router gave it while a
  /// page lay over it.
  void _applyStale() {
    if (!_stale) return;
    _stale = false;
    super.changedExternalState();
  }

  /// Every address change (pushing a document over a journal included) gives
  /// every page of the navigator a new configuration, a new widget of the same
  /// screen, and Flutter rebuilds each page with it. A covered page is not
  /// visible, and the address that pushed the page above does not change this
  /// page's part. So it is rebuilt when it is on top again ([didPopNext]), not
  /// in the first frame in which the page above moves (rebuilding a journal of
  /// documents took ~15 ms of that frame). What the page shows from the server
  /// or the providers still updates under the page above: only the widget the
  /// route builds the page from waits. Under a dialog or a menu nothing waits:
  /// the shell under a dialog keeps showing where the program navigates.
  @override
  void changedExternalState() {
    if (_underPage && !isCurrent && isActive) {
      _stale = true;
      return;
    }
    _stale = false;
    super.changedExternalState();
  }

  /// When the page above goes back, this one is built with its newest widget in
  /// the first frame of that motion, while still covered (it counts as on top
  /// only once the page above is gone).
  @override
  void didPopNext(Route<dynamic> nextRoute) {
    super.didPopNext(nextRoute);
    _applyStale();
  }

  /// This route draws its own motion under a page above ([buildTransitions])
  /// and never takes what that page delegates, so its tree does not change when
  /// a page comes in or goes.
  @override
  DelegatedTransitionBuilder? get receivedTransition => null;

  @override
  set receivedTransition(DelegatedTransitionBuilder? _) {}

  @override
  Widget buildPage(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
  ) => Semantics(
    scopesRoute: true,
    explicitChildNodes: true,
    child: _page.child,
  );

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) => _PageSlide(
    animation: kAlwaysCompleteAnimation,
    secondaryAnimation: secondaryAnimation,
    backdrop: false,
    child: child,
  );
}

/// A page in motion: [animation] brings it in from the right, and
/// [secondaryAnimation] (a page coming in above) moves it left and darkens it.
/// The tree is the same at rest and in motion, so the page's state survives the
/// start and end of a transition.
class _PageSlide extends StatefulWidget {
  const _PageSlide({
    required this.animation,
    required this.secondaryAnimation,
    required this.child,
    this.backdrop = true,
  });

  final Animation<double> animation;
  final Animation<double> secondaryAnimation;
  final Widget child;

  /// Whether the page has its own material in the page colour: an object page
  /// does, at rest too.
  final bool backdrop;

  @override
  State<_PageSlide> createState() => _PageSlideState();
}

class _PageSlideState extends State<_PageSlide> {
  late CurvedAnimation _enter;
  late CurvedAnimation _under;

  static CurvedAnimation _curved(Animation<double> parent) => CurvedAnimation(
    parent: parent,
    curve: DsMotion.pageCurve,
    reverseCurve: DsMotion.pageReverseCurve,
  );

  @override
  void initState() {
    super.initState();
    _enter = _curved(widget.animation);
    _under = _curved(widget.secondaryAnimation);
  }

  @override
  void didUpdateWidget(_PageSlide old) {
    super.didUpdateWidget(old);
    if (old.animation != widget.animation) {
      _enter.dispose();
      _enter = _curved(widget.animation);
    }
    if (old.secondaryAnimation != widget.secondaryAnimation) {
      _under.dispose();
      _under = _curved(widget.secondaryAnimation);
    }
  }

  @override
  void dispose() {
    _enter.dispose();
    _under.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final still = DsMotion.reduced(context);
    final theme = Theme.of(context);
    final scrim = theme.colorScheme.scrim;
    return AnimatedBuilder(
      animation: Listenable.merge([_enter, _under]),
      // An object page has the page colour behind it from the first frame,
      // since the screens themselves are transparent over the shell. It is a
      // material rather than a plain fill because the ink and hover of its
      // tiles are painted on it (a fill would hide them).
      child: widget.backdrop
          ? Material(color: theme.scaffoldBackgroundColor, child: widget.child)
          : widget.child,
      builder: (context, page) {
        // Without animations: in place, or gone once it goes back.
        final enter = still
            ? switch (widget.animation.status) {
                AnimationStatus.reverse || AnimationStatus.dismissed => 0.0,
                _ => 1.0,
              }
            : _enter.value;
        final under = still ? 0.0 : _under.value;
        final moving = enter < 1 || under > 0;
        return ClipRect(
          // While moving, nothing leaves the page area (the side menu stays
          // clean); at rest there is no clip, so it costs no layer.
          clipBehavior: moving ? Clip.hardEdge : Clip.none,
          child: _PageOffset(
            translation: Offset(1 - enter - DsMotion.pageUnderShift * under, 0),
            child: CustomPaint(
              painter: _EdgeShadow(
                enter < 1 && !still
                    ? scrim.withValues(alpha: DsMotion.pageEdgeShade)
                    : null,
              ),
              // The scrim is painted rather than added as a decoration: a
              // coloured `DecoratedBox` between a `ListTile` and its material
              // trips Flutter's check for hidden tile ink (the ink is not
              // hidden: the scrim lies in front of the page).
              foregroundPainter: PageScrimPainter(
                under > 0
                    ? scrim.withValues(alpha: DsMotion.pageUnderShade * under)
                    : null,
              ),
              child: page,
            ),
          ),
        );
      },
    );
  }
}

/// The offset ([FractionalTranslation]) of a moving page that may never have
/// been laid out. A page that is under an opaque one from the start (a section
/// page under a document or report opened by its address) is offstage and has
/// no size. The ink of its tiles lies on the shell's material, which asks for
/// each tile's transform whenever it paints (`InkFeature`). A plain
/// [FractionalTranslation] throws there, and then none of the shell is painted
/// in that frame. This one does not paint the ink of a page never laid out,
/// just as nothing else of an offstage page is painted.
class _PageOffset extends SingleChildRenderObjectWidget {
  const _PageOffset({required this.translation, super.child});

  final Offset translation;

  @override
  RenderFractionalTranslation createRenderObject(BuildContext context) =>
      _RenderPageOffset(translation: translation);

  @override
  void updateRenderObject(
    BuildContext context,
    RenderFractionalTranslation renderObject,
  ) => renderObject.translation = translation;
}

class _RenderPageOffset extends RenderFractionalTranslation {
  _RenderPageOffset({required super.translation});

  @override
  bool paintsChild(RenderBox child) => hasSize && super.paintsChild(child);

  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) {
    if (hasSize) super.applyPaintTransform(child, transform);
  }
}

/// The shadow an incoming page casts to its left, on the page under it;
/// none at rest ([color] `null`).
class _EdgeShadow extends CustomPainter {
  const _EdgeShadow(this.color);

  final Color? color;

  @override
  void paint(Canvas canvas, Size size) {
    final c = color;
    if (c == null) return;
    final rect = Rect.fromLTWH(
      -DsMotion.pageEdgeShadow,
      0,
      DsMotion.pageEdgeShadow,
      size.height,
    );
    canvas.drawRect(
      rect,
      Paint()
        ..shader = LinearGradient(colors: [c.withValues(alpha: 0), c])
            .createShader(rect),
    );
  }

  @override
  bool shouldRepaint(_EdgeShadow old) => old.color != color;
}

/// The scrim over a page under an incoming one ([DsMotion.pageUnderShade]
/// at most); nothing at rest ([color] `null`).
class PageScrimPainter extends CustomPainter {
  const PageScrimPainter(this.color);

  final Color? color;

  @override
  void paint(Canvas canvas, Size size) {
    final c = color;
    if (c == null) return;
    canvas.drawRect(Offset.zero & size, Paint()..color = c);
  }

  @override
  bool shouldRepaint(PageScrimPainter old) => old.color != color;
}

/// Tells a [State] whether its page has come in: [pageEntered] turns true when
/// the transition that brings its route in is over, and the state is rebuilt at
/// that moment.
///
/// A page that asks the server before showing its content (a document form
/// after `doc.get`, a catalog card) builds the content only once it has come
/// in; until then its spinner moves with the page. The response arrives in the
/// middle of the transition, and the first build of a whole form (header, table
/// parts, postings) took 140–250 ms in a single frame there: the page froze
/// midway and then jumped. After the transition the same work interrupts no
/// motion.
///
/// Nothing typed is lost meanwhile: the spinner ([LoadingIndicator]) keeps the
/// typed text for the field the page focuses once built (`TypedWhileLoading`).
/// A route with no transition (a section page, a new object at its own address
/// after the first save, a page built under another one from an address) and a
/// system without animations ([DsMotion.reduced]) do not wait.
mixin PageEntrance<T extends StatefulWidget> on State<T> {
  ModalRoute<Object?>? _entering;
  bool _entered = false;

  /// Whether the route of this state has come in (or has no transition to
  /// wait for).
  bool get pageEntered => _entered || DsMotion.reduced(context);

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_entered) return;
    final route = ModalRoute.of(context);
    if (identical(route, _entering)) return;
    _entering?.animation?.removeStatusListener(_onStatus);
    _entering = route;
    if (route == null || route.animation == null) {
      _entered = true;
      return;
    }
    route.animation!.addStatusListener(_onStatus);
    // Not the current status: in the first frame of a push the route is
    // offstage while the heroes measure it, and its animation reads «complete»
    // for that frame (`ModalRoute.offstage`). After the frame either the
    // transition runs (the listener waits for its end) or there is none (a new
    // object at its own address after the first save).
    _checkAfterFrame();
  }

  void _checkAfterFrame() {
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => _check())
      ..scheduleFrame();
  }

  void _onStatus(AnimationStatus status) {
    if (status == AnimationStatus.completed) _check();
  }

  void _check() {
    if (_entered || !mounted) return;
    final route = _entering;
    final entrance = route?.animation;
    if (route == null || entrance == null) return;
    if (route.offstage) {
      _checkAfterFrame();
      return;
    }
    if (!entrance.isCompleted) return;
    entrance.removeStatusListener(_onStatus);
    // Without animations the content is there from the first frame
    // ([pageEntered]): no build of a whole form again at the end of a
    // transition no one sees.
    if (DsMotion.reduced(context)) {
      _entered = true;
      return;
    }
    setState(() => _entered = true);
  }

  @override
  void dispose() {
    _entering?.animation?.removeStatusListener(_onStatus);
    super.dispose();
  }
}
