import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../actions/action_buttons/action_buttons.dart';
import '../actions/action_menu/action_menu.dart';
import '../actions/app_commands.dart';
import '../ds/ds.dart';
import '../input_mode/finger_long_press/finger_long_press.dart';
import '../input_mode/menu_click/menu_click.dart';
import '../overflow_text/overflow_text.dart';

export 'compact_window.dart';

part 'page_back.dart';
part 'page_title.dart';
part 'under_title.dart';

/// Page frame with a title bar used by all sections (keeps headers uniform,
/// «Сторінки й вкладки»).
///
/// Slots under the title bar, top to bottom: [busy] (a [BusyBar] that always
/// keeps its 2 px), [toolbar] (the filters and search of a list) and the
/// [child]. [padded] puts the child into the shared page gutter
/// ([DsPage.body]); a page that scrolls passes `DsPage.body` to its `ListView`
/// instead, and a grid that fills the page goes edge to edge.
///
/// Below [narrowWidth] the title may take two lines, so the buttons do not cut
/// a long document title to «Надходження товарів і послуг НТ-00…»; a title that
/// still does not fit shows in full on hover. The [subtitle] keeps one line,
/// shown in full on hover; in the window of a phone it wraps, so the whole of a
/// long description can be read. The title keeps at least [titleMinWidth]:
/// actions that do not fit beside it go to the lines under it, from the same
/// edge as the title and the fields (a document form in a narrow window).
///
/// [actions] sit in an [ActionFold]: in the window of a phone
/// (`DsBreakpoint.isCompactWindow`) an `ActionButtons` among them keeps only
/// its main buttons and leaves the rest to the single «⋮» of the page
/// (`ActionMoreButton`, `action:more-actions`). The frame has no separate menu.
/// The actions come from the `ActionHost` of the page, so an action a module
/// adds to a slot folds the same way.
///
/// «←» «Назад» (`action:page-back`, [backKey]) appears before the title
/// automatically when the page has somewhere to go back to ([PageBack]): it was
/// opened over another page, or directly and its route has a parent. A section
/// of the menu has none. A page with its own close (a form that asks about
/// unsaved changes and reports the saved document) passes it as [onBack]; Esc
/// outside a field and Alt+← go the same way (`PageBackKeys`). The page's own
/// [leading] replaces «←».
///
/// The title lies on the page itself. No line parts it from the content, whose
/// sheets start with a line of ink of their own; only while something is
/// scrolled away under the title a thin line shows that there is more above.
///
/// The title and the subtitle copy themselves (`_PageTitle`): the right button
/// on a line (a long press of a finger) opens «Копіювати назву» and the entry
/// of the subtitle ([subtitleCopyLabel]); there is no other copy button.
/// [dirty] draws « *» after the title without making it part of what is copied.
///
/// A page of the router is `page:<route>` in the semantics tree
/// (`page:/documents/:id`).
class PageFrame extends StatelessWidget {
  const PageFrame({
    super.key,
    required this.title,
    required this.child,
    this.actions = const [],
    this.subtitle,
    this.dirty = false,
    this.subtitleCopyLabel,
    this.copySubtitle = true,
    this.leading,
    this.mark,
    this.onBack,
    this.fieldsFirst = false,
    this.toolbar,
    this.busy,
    this.padded = false,
    this.enters = true,
    this.status,
  });

  /// The page name, as it is copied: without the mark of [dirty].
  final String title;
  final String? subtitle;

  /// The page has unsaved changes: « *» after the title ([dirtyMark]),
  /// which is not copied.
  final bool dirty;

  /// The label of the entry that copies the [subtitle] («Копіювати номер і
  /// дату» of a document); `null` gives «Копіювати «…»» with the text
  /// ([copyLabelOf]).
  final String? subtitleCopyLabel;

  /// Whether the [subtitle] is a text to copy; `false` if it only informs
  /// («(новий) від 20.11.2026» of a document that has no number yet), with no
  /// entry and no button.
  final bool copySubtitle;

  /// The page's own button before the title instead of «←» (the page then has
  /// no automatic «Назад»: the overview of «Опис API»).
  final Widget? leading;

  /// A sign of the page before its title, after «←»: not a button and not
  /// a way back (the icon of a section in the square of its accent).
  final Widget? mark;

  /// The page's own way back, called by «←», by Esc and Alt+← of `PageBackKeys`
  /// and by the system «назад» instead of [PageBack.go]: a form asks about its
  /// unsaved changes and hands the saved document to the list, and a report
  /// first goes back through its drill-down. With it «←» is shown even when
  /// [PageBack.targetOf] has nowhere to go (the page then decides where).
  final FutureOr<void> Function()? onBack;

  final List<Widget> actions;

  /// The state of what the page shows («Проведено»): before the [actions], and in
  /// a low window ([DsBreakpoint.isLowWindow]) beside the [subtitle], where it
  /// takes no room from the title.
  final Widget? status;
  final Widget child;

  /// The Tab order of a form: [leading] («←»), then the fields of [child] top
  /// to bottom, and only then [actions]. The buttons of the title bar have
  /// their own keys (Ctrl+S, Ctrl+Enter, Ctrl+P), so Tab from «←» goes to the
  /// first field.
  final bool fieldsFirst;

  /// A row of filters, a search field or a period under the title bar,
  /// in the page gutter ([DsPage.toolbar]).
  final Widget? toolbar;

  /// `null` means the page has no busy line; `true` / `false` mean a [BusyBar]
  /// under the title bar that reserves its height either way.
  final bool? busy;

  /// Whether the [child] sits in the page gutter ([DsPage.body]).
  final bool padded;

  /// Whether the [child] comes in as one block when the page opens ([DsEnter]);
  /// `false` for a page whose blocks come in one after another themselves (the
  /// dashboard, a section page).
  final bool enters;

  /// Window width below which the title is a size smaller.
  static const narrowWidth = 1366.0;

  /// Key of the subtitle under the title.
  static const subtitleKey = Key('page-subtitle');

  /// The mark of unsaved changes after the title ([dirty]).
  static const dirtyMark = ' *';

  /// The title as it is shown: with the mark of [dirty].
  String get shownTitle => dirty ? '$title$dirtyMark' : title;

  /// The ids of the title menu entries (`action:copy-title`,
  /// `action:copy-subtitle`).
  static const copyTitleId = 'copy-title';
  static const copySubtitleId = 'copy-subtitle';

  static const copyTitleLabel = 'Копіювати назву';

  /// The longest text the default label of the subtitle's entry quotes;
  /// a longer one is cut with «…».
  static const copyLabelLength = 40;

  /// The default label of the entry that copies [text], such as «Копіювати
  /// «РН-000029 від 20.11.2026»».
  static String copyLabelOf(String text) {
    final chars = text.characters;
    final shown = chars.length <= copyLabelLength
        ? text
        : '${chars.take(copyLabelLength - 1)}…';
    return 'Копіювати «$shown»';
  }

  /// Copies [text] (a title, a number with its date) and confirms it: the
  /// shared way the title bar and the page menus copy their names.
  static Future<void> copy(BuildContext context, String text) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (context.mounted) showSnack(context, 'Скопійовано: $text');
  }

  /// Key of «←» «Назад» (`action:page-back`).
  static const backKey = Key('page-back');

  /// The minimum width of the title (with «←»): actions that would leave less
  /// go to a separate line under it, aligned to the end.
  static const titleMinWidth = 240.0;

  /// The title: the largest in a wide window, smaller in a [narrow] one and on a
  /// [phone], the smallest in a low one.
  static TextStyle _titleStyle(
    BuildContext context, {
    required bool narrow,
    required bool phone,
  }) => DsBreakpoint.isLowWindow(MediaQuery.sizeOf(context))
      ? DsText.headlineLow(context)
      : narrow || phone
      ? DsText.headline(context)
      : DsText.page(context);

  /// The width the title needs beside the actions: [titleMinWidth], or less in
  /// the window of a phone ([phone]) for a shorter title and subtitle, so
  /// «Продаж» with «ⓘ» and «?» keeps one line on a phone of 360 px, where 240
  /// px would push both icons to a separate line. Wider windows keep the
  /// desktop header: a short title measured to its own width would put a
  /// journal's actions beside it in one theme and under it in the others, by a
  /// pixel of font width.
  double _minTitle(
    BuildContext context, {
    required bool narrow,
    required bool phone,
    required Widget? leading,
  }) {
    if (!phone) return titleMinWidth;
    final direction = Directionality.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    double widthOf(String text, TextStyle style) {
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: direction,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      final width = painter.width;
      painter.dispose();
      return width;
    }

    final own = math.max(
      widthOf(shownTitle, _titleStyle(context, narrow: narrow, phone: phone)),
      subtitle == null ? 0.0 : widthOf(subtitle!, DsText.body(context)),
    );
    final need =
        own +
        (leading == null ? 0 : DsSize.touchTarget + DsSpace.md) +
        (mark == null ? 0 : DsSize.touchTarget) +
        DsSpace.md;
    return math.min(titleMinWidth, need);
  }

  @override
  Widget build(BuildContext context) {
    final window = MediaQuery.sizeOf(context);
    final narrow = window.width < narrowWidth;
    final phone = DsBreakpoint.isCompactWindow(window);
    final low = DsBreakpoint.isLowWindow(window);
    final back = onBack;
    final target = back == null && leading == null
        ? PageBack.targetOf(context)
        : null;
    final Widget? leadingButton =
        leading ??
        (back != null || target != null
            ? ToolbarIconButton(
                key: backKey,
                tooltip: AppCommands.withKey(
                  context,
                  PageBack.label,
                  AppCommands.back,
                ),
                icon: DsIcons.arrowLeft,
                onPressed: () => back != null
                    ? unawaited(Future.sync(back))
                    : unawaited(PageBack.go(context)),
              )
            : null);
    // Ordered nodes come first, the unordered rest (the actions) after
    // them, each part in reading order.
    Widget ordered(double order, Widget w) => fieldsFirst
        ? FocusTraversalOrder(order: NumericFocusOrder(order), child: w)
        : w;
    final body = padded ? Padding(padding: DsPage.body, child: child) : child;
    final frame = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          constraints: BoxConstraints(
            minHeight: low ? DsPage.titleBarHeightLow : DsPage.titleBarHeight,
          ),
          padding: low ? DsPage.titleBarPaddingLow : DsPage.titleBarPadding,
          child: _TitleBar(
            minTitle: _minTitle(
              context,
              narrow: narrow,
              phone: phone,
              leading: leadingButton,
            ),
            children: [
              Row(
                children: [
                  if (leadingButton != null) ...[
                    ordered(0, _ownNodes(leadingButton)),
                    const SizedBox(width: DsSpace.md),
                  ],
                  if (mark case final m?) ...[
                    m,
                    const SizedBox(width: DsSpace.md),
                  ],
                  Expanded(
                    child: _PageTitle(
                      title: title,
                      dirty: dirty,
                      subtitle: subtitle,
                      subtitleCopyLabel: subtitleCopyLabel,
                      copySubtitle: copySubtitle,
                      status: low ? status : null,
                      narrow: narrow,
                      phone: phone,
                    ),
                  ),
                ],
              ),
              _ownNodes(
                ActionFold(
                  child: ActionBar(
                    compact: low,
                    children: [
                      if (!low && status != null) ...[
                        status!,
                        const SizedBox(width: DsSpace.md),
                      ],
                      ...actions,
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
        if (busy case final b?) BusyBar(busy: b),
        if (toolbar case final t?)
          ordered(1, _ownNodes(Padding(padding: DsPage.toolbar, child: t))),
        Expanded(
          child: ordered(
            2,
            // Puts the content in a separate node: a page shows a spinner, then
            // its data (a table that takes the keyboard, a scrolled list,
            // tabs). Without this node their focus and scroll would merge into
            // the node `page:<route>` and change its role in the browser. The
            // web engine of Flutter 3.47.7 makes a new element for a node whose
            // role changes and puts back only what changed in that update, so
            // the identifier would be lost (`page:/api-docs` «є не завжди»;
            // `SemanticsFocusKeeper`).
            Semantics(
              container: true,
              explicitChildNodes: true,
              child: _UnderTitle(child: enters ? DsEnter(child: body) : body),
            ),
          ),
        ),
      ],
    );
    // Always a `Semantics`, so the page keeps its subtree (and its state) while
    // the router settles and the identifier appears and disappears.
    final id = _pageId(context);
    return Semantics(
      identifier: id,
      container: id != null,
      child: _PageKeepsFocus(
        onBack: leading == null ? onBack : null,
        hasLeading: leading != null,
        child: fieldsFirst
            ? FocusTraversalGroup(
                policy: OrderedTraversalPolicy(),
                child: frame,
              )
            : frame,
      ),
    );
  }

  /// Puts a [slot] of the page («←», the actions, the toolbar) in its own node
  /// whose children stay separate nodes. Otherwise a button that is not a
  /// semantics container (`PopupMenuButton` with a child, a bare `InkWell`)
  /// would merge into the node `page:<route>` when it is the only one on the
  /// page, and the page would become the button: a button by its role in the
  /// browser and for a screen reader, the whole page by its rect, the title and
  /// the label of the button by its text. The driver's `getByRole('button')`
  /// would find the whole page, and a click by it would not open the menu
  /// («Період: …» of «Фінансова звітність»). The title stays the text of the
  /// page node.
  static Widget _ownNodes(Widget slot) =>
      Semantics(container: true, explicitChildNodes: true, child: slot);

  /// `page:<route>`, built from the path template of the page's go_router route
  /// (`page:/documents/:id`); `null` outside a page of the router (a frame in a
  /// dialog, a widget test without a router). Read from the current match list
  /// without creating a dependency: `GoRouterState.of` would tie the page to
  /// the router state and rebuild it forever after «Назад» / «Вперед» of the
  /// browser.
  static String? _pageId(BuildContext context) {
    final page = ModalRoute.of(context)?.settings;
    if (page is! Page<Object?>) return null;
    final router = GoRouter.maybeOf(context);
    if (router == null) return null;
    final path = _templateOf(
      page.key,
      router.routerDelegate.currentConfiguration.matches,
    );
    return path == null || path.isEmpty ? null : 'page:$path';
  }

  /// The path template of the match whose page has [key]. For a pushed page
  /// (`context.push`) it is the full path of its separate match list; for a
  /// declared route it is its page key, which go_router makes of the full
  /// template.
  static String? _templateOf(LocalKey? key, List<RouteMatchBase> matches) {
    for (final m in matches) {
      switch (m) {
        case ImperativeRouteMatch() when m.pageKey == key:
          return m.matches.fullPath;
        case RouteMatch() when m.pageKey == key:
          return m.pageKey.value;
        case ShellRouteMatch():
          if (_templateOf(key, m.matches) case final path?) return path;
        case ImperativeRouteMatch():
          if (_templateOf(key, m.matches.matches) case final path?) {
            return path;
          }
        default:
      }
    }
    return null;
  }
}

/// The title bar: the title (with «←») and the actions share one line while the
/// actions leave the title at least [minTitle]; otherwise the title takes the
/// whole line and the actions the line under it, from the same edge.
class _TitleBar extends MultiChildRenderObjectWidget {
  const _TitleBar({required this.minTitle, required super.children})
    : assert(children.length == 2);

  final double minTitle;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderTitleBar(minTitle);

  @override
  void updateRenderObject(BuildContext context, _RenderTitleBar renderObject) {
    renderObject.minTitle = minTitle;
  }
}

class _TitleBarData extends ContainerBoxParentData<RenderBox> {}

class _RenderTitleBar extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _TitleBarData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _TitleBarData> {
  _RenderTitleBar(this._minTitle);

  double _minTitle;
  set minTitle(double value) {
    if (value == _minTitle) return;
    _minTitle = value;
    markNeedsLayout();
  }

  /// The gap between the title and the line of the actions under it.
  static const _lineGap = DsSpace.xs;

  RenderBox get _title => firstChild!;
  RenderBox get _actions => lastChild!;

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _TitleBarData) child.parentData = _TitleBarData();
  }

  @override
  double computeMinIntrinsicWidth(double height) => _minTitle;

  @override
  double computeMaxIntrinsicWidth(double height) =>
      _title.getMaxIntrinsicWidth(height) +
      _actions.getMaxIntrinsicWidth(height);

  @override
  double computeMinIntrinsicHeight(double width) => math.max(
    _title.getMinIntrinsicHeight(width),
    _actions.getMinIntrinsicHeight(width),
  );

  @override
  double computeMaxIntrinsicHeight(double width) =>
      _title.getMaxIntrinsicHeight(width) +
      _lineGap +
      _actions.getMaxIntrinsicHeight(width);

  @override
  void performLayout() {
    final width = constraints.maxWidth;
    final title = _title;
    final actions = _actions;
    // Lays the actions out in one line at their own width (as a `Row` does).
    // They stay beside the title while they leave it [_minTitle]; otherwise
    // they go under it, wrapped at the full width.
    actions.layout(const BoxConstraints(), parentUsesSize: true);
    final inLine = width - actions.size.width >= _minTitle;
    if (!inLine) {
      actions.layout(BoxConstraints(maxWidth: width), parentUsesSize: true);
    }
    final titleData = title.parentData! as _TitleBarData;
    final actionsData = actions.parentData! as _TitleBarData;
    if (inLine) {
      final titleWidth = width - actions.size.width;
      title.layout(
        BoxConstraints.tightFor(width: titleWidth),
        parentUsesSize: true,
      );
      final height = constraints.constrainHeight(
        math.max(title.size.height, actions.size.height),
      );
      titleData.offset = Offset(0, (height - title.size.height) / 2);
      actionsData.offset = Offset(
        titleWidth,
        (height - actions.size.height) / 2,
      );
      size = Size(width, height);
    } else {
      title.layout(BoxConstraints.tightFor(width: width), parentUsesSize: true);
      titleData.offset = Offset.zero;
      final top = title.size.height + _lineGap;
      actionsData.offset = Offset(0, top);
      size = Size(
        width,
        constraints.constrainHeight(top + actions.size.height),
      );
    }
  }

  @override
  void paint(PaintingContext context, Offset offset) =>
      defaultPaint(context, offset);

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);
}

/// Stops a page under another page from taking the keyboard.
/// `context.go('/reports/trial_balance')` from Ctrl+K or the menu builds the
/// whole stack («Звіти» under «Оборотно-сальдова відомість»), and the list
/// under the report would focus its table when its data came, after the report
/// had taken the focus; the keys of the report (Ctrl+Enter, Tab) would then go
/// to the hidden list. Every page is a [PageFrame], so the rule lives here
/// once: when the primary focus lands in a page whose route is not the current
/// one of its navigator, it is given back to the current page (to the node its
/// route had focused). Dialogs and menus are other navigators or overlays: the
/// page under a dialog stays current and is not affected ([KeepsFocus] keeps
/// the dialog's focus).
///
/// It also knows the way back of the page, for the keys and the system «назад»
/// ([PageBack.ofKeyboard]).
class _PageKeepsFocus extends StatefulWidget {
  const _PageKeepsFocus({
    required this.child,
    required this.onBack,
    required this.hasLeading,
  });

  final Widget child;

  /// `PageFrame.onBack` (none when the page has its own leading button).
  final FutureOr<void> Function()? onBack;

  /// Whether the page has its own button before the title; then its keys are
  /// its own too, and there is no automatic «Назад».
  final bool hasLeading;

  @override
  State<_PageKeepsFocus> createState() => _PageKeepsFocusState();
}

class _PageKeepsFocusState extends State<_PageKeepsFocus> {
  /// The pages shown: the current one and those under it.
  static final _pages = <_PageKeepsFocusState>{};

  /// Not focusable itself: tells whether the focus is inside this page.
  final _node = FocusNode(
    debugLabel: 'PageFrame',
    canRequestFocus: false,
    skipTraversal: true,
  );
  ModalRoute<Object?>? _route;
  bool _scheduled = false;

  @override
  void initState() {
    super.initState();
    _pages.add(this);
    FocusManager.instance.addListener(_onFocus);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
  }

  @override
  void dispose() {
    _pages.remove(this);
    FocusManager.instance.removeListener(_onFocus);
    _node.dispose();
    super.dispose();
  }

  /// The current page of this page's navigator, if this page is under it and
  /// has the focus.
  _PageKeepsFocusState? get _currentPageToRefocus {
    final route = _route;
    if (!mounted || route == null || route.isCurrent || !route.isActive) {
      return null;
    }
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || !focus.ancestors.contains(_node)) return null;
    for (final p in _pages) {
      final r = p._route;
      if (p.mounted &&
          r != null &&
          r.isCurrent &&
          r.isActive &&
          r.navigator == route.navigator) {
        return p;
      }
    }
    return null;
  }

  /// The way back of this page: its own [_PageKeepsFocus.onBack] or
  /// [PageBack.go]; `null` if there is nowhere to go or the page has its own
  /// leading button (and so its own keys).
  Future<void> Function()? get _back {
    if (!mounted || widget.hasLeading) return null;
    final own = widget.onBack;
    if (own != null) return () => Future.sync(own);
    if (PageBack.targetOf(context) == null) return null;
    return () => PageBack.go(context);
  }

  /// The page whose frame has the primary focus or, when the focus is in the
  /// shell around the pages, the current page of the router. `null` when the
  /// focus is in a dialog, a menu or another route that is not a page.
  static _PageKeepsFocusState? holdingKeyboard() {
    final focus = FocusManager.instance.primaryFocus;
    if (focus != null) {
      final byNode = {for (final p in _pages) p._node: p};
      for (final n in [focus, ...focus.ancestors]) {
        if (byNode[n] case final p? when p.mounted) {
          final r = p._route;
          return r == null || (r.isCurrent && _shown(r)) ? p : null;
        }
      }
      final context = focus.context;
      final around = context == null ? null : ModalRoute.of(context);
      if (around != null && around.settings is! Page<Object?>) return null;
    }
    _PageKeepsFocusState? current;
    for (final p in _pages) {
      final r = p._route;
      if (p.mounted &&
          r != null &&
          r.settings is Page<Object?> &&
          r.isCurrent &&
          r.isActive &&
          _shown(r)) {
        current = p;
      }
    }
    return current;
  }

  /// Whether no route covers the navigator of [route] (such as a dialog of the
  /// root navigator over the shell).
  static bool _shown(ModalRoute<Object?> route) {
    final navigator = route.navigator;
    if (navigator == null) return false;
    final around = ModalRoute.of(navigator.context);
    return around == null || (around.isCurrent && _shown(around));
  }

  void _onFocus() {
    if (_scheduled || _currentPageToRefocus == null) return;
    // Not inside the focus manager's notification.
    _scheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      // The focus scope of the current page's route gives the focus back to the
      // node it had focused (the report, its first field).
      _currentPageToRefocus?._node.enclosingScope?.requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  @override
  Widget build(BuildContext context) =>
      Focus(focusNode: _node, includeSemantics: false, child: widget.child);
}
