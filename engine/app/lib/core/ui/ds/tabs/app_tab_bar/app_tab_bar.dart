import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../buttons/arrow_menu/arrow_menu.dart';
import '../../fields/field_border.dart';
import '../../icons/ds_icons.dart';
import '../../page/page_style.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_hover.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../section_tabs/section_tabs.dart';

/// One tab of an [AppTabBar] or [SectionTabs].
class AppTab {
  const AppTab(this.label, {this.key, this.icon, this.count, this.tooltip});

  /// Key of the tab (tests tap it).
  final Key? key;
  final String label;

  /// A small pictogram before the label.
  final IconData? icon;

  /// Number of entries behind the tab, shown as «Товари (3)».
  final int? count;
  final String? tooltip;

  /// The label as the user reads it: with the count, if any.
  String get text => count == null ? label : '$label ($count)';
}

/// The controller of every tab strip of the design system: the line under the
/// tabs moves for [DsDuration.tab] on [DsMotion.standard] (or immediately with
/// system animations off), whether the tab is switched by a click (`TabBar`
/// animates without its own curve), the keys ([TabKeys]) or the page.
class _DsTabController extends TabController {
  _DsTabController({
    required super.length,
    super.initialIndex,
    required super.vsync,
    required Duration duration,
  }) : _duration = duration,
       super(animationDuration: duration);

  /// [DsMotion.of] the tab duration for the context of the owner: it
  /// changes with «reduce motion» of the system.
  Duration _duration;

  @override
  Duration get animationDuration => _duration;

  /// The checks registered by the shown tab of an [AppTabView], asked before it
  /// is switched away ([AppTabView.guardLeave]). The view builds only the shown
  /// tab, so input typed in a tab and not yet saved would be lost with it.
  final _leaving = <FutureOr<bool> Function()>[];

  bool _disposed = false;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  @override
  void animateTo(
    int value, {
    Duration? duration,
    Curve curve = DsMotion.standard,
  }) => _leave(
    value,
    () => super.animateTo(value, duration: duration ?? _duration, curve: curve),
  );

  @override
  set index(int value) => _leave(value, () => super.index = value);

  /// Switches the tab with [go] once the shown tab allows it: immediately if
  /// nothing is asked or nothing is typed, otherwise after the user answers a
  /// question; «Продовжити редагування» keeps the tab.
  void _leave(int to, VoidCallback go) {
    if (to == index || _leaving.isEmpty) return go();
    final leave = _askAll([..._leaving], 0);
    if (leave is bool) {
      if (leave) go();
      return;
    }
    leave.then((leave) {
      if (leave && !_disposed) go();
    });
  }

  static FutureOr<bool> _askAll(
    List<FutureOr<bool> Function()> checks,
    int from,
  ) {
    for (var i = from; i < checks.length; i++) {
      final leave = checks[i]();
      if (leave is Future<bool>) {
        return leave.then((ok) => ok ? _askAll(checks, i + 1) : false);
      }
      if (!leave) return false;
    }
    return true;
  }
}

/// Puts the tabs of a strip ([AppTabBar] without `onSelected`) and their
/// content ([AppTabView]) under one controller, the `DefaultTabController` of
/// the design system: tabs switch with the shared tab motion ([DsDuration.tab],
/// [DsMotion.standard]; immediately with system animations off). [SectionTabs]
/// owns one; a page whose strip and content are apart puts it above both (ПДВ,
/// Зарплата, the snapshot of a version).
class AppTabController extends StatefulWidget {
  const AppTabController({
    super.key,
    required this.length,
    this.initialIndex = 0,
    required this.child,
  });

  final int length;

  /// The tab shown first (clamped to the tabs there are).
  final int initialIndex;
  final Widget child;

  /// The controller of the enclosing [AppTabController], or `null` if there is
  /// none. A plain `DefaultTabController` does not count: its tabs would move
  /// with their own duration and curve
  /// (`test/architecture/ page_style_test.dart` keeps it out of the features).
  static TabController? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_AppTabScope>()?.controller;

  /// [maybeOf], which must be there.
  static TabController of(BuildContext context) {
    final c = maybeOf(context);
    assert(c != null, 'AppTabBar / AppTabView without an AppTabController');
    return c!;
  }

  @override
  State<AppTabController> createState() => _AppTabControllerState();
}

class _AppTabControllerState extends State<AppTabController>
    with TickerProviderStateMixin {
  late _DsTabController _controller = _create(widget.initialIndex);
  Duration _duration = DsDuration.tab;

  _DsTabController _create(int index) => _DsTabController(
    length: widget.length,
    initialIndex: widget.length == 0 ? 0 : index.clamp(0, widget.length - 1),
    vsync: this,
    duration: _duration,
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _duration = DsMotion.of(context, DsDuration.tab);
    _controller._duration = _duration;
  }

  @override
  void didUpdateWidget(AppTabController old) {
    super.didUpdateWidget(old);
    if (old.length == widget.length) return;
    // As DefaultTabController: a new controller on the tab kept.
    final before = _controller;
    _controller = _create(before.index);
    before.dispose();
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      _AppTabScope(controller: _controller, child: widget.child);
}

class _AppTabScope extends InheritedWidget {
  const _AppTabScope({required this.controller, required super.child});

  final TabController controller;

  @override
  bool updateShouldNotify(_AppTabScope old) => controller != old.controller;
}

/// Switches tabs from the keyboard: Ctrl+PgUp / Ctrl+PgDn or Alt+PgUp /
/// Alt+PgDn go to the previous / next tab from anywhere inside [child], so the
/// focus may stay in the table or a field of the tab.
///
/// Without [onSelected] it drives the enclosing [AppTabController]; with it, a
/// controlled strip ([AppTabBar.selected]) of [count] tabs.
class TabKeys extends StatelessWidget {
  const TabKeys({super.key, required this.child})
    : count = null,
      selected = null,
      onSelected = null;

  const TabKeys.controlled({
    super.key,
    required int this.count,
    required this.selected,
    required ValueChanged<int> this.onSelected,
    required this.child,
  });

  final int? count;
  final int? selected;
  final ValueChanged<int>? onSelected;
  final Widget child;

  static const previous = SingleActivator(
    LogicalKeyboardKey.pageUp,
    control: true,
  );
  static const next = SingleActivator(
    LogicalKeyboardKey.pageDown,
    control: true,
  );

  /// The variant for a browser: Chrome and Edge keep Ctrl+PgUp / Ctrl+PgDn for
  /// their own tabs and never pass them to the page, so Alt+PgUp / Alt+PgDn
  /// switch tabs everywhere.
  static const previousAlt = SingleActivator(
    LogicalKeyboardKey.pageUp,
    alt: true,
  );
  static const nextAlt = SingleActivator(
    LogicalKeyboardKey.pageDown,
    alt: true,
  );

  void _step(BuildContext context, int delta) {
    if (onSelected case final select?) {
      final n = count!;
      if (n == 0) return;
      final from = selected ?? (delta > 0 ? -1 : n);
      final to = (from + delta).clamp(0, n - 1);
      if (to != selected) select(to);
      return;
    }
    final c = AppTabController.maybeOf(context);
    if (c == null || c.length == 0) return;
    final to = (c.index + delta).clamp(0, c.length - 1);
    if (to != c.index) c.animateTo(to);
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      previous: () => _step(context, -1),
      next: () => _step(context, 1),
      previousAlt: () => _step(context, -1),
      nextAlt: () => _step(context, 1),
    },
    child: child,
  );
}

/// The tab strip of the design system: one height, one label style and one
/// indicator for the tabs of a page, a section and a panel.
///
/// Two modes:
/// - inside an [AppTabController] (with [AppTabView] or [SectionTabs]): leave
///   [onSelected] null;
/// - a controlled switcher of what the page shows (the table parts of a
///   document, the tabs of a package): pass [selected] and [onSelected].
///   `selected: null` shows no tab as current (a collapsed panel). The page
///   shows the content of the tab in an [AppTabSwitch], so it changes with the
///   same motion as the tabs of [AppTabView].
///
/// In both modes the line under the current tab moves for [DsDuration.tab] on
/// [DsMotion.standard] (immediately with system animations off). The keys never
/// wait for it: the tab is current immediately.
///
/// Keyboard: the strip is one Tab stop; ← / → (Home / End) move to the previous
/// / next (first / last) tab. Ctrl+PgUp / Ctrl+PgDn and Alt+PgUp / Alt+PgDn
/// (the browser keeps the Ctrl ones for itself) do the same on the strip and
/// inside the content: [AppTabView] wraps it in [TabKeys]; the page of a
/// controlled strip wraps its content in [TabKeys.controlled].
///
/// The strip is [height] tall ([denseHeight] with [dense], for the header of a
/// panel), draws its own bottom line and takes [trailing] widgets (a date
/// field, the panel commands) at the right end.
///
/// Tabs that do not fit scroll, keeping the current one in view, and «Усі
/// вкладки» ([moreKey]) then appears at the end of the strip: a menu of every
/// tab, opened on the current one and navigated with the arrows (the eight tabs
/// of «Налаштування» at 1280 px). It is for the mouse: the keys of the strip
/// reach every tab, so the strip stays one Tab stop.
class AppTabBar extends StatefulWidget {
  const AppTabBar({
    super.key,
    required this.tabs,
    this.selected,
    this.onSelected,
    this.trailing = const [],
    this.leading,
    this.dense = false,
    this.focusNode,
    this.inset = 0,
  });

  /// The strip of a page, from edge to edge of it: the label of its first tab
  /// starts where the content of the page does ([DsPage.gutter]).
  const AppTabBar.page({
    super.key,
    required this.tabs,
    this.selected,
    this.onSelected,
    this.trailing = const [],
    this.focusNode,
  }) : leading = null,
       dense = false,
       inset = DsPage.gutter - _TabLabel.padding;

  final List<AppTab> tabs;
  final int? selected;
  final ValueChanged<int>? onSelected;
  final List<Widget> trailing;

  /// A widget before the tabs (the icon of a panel header).
  final Widget? leading;
  final bool dense;
  final FocusNode? focusNode;

  /// The room before the first tab.
  final double inset;

  /// Height of a page or section strip (`DsSize.tab`).
  static const double height = DsSize.tab;

  /// Height of a strip in a panel header: the height of a control.
  static const double denseHeight = DsSize.barButton;

  /// Key of the «Усі вкладки» button, shown while the tabs do not fit.
  static const moreKey = Key('tab-bar-more');

  /// The tooltip of «Усі вкладки», with the keys that walk the tabs
  /// («Усі вкладки (Alt+PgUp / Alt+PgDn)»), named from [TabKeys].
  static final moreTooltip =
      '$moreLabel (${AppCommands.hint(TabKeys.previousAlt)} / '
      '${AppCommands.hint(TabKeys.nextAlt)})';

  /// The tooltip in touch mode, without shortcuts.
  static const moreLabel = 'Усі вкладки';

  @override
  State<AppTabBar> createState() => _AppTabBarState();
}

class _AppTabBarState extends State<AppTabBar> with TickerProviderStateMixin {
  _DsTabController? _own;
  bool _focused = false;

  /// The tab duration for this context ([DsMotion.of]).
  Duration _duration = DsDuration.tab;

  /// Whether the tabs do not fit the strip (they scroll): «Усі вкладки».
  bool _overflow = false;

  /// The tab under the mouse; `null` if there is none. If it is not the current
  /// tab, its label darkens a little and the tab gets a light fill (DsHover;
  /// the theme itself gives a tab no fill).
  int? _hovered;

  bool _onMetrics(ScrollMetricsNotification n) {
    if (n.metrics.axis != Axis.horizontal) return false;
    final overflow = n.metrics.maxScrollExtent > 0;
    if (overflow != _overflow) {
      // The metrics come during the layout: show the button after it.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && overflow != _overflow) {
          setState(() => _overflow = overflow);
        }
      });
    }
    return false;
  }

  /// «Усі вкладки»: every tab in a menu opened on the current one.
  Widget _more(BuildContext context, int? current) => withSemanticsId(
    // The component sets its own identifier
    'action:tabs-more',
    PopupMenuButton<int>(
      key: AppTabBar.moreKey,
      tooltip: AppCommands.byInput(
        context,
        keys: AppTabBar.moreTooltip,
        touch: AppTabBar.moreLabel,
      ),
      icon: const Icon(DsIcons.more, size: DsSize.iconSm),
      padding: EdgeInsets.zero,
      style: const ButtonStyle(visualDensity: VisualDensity.compact),
      onSelected: (i) => _tap(context, i),
      itemBuilder: (_) => [
        ArrowMenu(
          initialValue: current,
          entries: [
            for (final (i, t) in widget.tabs.indexed)
              PopupMenuItem(
                key: t.key == null ? null : ValueKey(('tab-bar-more', t.key)),
                value: i,
                child: Text(t.text),
              ),
          ],
        ),
      ],
    ),
  );

  /// The node of the strip when the owner gave none ([AppTabBar.focusNode]).
  FocusNode? _ownFocus;

  FocusNode get _focus =>
      widget.focusNode ?? (_ownFocus ??= FocusNode(debugLabel: 'tab-bar'));

  bool get _controlled => widget.onSelected != null;

  TabController _controller(BuildContext context) =>
      _own ?? AppTabController.of(context);

  @override
  void initState() {
    super.initState();
    if (_controlled) _own = _create();
  }

  /// The controller of the enclosing [AppTabController] that the strip follows
  /// (when there is no [AppTabBar.onSelected]): the node of the current tab
  /// holds the focus of the strip in the semantics tree ([_tabNode]).
  TabController? _followed;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _duration = DsMotion.of(context, DsDuration.tab);
    _own?._duration = _duration;
    final c = _controlled ? null : AppTabController.maybeOf(context);
    if (c == _followed) return;
    _followed?.removeListener(_onTabChanged);
    _followed = c?..addListener(_onTabChanged);
  }

  int? _shownIndex;

  void _onTabChanged() {
    final index = _followed?.index;
    if (index == _shownIndex || !mounted) return;
    setState(() => _shownIndex = index);
  }

  _DsTabController _create() => _DsTabController(
    length: widget.tabs.length,
    initialIndex: _index,
    duration: _duration,
    vsync: this,
  );

  int get _index => widget.tabs.isEmpty
      ? 0
      : (widget.selected ?? 0).clamp(0, widget.tabs.length - 1);

  @override
  void didUpdateWidget(AppTabBar old) {
    super.didUpdateWidget(old);
    if (!_controlled) {
      _own?.dispose();
      _own = null;
      return;
    }
    final own = _own;
    if (own == null || own.length != widget.tabs.length) {
      own?.dispose();
      _own = _create();
    } else if (own.index != _index) {
      // The page chose another tab (a key, a command): the line moves to it
      // as after a click.
      own.animateTo(_index);
    }
  }

  @override
  void dispose() {
    _followed?.removeListener(_onTabChanged);
    _own?.dispose();
    _ownFocus?.dispose();
    super.dispose();
  }

  /// A click on a tab (or the tap action of the semantics tree) moves the
  /// keyboard to the strip, where ← / → would leave it: Ins on a strip of table
  /// parts adds a row, Tab goes into the shown tab, Ctrl+S and Esc reach the
  /// form. Otherwise a click would move the focus out of the field to nowhere
  /// (a mouse click outside a text field unfocuses it), and the form keys would
  /// stop working until a click in a table. The focus moves before the tab
  /// changes, so the owner sees it on the strip, not in the old table.
  void _tap(BuildContext context, int i) {
    _focus.requestFocus();
    _select(context, i);
  }

  void _select(BuildContext context, int i) {
    if (_controlled) {
      widget.onSelected!(i);
    } else {
      _controller(context).animateTo(i);
    }
  }

  KeyEventResult _onKey(BuildContext context, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isMetaPressed) return KeyEventResult.ignored;
    final n = widget.tabs.length;
    if (n == 0) return KeyEventResult.ignored;
    final current = _controlled ? widget.selected : _controller(context).index;
    final prev = ((current ?? 0) - 1).clamp(0, n - 1);
    final next = ((current ?? -1) + 1).clamp(0, n - 1);
    // Ctrl+PgUp / PgDn, and Alt+PgUp / PgDn, which a browser passes to the page
    // ([TabKeys.previousAlt]); Alt with any other key is not for the strip.
    final page =
        event.logicalKey == LogicalKeyboardKey.pageUp ||
        event.logicalKey == LogicalKeyboardKey.pageDown;
    if (keyboard.isAltPressed && !page) return KeyEventResult.ignored;
    final int? to = keyboard.isControlPressed || keyboard.isAltPressed
        ? switch (event.logicalKey) {
            LogicalKeyboardKey.pageUp => prev,
            LogicalKeyboardKey.pageDown => next,
            _ => null,
          }
        : switch (event.logicalKey) {
            LogicalKeyboardKey.arrowLeft => prev,
            LogicalKeyboardKey.arrowRight => next,
            LogicalKeyboardKey.home => 0,
            LogicalKeyboardKey.end => n - 1,
            _ => null,
          };
    if (to == null) return KeyEventResult.ignored;
    if (to != current) _select(context, to);
    return KeyEventResult.handled;
  }

  /// The semantics node of a tab: `tab:<key>` with a text key. The strip is one
  /// Tab stop, and its focus belongs to the [current] tab: the node of that tab
  /// is the focusable one and reports when the strip is focused. A screen
  /// reader then reads the tab, and on the web the DOM focus is on the element
  /// with the identifier, not on a nameless node of the strip («the step opens
  /// with the focus on the page»).
  Widget _tabNode(AppTab tab, {required bool current, required Widget child}) {
    final id = keyedId('tab', tab.key);
    if (!current) return withSemanticsId(id, child);
    return Semantics(
      identifier: id,
      container: true,
      focusable: true,
      focused: _focused,
      onFocus: _focus.requestFocus,
      child: child,
    );
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final none = _controlled && widget.selected == null;
    // The shown tab, which holds the focus of the strip in the semantics tree
    // (see the `Focus` below).
    final current = none || widget.tabs.isEmpty
        ? null
        : (_controlled ? _index : _controller(context).index);
    final barHeight = widget.dense ? AppTabBar.denseHeight : AppTabBar.height;
    final tabHeight = barHeight;
    final bar = TabBar(
      controller: _controller(context),
      isScrollable: true,
      tabAlignment: TabAlignment.start,
      indicatorWeight: 0,
      indicatorPadding: EdgeInsets.zero,
      dividerHeight: 0,
      labelPadding: const EdgeInsets.symmetric(horizontal: _TabLabel.padding),
      labelColor: none ? scheme.onSurfaceVariant : null,
      // The current tab is a tile with a mark. It slides to the tab chosen, evenly, without stretching on its way.
      indicatorSize: TabBarIndicatorSize.tab,
      indicatorAnimation: TabIndicatorAnimation.linear,
      indicator: none
          ? const BoxDecoration()
          : TabTileDecoration(
              fill: scheme.secondaryContainer,
              ink: scheme.onSurface,
              radius: DsShape.of(context).radiusControl,
              mark: DsShape.of(context).outlined,
              // The focused strip rings its current tab: the only focus ring of
              // a strip that is a single Tab stop.
              focused: _focused,
            ),
      onTap: (i) => _tap(context, i),
      onHover: (on, i) {
        final to = on ? i : (_hovered == i ? null : _hovered);
        if (to != _hovered) setState(() => _hovered = to);
      },
      tabs: [
        for (final (i, t) in widget.tabs.indexed)
          _tabNode(
            t,
            current: i == current,
            child: Tab(
              key: t.key,
              height: tabHeight,
              child: _TabLabel(
                tab: t,
                hovered: i == _hovered && i != current,
                height: tabHeight,
              ),
            ),
          ),
      ],
    );
    final strip = SizedBox(
      height: barHeight,
      child: Row(
        children: [
          ?widget.leading,
          if (widget.inset > 0) SizedBox(width: widget.inset),
          Expanded(
            child: Focus(
              focusNode: _focus,
              // The current tab reports the focus of the strip ([_tabNode]);
              // a strip without one reports it itself.
              includeSemantics: current == null,
              onFocusChange: (f) => setState(() => _focused = f),
              onKeyEvent: (_, e) => _onKey(context, e),
              // The tabs themselves are not Tab stops: the strip is one.
              child: ExcludeFocus(
                child: NotificationListener<ScrollMetricsNotification>(
                  onNotification: _onMetrics,
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: bar,
                  ),
                ),
              ),
            ),
          ),
          // Not a Tab stop, since the keys of the strip reach every tab.
          if (_overflow && widget.tabs.isNotEmpty)
            ExcludeFocus(child: _more(context, current)),
          ...widget.trailing,
        ],
      ),
    );
    if (widget.inset == 0) return strip;
    // The strip of a page: what is under it starts with some room.
    return Padding(
      padding: const EdgeInsets.only(bottom: DsSpace.md),
      child: strip,
    );
  }
}

/// The current tab of a strip: a tile under its name. A theme drawn with lines
/// puts the mark of the current thing ([mark], the «риска» of a field and of the
/// selected row) at its start. With the keyboard on the strip ([focused]) an ink
/// line goes round it.
class TabTileDecoration extends Decoration {
  const TabTileDecoration({
    required this.fill,
    required this.ink,
    required this.radius,
    this.mark = true,
    this.focused = false,
  });

  final Color fill;
  final Color ink;
  final double radius;
  final bool mark;
  final bool focused;

  /// The room over and under the tile in the strip.
  static const double inset = DsSpace.xs;

  @override
  BoxPainter createBoxPainter([VoidCallback? onChanged]) =>
      _TabTilePainter(this);

  @override
  bool operator ==(Object other) =>
      other is TabTileDecoration &&
      other.fill == fill &&
      other.ink == ink &&
      other.radius == radius &&
      other.mark == mark &&
      other.focused == focused;

  @override
  int get hashCode => Object.hash(fill, ink, radius, mark, focused);
}

class _TabTilePainter extends BoxPainter {
  _TabTilePainter(this.look);

  final TabTileDecoration look;

  @override
  void paint(Canvas canvas, Offset offset, ImageConfiguration configuration) {
    final rect = offset & configuration.size!;
    final tile = RRect.fromRectAndRadius(
      Rect.fromLTRB(
        rect.left,
        rect.top + TabTileDecoration.inset,
        rect.right,
        rect.bottom - TabTileDecoration.inset,
      ),
      Radius.circular(look.radius),
    );
    canvas.drawRRect(tile, Paint()..color = look.fill);
    if (look.focused) {
      canvas.drawRRect(
        tile.deflate(DsLine.block / 2),
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = DsLine.block
          ..color = look.ink,
      );
    }
    if (!look.mark) return;
    canvas.drawRRect(
      DsFieldMark.at(
        tile.outerRect,
        inset: DsSpace.md,
        rtl: configuration.textDirection == TextDirection.rtl,
      ),
      Paint()..color = look.ink,
    );
  }
}

class _TabLabel extends StatelessWidget {
  const _TabLabel({
    required this.tab,
    required this.hovered,
    required this.height,
  });

  final AppTab tab;

  /// Under the mouse and not the current tab: a light fill over the whole tab
  /// (padding included) and the label in the text colour of the surface, a
  /// little darker than on the other tabs that are not current. The ink of
  /// `TabBar` cannot do this: its overlay does not know which tab is asking,
  /// and a highlight keeps the opacity it was created with.
  final bool hovered;

  /// The height of the tab; the fill covers all of it.
  final double height;

  /// The horizontal padding `TabBar` puts around the label
  /// (`AppTabBar`'s `labelPadding`): the fill reaches over it.
  static const padding = DsSpace.lg;

  @override
  Widget build(BuildContext context) {
    Widget label = Text(
      tab.text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: hovered
          ? TextStyle(color: Theme.of(context).colorScheme.onSurface)
          : null,
    );
    if (tab.icon case final icon?) {
      label = Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(
            icon,
            size: DsSize.iconSm,
            color: hovered ? Theme.of(context).colorScheme.onSurface : null,
          ),
          const SizedBox(width: DsSpace.sm),
          Flexible(child: label),
        ],
      );
    }
    if (tab.tooltip case final tip?) {
      label = Tooltip(message: tip, child: label);
    }
    if (!hovered) return label;
    return SizedBox(
      height: height,
      child: Stack(
        clipBehavior: Clip.none,
        alignment: AlignmentDirectional.center,
        children: [
          Positioned(
            left: -padding,
            right: -padding,
            top: TabTileDecoration.inset,
            bottom: TabTileDecoration.inset,
            child: DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(
                  DsShape.of(context).radiusControl,
                ),
                color: Theme.of(context).colorScheme.onSurface
                    .withValues(alpha: DsHover.opacity),
              ),
            ),
          ),
          label,
        ],
      ),
    );
  }
}

/// The content of the shown tab. It changes at once: only the index tab of the
/// strip moves ([DsDuration.tab]), the content neither slides nor fades, so the
/// eye reads it from the first frame, and the keys, the focus and a field being
/// typed into wait for nothing.
///
/// [AppTabView] uses it; a page with a controlled strip ([AppTabBar.selected])
/// wraps its shown content in it: `AppTabSwitch(index: selected, child: …)`.
///
/// A tab switched while the keyboard was in the content of the old one
/// (Ctrl+PgDn / Alt+PgDn from a table) takes the keyboard with it: the focus
/// goes to the first stop of the new content in the next frame, as in
/// [AppTabView], because the old content is gone, and the focus with it.
class AppTabSwitch extends StatefulWidget {
  const AppTabSwitch({super.key, required this.index, required this.child});

  /// The shown tab, or `null` for none (a collapsed panel).
  final int? index;
  final Widget child;

  @override
  State<AppTabSwitch> createState() => _AppTabSwitchState();
}

class _AppTabSwitchState extends State<AppTabSwitch>
    with SingleTickerProviderStateMixin {
  /// The time a content that loads has to show its first stop, for the keyboard
  /// that follows the tab.
  late final _wait = AnimationController(vsync: this, value: 1);

  /// The content: whether the keyboard is in it when the tab switches.
  final _area = FocusNode(
    debugLabel: 'tab-switch',
    canRequestFocus: false,
    skipTraversal: true,
  );

  @override
  void didUpdateWidget(AppTabSwitch old) {
    super.didUpdateWidget(old);
    final (from, to) = (old.index, widget.index);
    if (from == to) return;
    if (_area.hasFocus) {
      _follow = true;
      // Runs after the focus that the page itself requests in this frame is
      // applied (a microtask): the report builder moves the keyboard into the
      // «Поля» tree itself, and it stays there.
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => scheduleMicrotask(_enter),
      );
    }
    if (from == null || to == null) return;
    _wait.duration = DsMotion.of(context, DsDuration.tab);
    _wait.forward(from: 0).then((_) {
      if (_follow) _enter(last: true);
    });
  }

  /// The keyboard was in the old content and has not reached the new one.
  bool _follow = false;

  void _enter({bool last = false}) {
    if (!mounted || !_follow) return;
    if (_area.hasFocus) {
      _follow = false;
      return;
    }
    final stop = _area.traversalDescendants.firstOrNull;
    if (stop != null || last || !_wait.isAnimating) _follow = false;
    stop?.requestFocus();
  }

  @override
  void dispose() {
    _area.dispose();
    _wait.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _area,
    child: KeyedSubtree(key: ValueKey(widget.index), child: widget.child),
  );
}

/// The content of the tabs of an [AppTabController]: the current tab's entry in
/// [children], switched in an [AppTabSwitch]. There is no swiping: a desktop program switches tabs by click and keys, and a swipe
/// would steal the horizontal drag of a grid. Ctrl+PgUp / Ctrl+PgDn (Alt+PgUp /
/// Alt+PgDn) inside the content switch tabs ([TabKeys]).
///
/// A tab switched while the keyboard is in the content of the previous tab
/// takes the keyboard with it: in the next frame the focus goes to the first
/// field of the shown tab (or to the content itself, for a tab without fields). Otherwise the focused field would keep its
/// tab alive off screen, so Ins would add a row to the hidden tab and Tab would
/// continue from there.
class AppTabView extends StatefulWidget {
  const AppTabView({super.key, required this.children});

  final List<Widget> children;

  /// Registers [check] to be asked before the tab that holds [context] is
  /// switched away, by a click, the keys of the strip, «Усі вкладки» or the
  /// page. The view builds only the shown tab, so a part of a tab that holds
  /// typed data (`UnsavedGuard`) asks here, as it asks before its page is left.
  /// [check] returns `false` to keep the tab. Returns a function that removes
  /// [check], or `null` if [context] is in no tab of an [AppTabView]. It is
  /// called from `didChangeDependencies`, so a new controller calls it again.
  static VoidCallback? guardLeave(
    BuildContext context,
    FutureOr<bool> Function() check,
  ) {
    context.dependOnInheritedWidgetOfExactType<_TabPage>();
    // Every enclosing tab: switching a tab of an outer view takes the inner one
    // with it.
    final controllers = <_DsTabController>[];
    context.visitAncestorElements((element) {
      final w = element.widget;
      if (w is _TabPage) {
        if (w.controller case final _DsTabController c) controllers.add(c);
      }
      return true;
    });
    if (controllers.isEmpty) return null;
    for (final c in controllers) {
      c._leaving.add(check);
    }
    return () {
      for (final c in controllers) {
        c._leaving.remove(check);
      }
    };
  }

  @override
  State<AppTabView> createState() => _AppTabViewState();
}

/// The shown tab of an [AppTabView], for [AppTabView.guardLeave].
class _TabPage extends InheritedWidget {
  const _TabPage({required this.controller, required super.child});

  final TabController controller;

  @override
  bool updateShouldNotify(_TabPage old) => controller != old.controller;
}

class _AppTabViewState extends State<AppTabView> {
  TabController? _controller;
  int _shown = 0;

  /// The content: the focus waits here while the new tab is built.
  final _view = FocusNode(debugLabel: 'tab-view', skipTraversal: true);
  final _pages = <FocusNode>[];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final c = AppTabController.of(context);
    if (c == _controller) return;
    _controller?.removeListener(_onTab);
    _controller = c..addListener(_onTab);
    _shown = c.index;
  }

  @override
  void dispose() {
    _controller?.removeListener(_onTab);
    _view.dispose();
    for (final n in _pages) {
      n.dispose();
    }
    super.dispose();
  }

  FocusNode _page(int i) {
    while (_pages.length <= i) {
      _pages.add(
        FocusNode(
          debugLabel: 'tab-page ${_pages.length}',
          canRequestFocus: false,
          skipTraversal: true,
        ),
      );
    }
    return _pages[i];
  }

  /// The tab the keyboard moves into once it has a focus stop: its content may
  /// still be loading in the first frame.
  int? _focusTo;

  void _onTab() {
    final c = _controller!;
    if (!mounted) return;
    if (c.index != _shown) {
      // The keyboard was in the previous tab (not on the strip): it leaves the
      // old tab now and enters the new one once that is built.
      final follow = _view.hasFocus;
      if (follow) _view.requestFocus();
      setState(() => _shown = c.index);
      _focusTo = follow ? _shown : null;
    }
    // The focus moves in the next frame, and again when the motion ends
    // (content that loads has its fields by then).
    if (_focusTo == null) return;
    // Runs after the focus that the page itself requests in this frame is
    // applied (a microtask): a page that puts the keyboard somewhere keeps it
    // there.
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => scheduleMicrotask(_enter),
    );
  }

  void _enter() {
    final to = _focusTo;
    if (!mounted || to == null || to != _shown) return;
    if (!_view.hasPrimaryFocus) {
      _focusTo = null;
      return;
    }
    final stop = _page(to).traversalDescendants.firstOrNull;
    if (stop != null) {
      _focusTo = null;
      stop.requestFocus();
    } else if (!(_controller?.indexIsChanging ?? false)) {
      _focusTo = null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final n = widget.children.length;
    final i = n == 0 ? 0 : _shown.clamp(0, n - 1);
    return TabKeys(
      child: Focus(
        focusNode: _view,
        child: SizedBox.expand(
          child: n == 0
              ? null
              : AppTabSwitch(
                  index: i,
                  child: _TabPage(
                    controller: _controller!,
                    child: Focus(
                      focusNode: _page(i),
                      child: widget.children[i],
                    ),
                  ),
                ),
        ),
      ),
    );
  }
}
