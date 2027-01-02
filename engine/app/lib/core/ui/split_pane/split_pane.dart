import 'dart:math' as math;

import 'package:flutter/gestures.dart' show DragStartBehavior;
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../ui_prefs.dart';
import '../actions/app_commands.dart';
import '../ds/tokens/ds_shape.dart';
import '../ds/tokens/ds_tokens.dart';
import '../input_mode/input_mode.dart';
import '../tab_order.dart';

/// Stored state of a [SplitPane]: the share of the second pane and whether
/// it is collapsed. `ui.prefs` key `split.<id>`, value `{"f": 0.32, "c":
/// false}`.
@immutable
class SplitPrefs {
  const SplitPrefs({required this.fraction, required this.collapsed});

  final double fraction;
  final bool collapsed;

  Map<String, Object?> toJson() => {
    'f': double.parse(fraction.toStringAsFixed(3)),
    'c': collapsed,
  };

  static SplitPrefs? fromJson(Object? json) {
    if (json is! Map) return null;
    final f = json['f'];
    final c = json['c'];
    if (f is! num || !f.isFinite) return null;
    return SplitPrefs(
      fraction: f.toDouble().clamp(0.0, 1.0),
      collapsed: c == true,
    );
  }

  /// The stored state of the divider [id], `null` when nothing is stored.
  static SplitPrefs? read(WidgetRef ref, String id) => fromJson(
    ref.read(layoutPrefsProvider.notifier).get(UiPrefKeys.split(id)),
  );
}

/// Two panes with a draggable divider (the 1C «роздільник форми»).
///
/// - The divider is 6 px; dragging it changes the share of the second pane, and
///   a double click collapses or expands the second pane (only its
///   [secondHeader] stays visible). Dragging the second pane almost to nothing
///   collapses it.
/// - Keyboard, with the divider focused (click it): ↑/↓ (←/→ for
///   [Axis.horizontal]), also with Alt+Shift, move it by 5 %; Enter or Space
///   collapses / expands.
/// - The **share** (0..1) is stored, not pixels, so the layout survives a
///   window resize; [minFirst] and [minSecond] apply on every layout. When the
///   window is too small for both, the second pane is collapsed automatically
///   (not stored).
/// - It is stored in `ui.prefs` as `split.<id>` (and cached in the browser), so
///   the divider is where the user left it after a reload and in every form
///   with the same [id].
/// - A finger (`InputMode.touch`) drags the divider by a band [touchSlop] wider
///   on each side than the visible line (the divider itself stays 6 px); a
///   double tap collapses it. On a phone (`DsBreakpoint.phone`) the panes are
///   stacked: [Axis.horizontal] lays out as [Axis.vertical], with the same
///   share.
/// - The second pane folds back to its header and opens again smoothly: its
///   size animates over [DsDuration.collapse] / [DsDuration.expand] on
///   [DsMotion.standard], its content fades, and the first pane grows and
///   shrinks with it, so nothing jumps. The content is laid out once at its
///   full size and revealed, not squeezed. A drag, a window too small for both
///   panes and a state restored from the database apply immediately, as does
///   everything when system animations are off ([DsMotion.of]). The keys never
///   wait for the animation.
class SplitPane extends ConsumerStatefulWidget {
  const SplitPane({
    super.key,
    required this.id,
    required this.first,
    required this.second,
    this.axis = Axis.vertical,
    this.initialSecond = 0.32,
    this.minFirst = 160,
    this.minSecond = 96,
    this.collapsible = true,
    this.initialCollapsed = false,
    this.secondHeader,
    this.collapsed,
    this.onCollapsedChanged,
  }) : assert(initialSecond >= 0 && initialSecond <= 1);

  /// Key of the stored state: `'docForm.bottom'`, `'closing.diag'`, …
  final String id;

  /// [Axis.vertical]: [first] on top, [second] below; [Axis.horizontal]:
  /// [first] on the left, [second] on the right.
  final Axis axis;
  final Widget first;
  final Widget second;

  /// Share of the second pane when nothing is stored.
  final double initialSecond;

  /// Minimum size of the first pane, px (a table keeps ~4 rows).
  final double minFirst;

  /// Minimum size of the second pane with its header, px.
  final double minSecond;

  /// Whether the second pane can be collapsed to its header.
  final bool collapsible;

  /// Whether the second pane starts folded to its header when nothing is
  /// stored: a pane with nothing to show at first (the entries of a document of
  /// a type that has none) gives its height to the first. The user's own
  /// choice, once made, is kept as usual.
  final bool initialCollapsed;

  /// Header of the second pane, visible also when it is collapsed.
  final Widget? secondHeader;

  /// Controlled collapsed state; if `null`, the pane keeps its own state,
  /// restored from `ui.prefs`. Read the stored one with [SplitPrefs.read].
  final bool? collapsed;

  /// Called when the user collapses or expands the second pane.
  final ValueChanged<bool>? onCollapsedChanged;

  static const dividerSize = 6.0;

  /// How far beyond each side of the divider a finger still grabs it.
  static const touchSlop = DsSpace.md;

  @override
  ConsumerState<SplitPane> createState() => SplitPaneState();
}

class SplitPaneState extends ConsumerState<SplitPane>
    with SingleTickerProviderStateMixin {
  late double _fraction;
  late bool _collapsed;

  /// How open the second pane is: `0` is folded to its header, `1` is open
  /// ([SplitPane] «smoothly»).
  late final AnimationController _reveal;
  late final CurvedAnimation _revealCurve;

  /// The header of the second pane: a folding pane comes to rest at its height.
  final _headerKey = GlobalKey(debugLabel: 'SplitPane header');

  /// Set when the user moves or toggles the divider in this session, so a value
  /// restored later from the database does not override it.
  bool _touched = false;

  /// For the controlled state ([SplitPane.collapsed]): whether the change the
  /// pane asked the owner for animates when the owner applies it; a drag asks
  /// for no animation ([setCollapsed] `animate: false`).
  bool _animateAsked = true;
  bool _hover = false;
  bool _dragging = false;
  final _dividerFocus = FocusNode(
    debugLabel: 'SplitPane divider',
    skipTraversal: true,
  );

  /// The smallest first pane left when the user has opened the second one
  /// ([_openedTight]).
  static const double _hardFirst = 160;

  /// Size of the area of both panes without the divider (last layout).
  double _available = 0;

  String get _key => UiPrefKeys.split(widget.id);

  /// Share of the second pane (0..1).
  double get fraction => _fraction;

  /// Whether the second pane is collapsed (as asked; the pane may also be
  /// collapsed automatically when the window is too small).
  bool get collapsed => widget.collapsed ?? _collapsed;

  /// Whether the second pane is folded now: as requested ([collapsed]), or
  /// because the window is too low for both minimums (unless the user opened it
  /// there).
  bool get shownCollapsed => collapsed || _squeezed;

  /// The window was too low for [SplitPane.minFirst] and
  /// [SplitPane.minSecond] in the last layout and folded the second pane.
  bool _squeezed = false;

  /// Set when the user opens the second pane while the window has folded it: it
  /// stays at [SplitPane.minSecond] and the first pane gives way. The minimum
  /// height of the first is a budget, not a lock (the entries of a document
  /// stay at hand at 1280×700). Folding the pane again forgets this.
  bool _openedTight = false;

  @override
  void initState() {
    super.initState();
    final stored = SplitPrefs.fromJson(
      ref.read(layoutPrefsProvider.notifier).get(_key),
    );
    _fraction = stored?.fraction ?? widget.initialSecond;
    _collapsed =
        (stored?.collapsed ?? widget.initialCollapsed) && widget.collapsible;
    _reveal = AnimationController(vsync: this, value: collapsed ? 0 : 1);
    _revealCurve = CurvedAnimation(
      parent: _reveal,
      curve: DsMotion.standard,
      reverseCurve: DsMotion.standardReverse,
    );
  }

  /// Opens or folds the second pane according to [collapsedNow]: smoothly, or
  /// immediately if [animate] is false (a drag, a restored state, another
  /// divider).
  void _show(bool collapsedNow, {bool animate = true}) {
    final target = collapsedNow ? 0.0 : 1.0;
    if (!animate) {
      _reveal.value = target;
      return;
    }
    _reveal
      ..duration = DsMotion.of(context, DsDuration.expand)
      ..reverseDuration = DsMotion.of(context, DsDuration.collapse);
    if (collapsedNow) {
      _reveal.reverse();
    } else {
      _reveal.forward();
    }
  }

  @override
  void didUpdateWidget(SplitPane oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.id != widget.id) {
      final stored = SplitPrefs.fromJson(
        ref.read(layoutPrefsProvider.notifier).get(_key),
      );
      _fraction = stored?.fraction ?? widget.initialSecond;
      _collapsed =
          (stored?.collapsed ?? widget.initialCollapsed) && widget.collapsible;
      _touched = false;
      _show(collapsed, animate: false);
    } else if (widget.collapsed != null &&
        oldWidget.collapsed != widget.collapsed) {
      _collapsed = widget.collapsed!;
      _show(_collapsed, animate: _animateAsked);
      _animateAsked = true;
      // Not during build: the provider must not change while widgets build.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _save();
      });
    }
  }

  @override
  void dispose() {
    _revealCurve.dispose();
    _reveal.dispose();
    _dividerFocus.dispose();
    super.dispose();
  }

  void _save() => ref
      .read(layoutPrefsProvider.notifier)
      .set(
        _key,
        SplitPrefs(fraction: _fraction, collapsed: collapsed).toJson(),
      );

  /// Collapses or expands the second pane (stored), smoothly unless not
  /// [animate].
  void setCollapsed(bool value, {bool animate = true}) {
    if (!widget.collapsible && value) return;
    if (!value && _squeezed) {
      // The user opened the pane in a window too low for both, so it stays at
      // its minimum.
      setState(() => _openedTight = true);
      _show(false, animate: animate);
      if (!collapsed) {
        widget.onCollapsedChanged?.call(false);
        return;
      }
    }
    if (value) _openedTight = false;
    if (value == collapsed) return;
    _touched = true;
    if (widget.collapsed == null) {
      _show(value, animate: animate);
      setState(() => _collapsed = value);
      _save();
    } else {
      // Controlled: the owner rebuilds us with the new value, which
      // didUpdateWidget then stores (it moves as requested: a drag applies
      // immediately).
      _collapsed = value;
      _animateAsked = animate;
    }
    widget.onCollapsedChanged?.call(value);
  }

  void toggleCollapsed() => setCollapsed(!collapsed);

  /// Sets the share of the second pane (expands it) and stores it.
  void setFraction(double value) {
    _touched = true;
    setState(() => _fraction = value.clamp(0.0, 1.0));
    if (collapsed) {
      setCollapsed(false);
    } else {
      _save();
    }
  }

  /// The axis of the last layout: [SplitPane.axis], vertical on a phone.
  Axis _axis = Axis.vertical;

  bool get _vertical => _axis == Axis.vertical;

  /// Clamps the size of the second pane to the minimums.
  double _secondSize(double available, double fraction) {
    final max = math.max(widget.minSecond, available - widget.minFirst);
    return (fraction * available).clamp(widget.minSecond, max);
  }

  /// Where the divider starts in the last layout; `null` if collapsed.
  double? _dividerAt;

  /// How far from the divider's centre the drag grabbed it (a finger grabs the
  /// band beside the line), so the divider does not jump to the finger.
  double _grab = 0;

  void _onDragStart(DragStartDetails d) {
    final box = context.findRenderObject() as RenderBox?;
    final at = _dividerAt;
    if (box != null && at != null) {
      final local = box.globalToLocal(d.globalPosition);
      _grab =
          (_vertical ? local.dy : local.dx) - (at + SplitPane.dividerSize / 2);
    } else {
      _grab = 0;
    }
    _touched = true;
    setState(() => _dragging = true);
    _dividerFocus.requestFocus();
  }

  void _onDragUpdate(DragUpdateDetails d) {
    final box = context.findRenderObject() as RenderBox?;
    if (box == null || _available <= 0) return;
    final local = box.globalToLocal(d.globalPosition);
    final pos = (_vertical ? local.dy : local.dx) - _grab;
    final second = _available - (pos - SplitPane.dividerSize / 2);
    if (widget.collapsible && second < widget.minSecond / 2) {
      if (!collapsed) setCollapsed(true, animate: false);
      return;
    }
    final clamped = _secondSize(_available, second / _available);
    setState(() => _fraction = clamped / _available);
    // The pane follows the finger, it does not unfold on its own.
    if (collapsed) setCollapsed(false, animate: false);
  }

  void _onDragEnd([DragEndDetails? _]) {
    setState(() => _dragging = false);
    _save();
  }

  KeyEventResult _onDividerKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final grow = _vertical
        ? LogicalKeyboardKey.arrowUp
        : LogicalKeyboardKey.arrowLeft;
    final shrink = _vertical
        ? LogicalKeyboardKey.arrowDown
        : LogicalKeyboardKey.arrowRight;
    if (key == grow || key == shrink) {
      final step = key == grow ? 0.05 : -0.05;
      final base = collapsed ? 0.0 : _fraction;
      final next = base + step;
      if (widget.collapsible && next <= 0) {
        setCollapsed(true);
      } else {
        final size = _available <= 0
            ? next
            : _secondSize(_available, next) / _available;
        setFraction(size);
      }
      return KeyEventResult.handled;
    }
    if ((key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter ||
            key == LogicalKeyboardKey.space) &&
        widget.collapsible) {
      toggleCollapsed();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    // A value restored from the database after startup (the shell applies
    // `ui.prefs.get`) moves the divider unless the user already has.
    ref.listen(layoutPrefsProvider.select((m) => m[_key]), (_, next) {
      if (_touched) return;
      final stored = SplitPrefs.fromJson(next);
      if (stored == null) return;
      setState(() {
        _fraction = stored.fraction;
        if (widget.collapsed == null) {
          _collapsed = stored.collapsed && widget.collapsible;
          _show(_collapsed, animate: false);
        }
      });
    });
    // Tab goes through the first pane, then the divider, then the second pane,
    // not by the geometry of the nodes. A pane that scrolls (the header of a
    // document taller than its pane) is a group as tall as its content, so it
    // would share a band with the second pane, and the reading order would then
    // put first the pane that starts further left: the postings panel, before
    // the fields of the header (Tab in a saved «Лікарняний» at 1280×700 would
    // go «←» → «Провести» of the panel and on to the menu).
    final first = TabOrder.part(0, widget.first);
    final secondHeader = switch (widget.secondHeader) {
      final h? => TabOrder.part(2, h),
      null => null,
    };
    final secondPane = TabOrder.part(2, widget.second);
    // A phone has no width for two panes side by side.
    _axis = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width)
        ? Axis.vertical
        : widget.axis;
    final touch = InputModeScope.of(context) == InputMode.touch;
    return ListenableBuilder(
      listenable: _reveal,
      builder: (context, _) => _layout(first, secondHeader, secondPane, touch),
    );
  }

  /// The height of the second pane's header as last laid out; `0` before the
  /// first layout.
  double get _headerExtent {
    final box = _headerKey.currentContext?.findRenderObject();
    return box is RenderBox && box.hasSize ? box.size.height : 0;
  }

  Widget _layout(
    Widget first,
    Widget? secondHeader,
    Widget secondPane,
    bool touch,
  ) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final total = _vertical ? constraints.maxHeight : constraints.maxWidth;
        if (!total.isFinite) {
          // Unbounded (inside a scroll view): no divider makes sense.
          return TabOrder.group(
            Flex(
              direction: _axis,
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [first, ?secondHeader, secondPane],
            ),
          );
        }
        final available = math.max(0.0, total - SplitPane.dividerSize);
        _available = available;
        // A window too low for both minimums folds the second pane, unless the
        // user opened it (then the first shrinks, down to a size that still
        // shows something of it).
        final tooSmall =
            available < widget.minFirst + widget.minSecond &&
            (!_openedTight || available < _hardFirst + widget.minSecond);
        _squeezed = tooSmall;
        final isCollapsed = widget.collapsible && (collapsed || tooSmall);
        // Folded and at rest: the header alone. While it opens or folds,
        // the pane is there, revealed by its size.
        final folded =
            widget.collapsible &&
            (tooSmall || _reveal.status == AnimationStatus.dismissed);
        final divider = TabOrder.part(1, _divider(context, isCollapsed));
        final header = switch (secondHeader) {
          final h? => KeyedSubtree(key: _headerKey, child: h),
          null => null,
        };
        final Widget second;
        double? firstSize;
        if (folded) {
          second = _vertical
              ? ClipRect(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [?header],
                  ),
                )
              : const SizedBox.shrink();
        } else {
          final full = math.min(available, _secondSize(available, _fraction));
          // The range of the motion: from the header (from nothing for
          // side-by-side panes) to the full pane.
          final rest = _vertical ? math.min(_headerExtent, full) : 0.0;
          final t = _revealCurve.value;
          final shown = rest + (full - rest) * t;
          firstSize = math.max(0.0, available - shown);
          second = SizedBox(
            height: _vertical ? shown : null,
            width: _vertical ? null : shown,
            child: ClipRect(
              child: OverflowBox(
                alignment: AlignmentDirectional.topStart,
                minHeight: _vertical ? full : null,
                maxHeight: _vertical ? full : null,
                minWidth: _vertical ? null : full,
                maxWidth: _vertical ? null : full,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    ?header,
                    Expanded(
                      // Folding: the pane no longer takes the keyboard.
                      child: ExcludeFocus(
                        excluding: _reveal.status == AnimationStatus.reverse,
                        child: FadeTransition(
                          opacity: _revealCurve,
                          child: secondPane,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          );
        }
        _dividerAt = firstSize;
        // The tree is the same folded or open, so the first pane keeps its
        // state (and its place) while the second one moves.
        final panes = TabOrder.group(
          Flex(
            direction: _axis,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(child: ClipRect(child: first)),
              divider,
              second,
            ],
          ),
        );
        // A finger is wider than the line, so a band around it drags it too,
        // while the panes under the band still get their taps. The panes keep
        // their place in the tree (and their state) when the mode changes.
        final at = math.max(0.0, (firstSize ?? 0) - SplitPane.touchSlop);
        const band = SplitPane.dividerSize + 2 * SplitPane.touchSlop;
        return Stack(
          children: [
            Positioned.fill(child: panes),
            if (touch && firstSize != null)
              Positioned(
                left: _vertical ? 0 : at,
                right: _vertical ? 0 : null,
                top: _vertical ? at : 0,
                bottom: _vertical ? null : 0,
                width: _vertical ? null : band,
                height: _vertical ? band : null,
                child: GestureDetector(
                  key: ValueKey('splitGrip.${widget.id}'),
                  behavior: HitTestBehavior.translucent,
                  dragStartBehavior: DragStartBehavior.down,
                  excludeFromSemantics: true,
                  onVerticalDragStart: _vertical ? _onDragStart : null,
                  onVerticalDragUpdate: _vertical ? _onDragUpdate : null,
                  onVerticalDragEnd: _vertical ? _onDragEnd : null,
                  onVerticalDragCancel: _vertical ? _onDragEnd : null,
                  onHorizontalDragStart: _vertical ? null : _onDragStart,
                  onHorizontalDragUpdate: _vertical ? null : _onDragUpdate,
                  onHorizontalDragEnd: _vertical ? null : _onDragEnd,
                  onHorizontalDragCancel: _vertical ? null : _onDragEnd,
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _divider(BuildContext context, bool isCollapsed) {
    final scheme = Theme.of(context).colorScheme;
    return ListenableBuilder(
      listenable: _dividerFocus,
      builder: (context, _) {
        final active = _hover || _dragging || _dividerFocus.hasFocus;
        final line = Container(
          width: _vertical ? null : 1,
          height: _vertical ? 1 : null,
          color: DsShape.of(context).outlined
              ? scheme.outlineVariant
              : Colors.transparent,
        );
        final grip = Container(
          width: _vertical ? 36 : 3,
          height: _vertical ? 3 : 36,
          decoration: BoxDecoration(
            color: active ? scheme.primary : scheme.outline,
            borderRadius: BorderRadius.circular(DsRadius.bar),
          ),
        );
        // A finger taps twice, a mouse clicks twice.
        final twice = AppCommands.byInput(
          context,
          keys: 'Подвійне клацання',
          touch: 'Двічі торкніться',
        );
        final what = isCollapsed ? 'розгорнути' : 'згорнути';
        return Semantics(
          label: _vertical
              ? 'Роздільник: перетягніть, щоб змінити висоту'
              : 'Роздільник: перетягніть, щоб змінити ширину',
          hint: widget.collapsible ? '$twice — $what' : null,
          child: Focus(
            focusNode: _dividerFocus,
            onKeyEvent: _onDividerKey,
            child: MouseRegion(
              cursor: _vertical
                  ? SystemMouseCursors.resizeRow
                  : SystemMouseCursors.resizeColumn,
              onEnter: (_) => setState(() => _hover = true),
              onExit: (_) => setState(() => _hover = false),
              child: Tooltip(
                message: widget.collapsible
                    ? 'Перетягніть роздільник; ${twice.toLowerCase()} — $what'
                    : 'Перетягніть роздільник',
                child: GestureDetector(
                  key: ValueKey('splitDivider.${widget.id}'),
                  behavior: HitTestBehavior.opaque,
                  // The grab is measured from the press ([_grab]).
                  dragStartBehavior: DragStartBehavior.down,
                  onTap: _dividerFocus.requestFocus,
                  onDoubleTap: widget.collapsible ? toggleCollapsed : null,
                  onVerticalDragStart: _vertical ? _onDragStart : null,
                  onVerticalDragUpdate: _vertical ? _onDragUpdate : null,
                  onVerticalDragEnd: _vertical ? _onDragEnd : null,
                  onVerticalDragCancel: _vertical ? _onDragEnd : null,
                  onHorizontalDragStart: _vertical ? null : _onDragStart,
                  onHorizontalDragUpdate: _vertical ? null : _onDragUpdate,
                  onHorizontalDragEnd: _vertical ? null : _onDragEnd,
                  onHorizontalDragCancel: _vertical ? null : _onDragEnd,
                  child: Container(
                    width: _vertical ? null : SplitPane.dividerSize,
                    height: _vertical ? SplitPane.dividerSize : null,
                    color: active
                        ? scheme.primary.withValues(alpha: 0.10)
                        : Colors.transparent,
                    child: Stack(
                      alignment: Alignment.center,
                      children: [
                        Positioned.fill(
                          child: Center(
                            child: SizedBox(
                              width: _vertical ? double.infinity : 1,
                              height: _vertical ? 1 : double.infinity,
                              child: line,
                            ),
                          ),
                        ),
                        grip,
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
