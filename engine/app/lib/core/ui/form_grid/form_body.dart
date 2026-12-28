import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

import '../ds/ds.dart';
import '../page_frame/compact_window.dart';
import '../tab_order.dart';

/// The body of a generic form in one vertical scroll: the [fields] at their
/// natural height and, under them, the [rest] (the table parts of a document or
/// a catalog card). The [footer] (the comment and totals of a document) stays
/// at the bottom of the pane, outside the scroll.
///
/// * While the fields fit, the rest takes what is left of the pane: a table
///   part stretches down to the footer.
/// * When the fields are taller, nothing is clipped: the body scrolls, and the
///   rest keeps [restMinHeight], reached by scrolling. The footer is always
///   visible, so the totals of a document do not hide below the edge on a
///   laptop.
///
/// This way a form with thirty fields is usable on a laptop, and a short form
/// on a large screen gives its height to the table.
///
/// With [restInSight] (a document: its table parts) the rest is never scrolled
/// out of sight. When the fields are taller than the space above [restInSight],
/// they scroll on their own above the rest, which keeps that height visible, as
/// for the rows of a receipt from a non-resident under two notes and a tall
/// header at 1280×700. While the fields fit (any document on a large window),
/// nothing changes. A pane too low for even a few of the fields
/// ([fieldsInSight]) scrolls as one, as without [restInSight].
///
/// Fields that scroll on their own are never cut across: a [FormUnit] (a row of
/// fields with its hints, a group title with its first row) that the edge of
/// their pane would cut is hidden until it is scrolled into view in full. Each
/// column shows as many whole rows as fit, and the scroll thumb stays visible.
/// Otherwise the pane edge would cut a row in two under the tabs of the table
/// parts: «Роботи виконано з / по» of an act of a civil contract at 1440×810,
/// the hint under «Договір» of a tax invoice. The rows of the two columns of a
/// header do not line up, so a pane that ended under a whole row of both would
/// show only one row of the act at 1280×700, while as many as fit are wanted.
/// The pane ends under the lowest row it shows whole, not at the edge of its
/// room: a hidden row leaves no empty band, and its height goes to the rest
/// («Склад» under two strips beside a panel of a module at 1280×700).
///
/// **On a phone** ([flowsIn]: a phone window, upright or sideways,
/// `CompactWindow`) everything is in one scroll instead: the fields, the rest,
/// the footer and [after] (the postings panel of a document), top to bottom,
/// with no separate panes (no header squeezed into a pane of 150 px). The rest
/// takes the height it wants ([restExtent]: the rows of a table part), never
/// more than the scroll shows less [flowGrip] but at least
/// [restMinHeight]: a long table part scrolls inside its box, and a strip
/// of the form around it is always visible for a finger to scroll the form by.
/// A rest whose rows fit has nothing to scroll inside, so a drag over it
/// scrolls the form. The box of the rest is the same for a grid of rows and a
/// column of cards: both fill it.
class FormBody extends StatefulWidget {
  const FormBody({
    super.key,
    required this.fields,
    this.rest,
    this.restMinHeight = 0,
    this.restInSight,
    this.footer,
    this.restExtent,
    this.restGrows = false,
    this.after,
    this.afterExtent,
    this.onFooterHeight,
  });

  /// Called with the laid-out height of the [footer] when it changes, so the
  /// host sizes the space for the form by its content (the totals of a document
  /// in a currency take three lines, not the one a constant would assume).
  final ValueChanged<double>? onFooterHeight;

  /// The fields of the form (a padded `FormGrid`), at their own height.
  final Widget fields;

  /// What goes under the fields and takes the rest of the pane.
  final Widget? rest;

  /// The least height of [rest].
  final double restMinHeight;

  /// The height of [rest] kept visible above the footer; with `null` the rest
  /// is reached by scrolling when the fields are tall.
  final double? restInSight;

  /// The minimum height of the fields above [restInSight]: two rows of fields,
  /// because a one-row pane would hide a row that a scroll left cut at its
  /// edge, and with it the field just reached. A little over, so that a row
  /// with a group title and a hint comes into sight whole.
  static const double fieldsInSight =
      2 * (DsSize.fieldLabel + DsSize.control + DsSpace.md) + DsSpace.xs;

  /// What sits at the bottom of the pane below the scroll; on a phone
  /// ([flowsIn]) it is in the scroll, under the rest.
  final Widget? footer;

  /// The height [rest] wants in the single scroll of a phone ([flowsIn]): that
  /// of its content (the tabs, header and rows of a table part); `null` means
  /// the height of the scroll. Has no effect elsewhere.
  final double? restExtent;

  /// On a phone ([flowsIn]) the rest sits in the single scroll at its natural
  /// height, however tall, with no separate scroll: a table part laid out as
  /// cards has every card in the scroll of the form; a short one keeps
  /// [restMinHeight]. [restExtent] is not used then. Has no effect elsewhere.
  final bool restGrows;

  /// What goes under the [footer] in the single scroll of a phone ([flowsIn]):
  /// the postings panel of a document. Elsewhere it is not shown: the host
  /// places it beside the body itself (a split pane).
  final Widget? after;

  /// The height of [after] in the scroll, kept within the scroll like the rest
  /// ([flowGrip]); `null` means its natural height (a collapsed panel).
  final double? afterExtent;

  /// The part of the scroll height that a box in the single scroll of a phone
  /// leaves free: a strip of the surrounding form stays visible, so a finger
  /// can scroll the form by it while the box scrolls its own rows.
  static const double flowGrip = DsSize.tab;

  /// Whether a form in [context] is in one scroll: the window is a phone's,
  /// held upright or sideways ([CompactWindow], the same window in which the
  /// shell hides its menu and a page keeps one line of buttons). The host of
  /// the form asks this to place what it passes to the body ([after]).
  static bool flowsIn(BuildContext context) => CompactWindow.of(context);

  /// Key of the scroll view of a form body.
  static const scrollKey = Key('form-body-scroll');

  /// Key of the box of [rest].
  static const restKey = Key('form-body-rest');

  /// Key of the box of [footer].
  static const footerKey = Key('form-body-footer');

  /// Key of the box of [after].
  static const afterKey = Key('form-body-after');

  @override
  State<FormBody> createState() => _FormBodyState();
}

class _FormBodyState extends State<FormBody> {
  /// The scroll of the fields above the rest ([FormBody.restInSight]).
  final _fieldsScroll = ScrollController();

  /// The rest moves as a whole when a resize changes how the body scrolls, so
  /// the grid in it keeps its place under its card (the semantics tree of a
  /// grid moved alone to another card would not know it).
  final _restSubtree = GlobalKey();

  @override
  void dispose() {
    _fieldsScroll.dispose();
    super.dispose();
  }

  /// Tab goes through the fields, then the rest, then the footer, not by the
  /// geometry of their nodes: scrolling fields form a group as tall as their
  /// content, which would share a band with what is under them ([TabOrder]).
  @override
  Widget build(BuildContext context) {
    if (FormBody.flowsIn(context)) return TabOrder.group(_flow());
    final footer = widget.footer;
    final scroll = _scroll();
    if (footer == null) return TabOrder.group(scroll);
    return TabOrder.group(
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(child: scroll),
          TabOrder.part(
            2,
            KeyedSubtree(
              key: FormBody.footerKey,
              child: switch (widget.onFooterHeight) {
                final tell? => _HeightOf(onHeight: tell, child: footer),
                null => footer,
              },
            ),
          ),
        ],
      ),
    );
  }

  Widget get _fields => TabOrder.part(0, widget.fields);

  Widget _scroll() {
    final rest = widget.rest;
    if (rest == null) {
      return SingleChildScrollView(key: FormBody.scrollKey, child: _fields);
    }
    final inSight = widget.restInSight;
    if (inSight == null) return _oneScroll(rest);
    return LayoutBuilder(
      builder: (context, constraints) {
        // A pane too low for both the visible rest and two rows of fields gives
        // the fields their two rows and the rest whatever is left, down to
        // [restMinHeight]; lower still, everything scrolls as one.
        final kept = math.max(
          math.min(inSight, constraints.maxHeight - FormBody.fieldsInSight),
          math.min(inSight, widget.restMinHeight),
        );
        final room = constraints.maxHeight - kept;
        if (room < FormBody.fieldsInSight) return _oneScroll(rest);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _WholeUnits(
              constraints: BoxConstraints(maxHeight: room),
              // The thumb shows that there are more fields below the edge.
              child: Scrollbar(
                controller: _fieldsScroll,
                thumbVisibility: true,
                child: SingleChildScrollView(
                  key: FormBody.scrollKey,
                  controller: _fieldsScroll,
                  child: _fields,
                ),
              ),
            ),
            Expanded(
              child: TabOrder.part(
                1,
                KeyedSubtree(
                  key: FormBody.restKey,
                  child: KeyedSubtree(key: _restSubtree, child: rest),
                ),
              ),
            ),
          ],
        );
      },
    );
  }

  /// A phone ([FormBody.flowsIn]): the fields, the rest, the footer and
  /// [FormBody.after] in one scroll.
  Widget _flow() {
    final rest = widget.rest;
    final footer = widget.footer;
    final after = widget.after;
    // The height of a box in the scroll: what it wants, within the scroll less
    // the grip, but never less than its [least] (a very low window keeps the
    // rows the host asks for, and the box scrolls the form away).
    double within(double pane, double wanted, {double least = 0}) {
      final most = math.max(0.0, pane - FormBody.flowGrip);
      return math.max(least, math.min(most, wanted));
    }

    return CustomScrollView(
      key: FormBody.scrollKey,
      slivers: [
        SliverToBoxAdapter(child: _fields),
        if (rest != null && widget.restGrows)
          SliverToBoxAdapter(
            child: TabOrder.part(
              1,
              // A short one keeps the least height, as a grid does.
              ConstrainedBox(
                key: FormBody.restKey,
                constraints: BoxConstraints(minHeight: widget.restMinHeight),
                child: KeyedSubtree(key: _restSubtree, child: rest),
              ),
            ),
          )
        else if (rest != null)
          SliverLayoutBuilder(
            builder: (context, constraints) {
              final pane = constraints.viewportMainAxisExtent;
              return SliverToBoxAdapter(
                child: SizedBox(
                  key: FormBody.restKey,
                  height: within(
                    pane,
                    widget.restExtent ?? pane,
                    least: widget.restMinHeight,
                  ),
                  child: TabOrder.part(
                    1,
                    KeyedSubtree(key: _restSubtree, child: rest),
                  ),
                ),
              );
            },
          ),
        if (footer != null)
          SliverToBoxAdapter(
            child: TabOrder.part(
              2,
              KeyedSubtree(key: FormBody.footerKey, child: footer),
            ),
          ),
        if (after != null)
          SliverLayoutBuilder(
            builder: (context, constraints) {
              final extent = widget.afterExtent;
              final box = KeyedSubtree(key: FormBody.afterKey, child: after);
              return SliverToBoxAdapter(
                child: TabOrder.part(
                  3,
                  extent == null
                      ? box
                      : SizedBox(
                          height: within(
                            constraints.viewportMainAxisExtent,
                            extent,
                          ),
                          child: box,
                        ),
                ),
              );
            },
          ),
      ],
    );
  }

  /// The fields and the rest in one scroll.
  Widget _oneScroll(Widget rest) {
    return CustomScrollView(
      key: FormBody.scrollKey,
      slivers: [
        SliverToBoxAdapter(child: _fields),
        SliverLayoutBuilder(
          builder: (context, constraints) {
            final left =
                constraints.viewportMainAxisExtent -
                constraints.precedingScrollExtent;
            return SliverToBoxAdapter(
              child: SizedBox(
                key: FormBody.restKey,
                height: left < widget.restMinHeight
                    ? widget.restMinHeight
                    : left,
                child: TabOrder.part(
                  1,
                  KeyedSubtree(key: _restSubtree, child: rest),
                ),
              ),
            );
          },
        ),
      ],
    );
  }
}

/// A piece of a form that an independently scrolling pane of fields never cuts
/// across ([FormBody]): a row of fields with the hints under them, a group
/// title with its first row, the switch «Усі реквізити». `FormGrid` and
/// `FormBuilder` mark them. Elsewhere it is a plain box.
class FormUnit extends SingleChildRenderObjectWidget {
  const FormUnit({super.key, required Widget super.child});

  @override
  RenderObject createRenderObject(BuildContext context) => RenderFormUnit();
}

/// The render box of a [FormUnit]: in the pane of [FormBody] it is neither
/// painted nor hit while an edge of the pane cuts it. A unit taller than the
/// pane never fits whole (rows with long messages under the fields), so it is
/// shown, cut by the edges, and scrolled through.
class RenderFormUnit extends RenderProxyBox {
  /// Whether the last paint showed the unit.
  bool get shown => _shown;
  bool _shown = true;

  /// The scroll view of the [FormBody] pane this unit is in, or `null` if it is
  /// elsewhere.
  RenderBox? _pane() {
    RenderObject? node = parent;
    RenderAbstractViewport? viewport;
    while (node != null) {
      if (node is _RenderWholeUnits) return viewport as RenderBox?;
      if (node is RenderAbstractViewport) {
        if (viewport != null) return null;
        viewport = node;
      }
      node = node.parent;
    }
    return null;
  }

  bool _cut() {
    final pane = _pane();
    if (pane == null || !pane.hasSize || !hasSize) return false;
    final box = MatrixUtils.transformRect(
      getTransformTo(pane),
      Offset.zero & size,
    );
    final height = pane.size.height;
    // A field's floating label sits above its box ([DsForm.labelRoom]).
    final top = box.top - DsForm.labelRoom;
    // A unit taller than the pane never fits whole: hidden, it would leave the
    // pane empty at any scroll position (a long error under «Дата» of a payment
    // at 1280×700), so it is shown and scrolled through.
    if (box.bottom - top > height + 0.5) return false;
    bool crosses(double y) => top < y - 0.5 && box.bottom > y + 0.5;
    return crosses(0) || crosses(height);
  }

  /// Whether the field with the keyboard is in this unit, which is then shown
  /// even where an edge cuts it. A field reached by Tab or focused by the form
  /// (a save error) scrolls to the middle or the edge of the pane, and its row
  /// with the label and hint may not fit a low pane (two rows at 1280×700); if
  /// the unit were hidden, the focused field would not be visible at all.
  bool _holdsFocus() {
    // The field may be leaving the tree in this very frame (the cell editor of a
    // table that turns into cards): its box then has no way up to this unit.
    // `findRenderObject` would not take such an element.
    final focused = FocusManager.instance.primaryFocus?.context;
    if (focused is! Element) return false;
    for (RenderObject? o = focused.renderObject; o != null; o = o.parent) {
      if (identical(o, this)) return true;
    }
    return false;
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    _shown = !_cut() || _holdsFocus();
    if (_shown) super.paint(context, offset);
  }

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      _shown && super.hitTest(result, position: position);
}

/// The fields pane of [FormBody], which shows only whole [FormUnit]s; scrolling
/// repaints them.
class _WholeUnits extends ConstrainedBox {
  _WholeUnits({required super.constraints, required Widget super.child});

  @override
  RenderConstrainedBox createRenderObject(BuildContext context) =>
      _RenderWholeUnits(additionalConstraints: constraints);
}

class _RenderWholeUnits extends RenderConstrainedBox {
  _RenderWholeUnits({required super.additionalConstraints});

  /// Ends the pane under the last [FormUnit] it shows whole, not at the edge of
  /// its room. The unit that the edge would cut is not shown, and a pane kept
  /// to the edge would leave an empty band where it was (the room of «Склад»
  /// under two strips beside a panel of a module at 1280×700). The freed height
  /// goes to what is under the pane (the table parts of a document). The units
  /// are measured as they sit in the unscrolled content, so the pane keeps its
  /// height while the user scrolls it. A unit taller than the room (shown cut,
  /// [RenderFormUnit]) keeps the whole room.
  @override
  void performLayout() {
    super.performLayout();
    final child = this.child;
    if (child == null) return;
    final room = size.height;
    // The units are boxes deep inside the child, laid out along with it: when a
    // unit's box changes, the child is laid out again, and so is this pane
    // (only tight constraints take a unit out of that chain, and they keep its
    // box). Their sizes are read in a layout callback, where the framework
    // permits reading the boxes of the subtree.
    ({double bottom, double tallest})? units;
    invokeLayoutCallback<BoxConstraints>(
      (_) => units = _lastWholeUnitBottom(child, room),
    );
    final found = units;
    if (found == null) return;
    // The height keeps the gap under the last unit, as under fields that fit.
    // It is never lower than the tallest unit, or a unit lower down that fits
    // the room would never be shown whole in the pane (a list of a commission
    // under a row of dates at 1280×700).
    final height = math.min(
      room,
      math.max(found.bottom, found.tallest) + DsSpace.lg,
    );
    if (height >= room - 0.5) return;
    child.layout(
      additionalConstraints.enforce(constraints).copyWith(maxHeight: height),
      parentUsesSize: true,
    );
    size = child.size;
  }

  /// The bottom of the lowest [FormUnit] wholly within [room] of the unscrolled
  /// content of the pane, and the height of the tallest unit including the room
  /// of its label; `null` if the content fits, has no unit within [room], or
  /// has a unit cut by [room] that is taller than it.
  static ({double bottom, double tallest})? _lastWholeUnitBottom(
    RenderBox root,
    double room,
  ) {
    RenderBox? content;
    void findContent(RenderObject node) {
      if (content != null) return;
      if (node is RenderAbstractViewport) {
        node.visitChildren((c) => content ??= c is RenderBox ? c : null);
        return;
      }
      node.visitChildren(findContent);
    }

    findContent(root);
    final of = content;
    if (of == null || !of.hasSize || of.size.height <= room + 0.5) {
      return null;
    }
    double? bottom;
    var tallest = 0.0;
    var tallCut = false;
    void visit(RenderObject node) {
      // A nested scroll inside the fields: its units are not the pane's.
      if (node is RenderAbstractViewport) return;
      if (node is RenderFormUnit) {
        if (!node.hasSize) return;
        final box = MatrixUtils.transformRect(
          node.getTransformTo(of),
          Offset.zero & node.size,
        );
        final top = box.top - DsForm.labelRoom;
        tallest = math.max(tallest, box.bottom - top);
        if (top >= -0.5 && box.bottom <= room + 0.5) {
          bottom = math.max(bottom ?? 0, box.bottom);
        } else if (top < room - 0.5 && box.bottom - top > room + 0.5) {
          tallCut = true;
        }
        return;
      }
      node.visitChildren(visit);
    }

    of.visitChildren(visit);
    final b = bottom;
    return tallCut || b == null ? null : (bottom: b, tallest: tallest);
  }
}

/// Tells [onHeight] the height of [child] after a layout that changed it
/// (after the frame: the host may rebuild).
class _HeightOf extends SingleChildRenderObjectWidget {
  const _HeightOf({required this.onHeight, required Widget super.child});

  final ValueChanged<double> onHeight;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderHeightOf(onHeight);

  @override
  void updateRenderObject(BuildContext context, _RenderHeightOf r) =>
      r.onHeight = onHeight;
}

class _RenderHeightOf extends RenderProxyBox {
  _RenderHeightOf(this.onHeight);

  ValueChanged<double> onHeight;
  double? _told;

  @override
  void performLayout() {
    super.performLayout();
    final h = size.height;
    if (h == _told) return;
    _told = h;
    WidgetsBinding.instance.addPostFrameCallback((_) => onHeight(h));
  }
}
