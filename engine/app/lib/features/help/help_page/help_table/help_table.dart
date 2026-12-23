import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/ui/ds/ds.dart';
import '../../help_markdown.dart';

/// A table on a help page with «Копіювати таблицю»: the button appears over the
/// top right corner of the table while the mouse is over it (on a touch screen,
/// after a touch on the table, until a touch elsewhere) and puts the table into
/// the clipboard as tab-separated text, the heading row first, so it pastes
/// into an Excel or LibreOffice sheet cell by cell.
///
/// The text is made from the table's Markdown ([markdown]), not from what is
/// drawn: a link becomes its text, and emphasis marks are removed
/// ([markdownToCopyText]).
///
/// The button is for the mouse and the finger: the page's Tab does not stop at
/// it (a page of the book has hundreds of tables, and Tab walks its links).
/// From the keyboard, a table is copied with its rule or section (Ctrl+Shift+C)
/// or with the whole page (Ctrl+A, Ctrl+C).
class HelpTable extends StatefulWidget {
  const HelpTable({super.key, required this.markdown, required this.child});

  /// The table's Markdown: its rows and the rule under the headings.
  final String markdown;

  /// The table as drawn.
  final Widget child;

  @override
  State<HelpTable> createState() => _HelpTableState();
}

class _HelpTableState extends State<HelpTable> {
  bool _hovered = false;
  bool _touched = false;

  /// The width the table takes on screen (the whole table, or its visible part
  /// when it scrolls sideways): the button is at the table's right edge, not at
  /// the edge of the page. `null` if not measured yet.
  double? _width;

  void _show({required bool touch}) {
    _measure();
    setState(() => touch ? _touched = true : _hovered = true);
  }

  /// Measures the table drawn under this widget.
  void _measure() {
    final own = context.findRenderObject();
    if (own is! RenderBox || !own.hasSize) return;
    RenderTable? table;
    void visit(RenderObject o) {
      if (table != null) return;
      if (o is RenderTable) {
        table = o;
        return;
      }
      o.visitChildren(visit);
    }

    own.visitChildren(visit);
    final t = table;
    _width = t == null || !t.hasSize
        ? null
        : t.size.width.clamp(0, own.size.width).toDouble();
  }

  Future<void> _copy() async {
    final text = markdownToCopyText(widget.markdown);
    await Clipboard.setData(ClipboardData(text: text));
    if (!mounted) return;
    setState(() => _touched = false);
    showSnack(context, 'Скопійовано таблицю', replace: true);
  }

  @override
  Widget build(BuildContext context) {
    final shown = _hovered || _touched;
    return TapRegion(
      onTapOutside: _touched ? (_) => setState(() => _touched = false) : null,
      child: MouseRegion(
        onEnter: (_) => _show(touch: false),
        onExit: (_) => setState(() => _hovered = false),
        child: Listener(
          behavior: HitTestBehavior.translucent,
          onPointerDown: (e) {
            if (e.kind == PointerDeviceKind.touch && !_touched) {
              _show(touch: true);
            }
          },
          child: Stack(
            children: [
              widget.child,
              if (shown)
                Positioned.fill(
                  child: CustomSingleChildLayout(
                    delegate: _AtTableCorner(_width),
                    child: _CopyButton(onPressed: () => unawaited(_copy())),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Puts the button at the top right corner of a table [width] wide (`null`: of
/// the whole width). A table narrower than the button gets the button from its
/// left edge on, never outside the page width.
class _AtTableCorner extends SingleChildLayoutDelegate {
  const _AtTableCorner(this.width);

  final double? width;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      constraints.loosen();

  @override
  Offset getPositionForChild(Size size, Size childSize) {
    final right = width ?? size.width;
    final room = math.max(0.0, size.width - childSize.width);
    return Offset(
      (right - childSize.width - DsSpace.xxs).clamp(0.0, room),
      DsSpace.xxs,
    );
  }

  @override
  bool shouldRelayout(_AtTableCorner oldDelegate) => oldDelegate.width != width;
}

/// «Копіювати таблицю» on a separate surface, so it stays visible over the
/// table's header and text.
class _CopyButton extends StatelessWidget {
  const _CopyButton({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final shape = DsShape.ofTheme(theme);
    return Material(
      color: theme.colorScheme.surfaceContainerLowest,
      elevation: shape.elevationDialog,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(shape.radiusControl),
        side: BorderSide(color: theme.colorScheme.outlineVariant),
      ),
      // For the mouse and the finger only: the keyboard of the page walks
      // its links, not a button per table.
      child: ExcludeFocus(
        child: TextButton.icon(
          key: const Key('help-table-copy'),
          onPressed: onPressed,
          icon: const Icon(Icons.content_copy),
          label: const Text('Копіювати таблицю'),
        ),
      ),
    );
  }
}
