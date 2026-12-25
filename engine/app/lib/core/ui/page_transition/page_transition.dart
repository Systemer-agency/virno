import 'package:material_ui/material_ui.dart';

import '../ds/tokens/ds_tokens.dart';

/// The app's only page transition, used on every platform («Рух» and «Сторінки
/// й вкладки» → «Перехід сторінок»).
///
/// An object page (a document, a catalog card: a route with `builder:`, so a
/// `MaterialPage`) opens over the page it was opened from: it is uncovered from
/// its left edge to its right one ([DsDuration.pageOpen], [DsMotion.pageCurve]),
/// the way the check mark of the product is written, with an even line at the
/// moving edge. It is opaque from the first frame, and neither its content nor
/// the page under it moves, so the eye can read both. Going back mirrors this
/// ([DsDuration.pageClose], [DsMotion.pageReverseCurve]).
///
/// The page of a menu section ([MenuPage]) comes without a transition.
///
/// With system animations off ([DsMotion.reduced]), a page appears and
/// disappears instantly.
class PageWipeTransitionsBuilder extends PageTransitionsBuilder {
  const PageWipeTransitionsBuilder();

  /// The theme's page transitions: this builder on every platform
  /// (`AppTheme.build`).
  static const theme = PageTransitionsTheme(
    builders: {
      TargetPlatform.android: PageWipeTransitionsBuilder(),
      TargetPlatform.fuchsia: PageWipeTransitionsBuilder(),
      TargetPlatform.iOS: PageWipeTransitionsBuilder(),
      TargetPlatform.linux: PageWipeTransitionsBuilder(),
      TargetPlatform.macOS: PageWipeTransitionsBuilder(),
      TargetPlatform.windows: PageWipeTransitionsBuilder(),
    },
  );

  @override
  Duration get transitionDuration => DsDuration.pageOpen;

  @override
  Duration get reverseTransitionDuration => DsDuration.pageClose;

  @override
  Widget buildTransitions<T>(
    PageRoute<T> route,
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) => _PageWipe(animation: animation, child: child);
}

/// The page of a menu section (`pageBuilder:` of its route: a journal, a
/// catalog list, a report, the shell itself). It appears instantly, without a
/// transition, and stays in its place under an object page that opens over it.
///
/// go_router's `NoTransitionPage` does not work here. While a page opens over
/// it, Flutter wraps its transitions in those the page above delegates
/// (`ModalRoute._buildFlexibleTransitions`). So the tree of the page under
/// changes at the start and end of every transition: its global key moves the
/// page to a new place in the tree, and every widget in it that reads an
/// inherited widget (the theme, the screen size) is rebuilt. The first frame of
/// opening a document over a journal of documents then took 45–60 ms, against a
/// frame of 16. Here the page under has the same tree at rest and under a
/// moving page. `test/architecture/menu_page_test.dart` keeps
/// `NoTransitionPage` out of `lib/`.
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

  /// This route never takes what the page above delegates, so its tree does not
  /// change when a page opens or goes.
  @override
  DelegatedTransitionBuilder? get receivedTransition => null;

  @override
  set receivedTransition(DelegatedTransitionBuilder? _) {}

  /// The page has its own material, transparent over the shell: the ink of its
  /// tiles is drawn with the page itself. On the material of the shell it would
  /// be drawn also while the page lies out of sight under another one, and with
  /// a page of an object opened by its address, before the page under it was
  /// ever laid out.
  @override
  Widget buildPage(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
  ) => Semantics(
    scopesRoute: true,
    explicitChildNodes: true,
    child: Material(type: MaterialType.transparency, child: _page.child),
  );

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) => child;
}

/// A page being uncovered from its left edge as [animation] runs. The tree is
/// the same at rest and in motion, so the page's state survives the start and
/// end of a transition.
class _PageWipe extends StatefulWidget {
  const _PageWipe({required this.animation, required this.child});

  final Animation<double> animation;
  final Widget child;

  @override
  State<_PageWipe> createState() => _PageWipeState();
}

class _PageWipeState extends State<_PageWipe> {
  late CurvedAnimation _shown;

  static CurvedAnimation _curved(Animation<double> parent) => CurvedAnimation(
    parent: parent,
    curve: DsMotion.pageCurve,
    reverseCurve: DsMotion.pageReverseCurve,
  );

  @override
  void initState() {
    super.initState();
    _shown = _curved(widget.animation);
  }

  @override
  void didUpdateWidget(_PageWipe old) {
    super.didUpdateWidget(old);
    if (old.animation == widget.animation) return;
    _shown.dispose();
    _shown = _curved(widget.animation);
  }

  @override
  void dispose() {
    _shown.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final still = DsMotion.reduced(context);
    final theme = Theme.of(context);
    final edge = theme.colorScheme.outlineVariant;
    return AnimatedBuilder(
      animation: _shown,
      // An object page has the page colour behind it from the first frame,
      // since the screens themselves are transparent over the shell. It is a
      // material rather than a plain fill because the ink and hover of its
      // tiles are painted on it (a fill would hide them).
      child: Material(
        color: theme.scaffoldBackgroundColor,
        child: widget.child,
      ),
      builder: (context, page) {
        // Without animations: there, or gone once it goes back.
        final shown = still
            ? switch (widget.animation.status) {
                AnimationStatus.reverse || AnimationStatus.dismissed => 0.0,
                _ => 1.0,
              }
            : _shown.value;
        return ClipRect(
          clipper: PageWipe(shown),
          // At rest there is no clip, so it costs no layer.
          clipBehavior: shown < 1 ? Clip.hardEdge : Clip.none,
          child: CustomPaint(
            foregroundPainter: _WipeEdge(shown, edge),
            child: page,
          ),
        );
      },
    );
  }
}

/// The part of a page that is uncovered: its left [shown] (0…1).
class PageWipe extends CustomClipper<Rect> {
  const PageWipe(this.shown);

  final double shown;

  @override
  Rect getClip(Size size) =>
      Rect.fromLTWH(0, 0, size.width * shown, size.height);

  @override
  bool shouldReclip(PageWipe old) => old.shown != shown;
}

/// The even line at the moving edge of a page being uncovered; nothing at rest.
class _WipeEdge extends CustomPainter {
  const _WipeEdge(this.shown, this.color);

  final double shown;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    if (shown <= 0 || shown >= 1) return;
    canvas.drawRect(
      Rect.fromLTWH(
        size.width * shown - DsLine.rule,
        0,
        DsLine.rule,
        size.height,
      ),
      Paint()..color = color,
    );
  }

  @override
  bool shouldRepaint(_WipeEdge old) => old.shown != shown || old.color != color;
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
