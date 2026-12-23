import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

/// A column of [itemCount] items that lies at its full height in an ancestor's
/// scroll (the single scroll of a phone form, `FormBody.restGrows`) and builds
/// only the items near the visible part of that scroll. It serves the cards of
/// a long table part on a phone (200 cards built at once took ≈ 2,4 s).
///
/// An item is [itemExtent] high unless it says otherwise: every built item
/// reports its height after layout, so the [keep] items, which are always built
/// at their own height (the expanded card of the current row with its editors
/// and the keyboard focus; a card in mid-movement), put the items after them
/// where they really are. An item keeps its element whether it is in [keep] or
/// not, so an expanding card keeps its animation. An item out of reach is an
/// empty box of its extent, and a run of them is one box, so the column has its
/// full height, the scroll its full length, and nothing jumps when an item is
/// built. The reach is the visible part plus [cacheExtent] above and below it;
/// it follows the ancestor's scroll and the column's layout. Without a scroll
/// above it, the column builds every item.
///
/// Each built item is an [IndexedSemantics] with its index, as a `ListView`
/// item is, so a harness and a screen reader find the rows the same way.
class LazyColumn extends StatefulWidget {
  const LazyColumn({
    super.key,
    required this.itemCount,
    required this.itemExtent,
    required this.itemBuilder,
    this.keep = const {},
    this.itemKey,
    this.cacheExtent = defaultCacheExtent,
  });

  final int itemCount;

  /// The height of every item but the [keep] ones.
  final double itemExtent;

  final IndexedWidgetBuilder itemBuilder;

  /// The items that are always built, at their own height.
  final Set<int> keep;

  /// The key of item `i`: with it an item keeps its element (its state, its
  /// animations) when the items before it come and go. `null` uses its index.
  final Key Function(int index)? itemKey;

  /// How far above and below the part in view items are built.
  final double cacheExtent;

  /// The reach beyond the view: about a screen of a phone, so a fling shows
  /// built items.
  static const double defaultCacheExtent = 800;

  @override
  State<LazyColumn> createState() => LazyColumnState();
}

class LazyColumnState extends State<LazyColumn> {
  /// The items currently within reach, `first..last` inclusive; `null` means
  /// every item (no scroll above, or not laid out yet and short).
  (int, int)? _range;

  /// The heights of the built items that are not [LazyColumn.itemExtent]
  /// high, as last laid out (the kept ones, an item in the middle of a
  /// movement).
  final _heights = <int, double>{};

  /// A built item reported its height after its layout.
  void _measured(int index, double height) {
    if ((height - widget.itemExtent).abs() < 0.5) {
      if (_heights.remove(index) != null) _changed = true;
    } else if (_heights[index] != height) {
      _heights[index] = height;
      _changed = true;
    }
  }

  /// A height changed since the reach was last put.
  bool _changed = false;

  ScrollPosition? _position;

  /// The indexes of the items built now (for tests and harnesses).
  Iterable<int> get built sync* {
    for (var i = 0; i < widget.itemCount; i++) {
      if (_builds(i)) yield i;
    }
  }

  bool _builds(int i) {
    final range = _range;
    return widget.keep.contains(i) ||
        range == null ||
        (i >= range.$1 && i <= range.$2);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final position = Scrollable.maybeOf(context)?.position;
    if (!identical(position, _position)) {
      _position?.removeListener(_update);
      _position = position;
      position?.addListener(_update);
    }
    if (_range == null && position != null) {
      // Before the first layout: the items of a window from the top.
      final view = MediaQuery.maybeSizeOf(context)?.height ?? 0;
      final last = ((view + widget.cacheExtent) / widget.itemExtent).ceil();
      _range = (0, last);
    }
  }

  @override
  void dispose() {
    _position?.removeListener(_update);
    super.dispose();
  }

  /// The top of item [i] in the column.
  double _topOf(int i) {
    var top = i * widget.itemExtent;
    for (final MapEntry(key: k, value: h) in _heights.entries) {
      if (k < i) top += h - widget.itemExtent;
    }
    return top;
  }

  /// The item at [y] in the column (clamped to the items).
  int _indexAt(double y) {
    if (widget.itemCount == 0) return 0;
    final sized = _heights.keys.toList()..sort();
    var shift = 0.0;
    for (final k in sized) {
      final top = k * widget.itemExtent + shift;
      if (y < top) break;
      final h = _heights[k]!;
      if (y < top + h) return k;
      shift += h - widget.itemExtent;
    }
    final i = ((y - shift) / widget.itemExtent).floor();
    return i.clamp(0, widget.itemCount - 1);
  }

  /// Measures the kept items and moves the reach to where the ancestor's scroll
  /// currently shows the column.
  void _update() {
    if (!mounted) return;
    final measured = _changed;
    _changed = false;
    // An item that is no longer built goes back to the common height.
    _heights.removeWhere((k, _) => k >= widget.itemCount || !_builds(k));
    final position = _position;
    final box = context.findRenderObject();
    if (position == null ||
        !position.hasContentDimensions ||
        box is! RenderBox ||
        !box.attached ||
        !box.hasSize) {
      return;
    }
    final viewport = RenderAbstractViewport.maybeOf(box);
    if (viewport == null) return;
    // The offset of the scroll at which the top of the column is at the top of
    // the view.
    final top = viewport.getOffsetToReveal(box, 0).offset;
    final from = position.pixels - top - widget.cacheExtent;
    final to =
        position.pixels - top + position.viewportDimension + widget.cacheExtent;
    final range = to < 0 || from > box.size.height
        ? (0, -1)
        : (_indexAt(math.max(0, from)), _indexAt(to));
    if (range != _range || measured) setState(() => _range = range);
  }

  @override
  Widget build(BuildContext context) {
    // After every layout: a kept item may have changed its height, or the
    // column its place.
    WidgetsBinding.instance.addPostFrameCallback((_) => _update());
    final children = <Widget>[];
    var gap = 0.0;
    void closeGap() {
      if (gap > 0) children.add(SizedBox(height: gap));
      gap = 0;
    }

    for (var i = 0; i < widget.itemCount; i++) {
      if (!_builds(i)) {
        gap += widget.itemExtent;
        continue;
      }
      closeGap();
      // One key per index, kept or not: an item that becomes kept (the card
      // that expands) keeps its element and its animations.
      children.add(
        _SizeReporter(
          key: widget.itemKey?.call(i) ?? ValueKey(i),
          onSize: (h) => _measured(i, h),
          child: IndexedSemantics(
            index: i,
            child: widget.itemBuilder(context, i),
          ),
        ),
      );
    }
    closeGap();
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: children,
    );
  }

  /// The top of item [index] in the column, as the items are laid out now
  /// (the kept ones at their measured height).
  double topOf(int index) => _topOf(index);
}

/// Reports the height of [child] after every layout.
class _SizeReporter extends SingleChildRenderObjectWidget {
  const _SizeReporter({super.key, required this.onSize, super.child});

  final ValueChanged<double> onSize;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderSizeReporter(onSize);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderSizeReporter renderObject,
  ) => renderObject.onSize = onSize;
}

class _RenderSizeReporter extends RenderProxyBox {
  _RenderSizeReporter(this.onSize);

  ValueChanged<double> onSize;

  @override
  void performLayout() {
    super.performLayout();
    onSize(size.height);
  }
}
