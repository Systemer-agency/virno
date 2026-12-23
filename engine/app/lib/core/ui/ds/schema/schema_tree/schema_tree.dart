import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../models/api_schema.dart';
import '../../../actions/app_commands.dart';
import '../../../overflow_text/overflow_text.dart';
import '../../grid/grid_style.dart';
import '../../semantics_id.dart';
import '../../status/status_pill/status_pill.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../schema_style.dart';

/// A [SchemaTree] row as currently shown.
class SchemaTreeRow {
  const SchemaTreeRow(this.node, this.id, this.depth, this.parent);

  final SchemaNode node;

  /// The position of the node in the tree: the indices from the root (`0.3.1`).
  final String id;
  final int depth;

  /// The [id] of the row the node is a field of; `null` for a root.
  final String? parent;
}

/// An API JSON Schema as a tree of fields («Дерево схеми»): the params and
/// result of a method, the body of a document, an item of a catalog, the params
/// of a report.
///
/// Three columns: the field (indented by its level, with an arrow if it has
/// child fields), its type, and what it is: the name, the marks («обов'язкове»,
/// «обов'язкове для проведення», «рахує сервер»), the description, the rules in
/// words and the values of an enumeration with their names. Long texts wrap; a
/// row is as high as its text. A narrow tree stacks the description under the
/// name.
///
/// The [nodes] come ready from `SchemaBuilder` (`core/models`), which resolves
/// `$ref`. A field whose schema the response does not include has a
/// [SchemaNode.link]; Enter on it calls [onOpenLink].
///
/// Keys, with the tree focused: ↑ ↓ PgUp PgDn Home End move the cursor; → opens
/// a field or goes to its first child field, ← closes it or goes to its parent;
/// Enter opens the link of a field, or else opens or closes the field; Space
/// opens or closes; `*` opens everything under the cursor; Ctrl+C copies the
/// path of the field ([onCopied] notifies the page).
///
/// With an [id] the tree is `grid:<id>` in the semantics tree and its rows are
/// `grid:<id>/<position>`.
class SchemaTree extends StatefulWidget {
  const SchemaTree({
    super.key,
    required this.nodes,
    this.id,
    this.onOpenLink,
    this.onCopied,
    this.autofocus = false,
    this.focusNode,
    this.emptyText = 'Полів немає',
  });

  final List<SchemaNode> nodes;
  final String? id;

  /// Opens the `ref` of `api.schema` a field leads to.
  final ValueChanged<String>? onOpenLink;

  /// Called when the path of a field has been copied to the clipboard.
  final ValueChanged<String>? onCopied;
  final bool autofocus;
  final FocusNode? focusNode;
  final String emptyText;

  @override
  State<SchemaTree> createState() => SchemaTreeState();
}

class SchemaTreeState extends State<SchemaTree> {
  final _scroll = ScrollController();
  final _open = <String>{};
  final _keys = <String, GlobalKey>{};
  FocusNode? _ownFocus;
  List<SchemaTreeRow> _rows = const [];
  String? _cursorId;

  FocusNode get focusNode =>
      widget.focusNode ?? (_ownFocus ??= FocusNode(debugLabel: 'SchemaTree'));

  /// The rows shown now, top to bottom.
  List<SchemaTreeRow> get rows => _rows;

  /// The position of the row under the cursor; -1 for an empty tree.
  int get cursor => _rows.indexWhere((r) => r.id == _cursorId);

  /// The field under the cursor.
  SchemaNode? get current => switch (cursor) {
    -1 => null,
    final i => _rows[i].node,
  };

  /// Whether the row at [position] shows its fields.
  bool isOpen(int position) => _open.contains(_rows[position].id);

  @override
  void initState() {
    super.initState();
    _reset();
  }

  @override
  void didUpdateWidget(SchemaTree oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (identical(oldWidget.nodes, widget.nodes)) return;
    // A page builds new nodes on every rebuild (a route above it came and went,
    // the purpose of the body changed): the same fields keep the cursor and
    // what is open; a different schema starts from the top.
    if (_shapeOf(widget.nodes) == _shape) {
      setState(_layoutRows);
    } else {
      _reset();
    }
  }

  @override
  void dispose() {
    _scroll.dispose();
    _ownFocus?.dispose();
    super.dispose();
  }

  /// The fields of the shown schema: their paths and types, in order.
  String _shape = '';

  static String _shapeOf(List<SchemaNode> nodes) {
    final out = StringBuffer();
    void walk(List<SchemaNode> nodes) {
      for (final n in nodes) {
        out
          ..write(n.path)
          ..write(' ')
          ..write(n.type)
          ..write('\n');
        walk(n.children);
      }
    }

    walk(nodes);
    return out.toString();
  }

  /// A new schema: the first levels open, the cursor on the first row.
  void _reset() {
    _shape = _shapeOf(widget.nodes);
    _open.clear();
    _keys.clear();
    void open(List<SchemaNode> nodes, String? parent, int depth) {
      if (depth >= DsSchema.openLevels - 1) return;
      for (final (i, n) in nodes.indexed) {
        if (n.children.isEmpty) continue;
        final id = parent == null ? '$i' : '$parent.$i';
        _open.add(id);
        open(n.children, id, depth + 1);
      }
    }

    open(widget.nodes, null, 0);
    _layoutRows();
    _cursorId = _rows.firstOrNull?.id;
  }

  void _layoutRows() {
    final rows = <SchemaTreeRow>[];
    void walk(List<SchemaNode> nodes, String? parent, int depth) {
      for (final (i, n) in nodes.indexed) {
        final id = parent == null ? '$i' : '$parent.$i';
        rows.add(SchemaTreeRow(n, id, depth, parent));
        if (n.children.isNotEmpty && _open.contains(id)) {
          walk(n.children, id, depth + 1);
        }
      }
    }

    walk(widget.nodes, null, 0);
    _rows = rows;
  }

  // ---- cursor ----------------------------------------------------------

  /// Puts the cursor on the row at [position] (clamped) and shows it.
  void moveTo(int position) {
    if (_rows.isEmpty) return;
    final id = _rows[position.clamp(0, _rows.length - 1)].id;
    if (id != _cursorId) setState(() => _cursorId = id);
    _reveal(id);
  }

  void _reveal(String id) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final box = _keys[id]?.currentContext?.findRenderObject();
      if (!mounted || box is! RenderBox || !_scroll.hasClients) return;
      final viewport = RenderAbstractViewport.maybeOf(box);
      if (viewport == null) return;
      final position = _scroll.position;
      final top = viewport.getOffsetToReveal(box, 0).offset;
      final bottom = viewport.getOffsetToReveal(box, 1).offset;
      final target = position.pixels > top
          ? top
          : (position.pixels < bottom ? bottom : null);
      if (target == null) return;
      _scroll.jumpTo(
        target.clamp(position.minScrollExtent, position.maxScrollExtent),
      );
    });
  }

  // ---- open / close ------------------------------------------------------

  /// Opens or closes the row at [position].
  void toggle(int position) {
    final row = _rows[position];
    if (row.node.children.isEmpty) return;
    setState(() {
      if (!_open.remove(row.id)) _open.add(row.id);
      _cursorId = row.id;
      _layoutRows();
    });
    _reveal(row.id);
  }

  /// Opens every field under the row at [position] (the whole tree for
  /// `null`).
  void expandAll([int? position]) {
    void open(List<SchemaNode> nodes, String? parent) {
      for (final (i, n) in nodes.indexed) {
        if (n.children.isEmpty) continue;
        final id = parent == null ? '$i' : '$parent.$i';
        _open.add(id);
        open(n.children, id);
      }
    }

    setState(() {
      if (position == null) {
        open(widget.nodes, null);
      } else {
        final row = _rows[position];
        if (row.node.children.isNotEmpty) {
          _open.add(row.id);
          open(row.node.children, row.id);
        }
      }
      _layoutRows();
    });
  }

  /// Closes every field, so only the roots stay.
  void collapseAll() {
    setState(() {
      _open.clear();
      _layoutRows();
      if (cursor < 0) _cursorId = _rows.firstOrNull?.id;
    });
  }

  void _activate(int position) {
    final row = _rows[position];
    final link = row.node.link;
    final open = widget.onOpenLink;
    if (link != null && open != null && row.node.children.isEmpty) {
      open(link);
    } else {
      toggle(position);
    }
  }

  Future<void> _copyPath() async {
    final path = current?.path;
    if (path == null || path.isEmpty) return;
    await Clipboard.setData(ClipboardData(text: path));
    widget.onCopied?.call(path);
  }

  // ---- keys --------------------------------------------------------------

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isAltPressed) return KeyEventResult.ignored;
    final at = cursor;
    if (at < 0) return KeyEventResult.ignored;
    final key = event.logicalKey;
    if (keyboard.isControlPressed || keyboard.isMetaPressed) {
      if (key == LogicalKeyboardKey.keyC) {
        unawaited(_copyPath());
        return KeyEventResult.handled;
      }
      return KeyEventResult.ignored;
    }
    final row = _rows[at];
    final hasFields = row.node.children.isNotEmpty;
    switch (key) {
      case LogicalKeyboardKey.arrowDown:
        moveTo(at + 1);
      case LogicalKeyboardKey.arrowUp:
        moveTo(at - 1);
      case LogicalKeyboardKey.pageDown:
        moveTo(at + DsSchema.pageRows);
      case LogicalKeyboardKey.pageUp:
        moveTo(at - DsSchema.pageRows);
      case LogicalKeyboardKey.home:
        moveTo(0);
      case LogicalKeyboardKey.end:
        moveTo(_rows.length - 1);
      case LogicalKeyboardKey.arrowRight:
        if (hasFields && !_open.contains(row.id)) {
          toggle(at);
        } else if (hasFields) {
          moveTo(at + 1);
        }
      case LogicalKeyboardKey.arrowLeft:
        if (hasFields && _open.contains(row.id)) {
          toggle(at);
        } else if (row.parent case final parent?) {
          moveTo(_rows.indexWhere((r) => r.id == parent));
        }
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        _activate(at);
      case LogicalKeyboardKey.space:
        toggle(at);
      case LogicalKeyboardKey.asterisk || LogicalKeyboardKey.numpadMultiply:
        expandAll(at);
      default:
        if (event.character == '*') {
          expandAll(at);
          return KeyEventResult.handled;
        }
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  // ---- build -------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    final id = widget.id;
    final gridId = id == null ? null : 'grid:$id';
    if (_rows.isEmpty) {
      return withSemanticsId(
        gridId,
        Center(
          child: Padding(
            padding: const EdgeInsets.all(DsSpace.xxl),
            child: Text(
              widget.emptyText,
              style: DsText.muted(context),
              textAlign: TextAlign.center,
            ),
          ),
        ),
      );
    }
    final style = GridStyle.of(context);
    return withSemanticsId(
      gridId,
      Focus(
        focusNode: focusNode,
        autofocus: widget.autofocus,
        onKeyEvent: _onKey,
        onFocusChange: (_) => setState(() {}),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final width = constraints.maxWidth;
            final stacked = width < DsSchema.stackedBelow;
            final columns = _Columns(
              stacked: stacked,
              name: (width * DsSchema.nameShare).clamp(
                DsSchema.nameMinWidth,
                DsSchema.nameMaxWidth,
              ),
              type: (width * DsSchema.typeShare).clamp(
                DsSchema.typeMinWidth,
                DsSchema.typeMaxWidth,
              ),
            );
            final focused = focusNode.hasFocus;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (!stacked) _Header(columns: columns, style: style),
                Expanded(
                  child: Scrollbar(
                    controller: _scroll,
                    child: SingleChildScrollView(
                      controller: _scroll,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          for (final (position, row) in _rows.indexed)
                            withSemanticsId(
                              gridId == null ? null : '$gridId/$position',
                              _RowView(
                                key: _keys.putIfAbsent(row.id, GlobalKey.new),
                                row: row,
                                columns: columns,
                                open: _open.contains(row.id),
                                color: style.rowColor(
                                  position,
                                  selected: row.id == _cursorId,
                                  focused: focused,
                                ),
                                onSelect: () {
                                  focusNode.requestFocus();
                                  moveTo(position);
                                },
                                onToggle: () {
                                  focusNode.requestFocus();
                                  toggle(position);
                                },
                                onOpenLink: widget.onOpenLink,
                              ),
                            ),
                        ],
                      ),
                    ),
                  ),
                ),
                _Footer(node: current, style: style, showKeys: !stacked),
              ],
            );
          },
        ),
      ),
    );
  }
}

/// The column widths of a tree.
class _Columns {
  const _Columns({
    required this.stacked,
    required this.name,
    required this.type,
  });

  final bool stacked;
  final double name;
  final double type;
}

class _Header extends StatelessWidget {
  const _Header({required this.columns, required this.style});

  final _Columns columns;
  final GridStyle style;

  @override
  Widget build(BuildContext context) {
    Widget label(String text) => Text(
      text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: style.headerText(),
    );
    return DecoratedBox(
      decoration: style.headerDecoration,
      child: Padding(
        padding: DsSchema.rowPadding,
        child: Row(
          children: [
            SizedBox(width: columns.name, child: label('Поле')),
            const SizedBox(width: DsSchema.columnGap),
            SizedBox(width: columns.type, child: label('Тип')),
            const SizedBox(width: DsSchema.columnGap),
            Expanded(child: label('Назва, опис і правила')),
          ],
        ),
      ),
    );
  }
}

class _RowView extends StatelessWidget {
  const _RowView({
    super.key,
    required this.row,
    required this.columns,
    required this.open,
    required this.color,
    required this.onSelect,
    required this.onToggle,
    required this.onOpenLink,
  });

  final SchemaTreeRow row;
  final _Columns columns;
  final bool open;
  final Color? color;
  final VoidCallback onSelect;
  final VoidCallback onToggle;
  final ValueChanged<String>? onOpenLink;

  @override
  Widget build(BuildContext context) {
    final node = row.node;
    final scheme = Theme.of(context).colorScheme;
    final hasFields = node.children.isNotEmpty;
    final nameStyle = DsText.body(context).copyWith(fontFamily: DsFont.mono);
    final name = Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(width: row.depth * DsSchema.indent),
        SizedBox(
          width: DsSchema.toggle,
          height: DsLineHeight.body,
          child: hasFields
              ? GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: onToggle,
                  child: Icon(
                    open ? Icons.expand_more : Icons.chevron_right,
                    size: DsSchema.toggle,
                    color: scheme.onSurfaceVariant,
                  ),
                )
              : null,
        ),
        const SizedBox(width: DsSpace.xs),
        Flexible(
          child: Text(
            node.name,
            style: node.required ? nameStyle.strong : nameStyle,
          ),
        ),
      ],
    );
    final type = Text(
      node.type,
      style: DsText.mono(context).copyWith(color: scheme.onSurfaceVariant),
    );
    final about = _About(node: node, onOpenLink: onOpenLink);
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onSelect,
      child: ColoredBox(
        color: color ?? scheme.surface,
        child: Padding(
          padding: DsSchema.rowPadding,
          child: columns.stacked
              ? Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Expanded(child: name),
                        const SizedBox(width: DsSchema.columnGap),
                        Flexible(child: type),
                      ],
                    ),
                    if (about.hasContent)
                      Padding(
                        padding: EdgeInsets.only(
                          top: DsSchema.lineGap,
                          left:
                              row.depth * DsSchema.indent +
                              DsSchema.toggle +
                              DsSpace.xs,
                        ),
                        child: about,
                      ),
                  ],
                )
              : Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SizedBox(width: columns.name, child: name),
                    const SizedBox(width: DsSchema.columnGap),
                    SizedBox(width: columns.type, child: type),
                    const SizedBox(width: DsSchema.columnGap),
                    Expanded(child: about),
                  ],
                ),
        ),
      ),
    );
  }
}

/// What a field is: its name with the marks, the description, the rules in
/// words, the values of an enumeration and where its link leads.
class _About extends StatelessWidget {
  const _About({required this.node, required this.onOpenLink});

  final SchemaNode node;
  final ValueChanged<String>? onOpenLink;

  bool get _hasLink => node.link != null && onOpenLink != null;

  bool get hasContent =>
      (node.title ?? '').isNotEmpty ||
      (node.description ?? '').isNotEmpty ||
      node.required ||
      node.requiredFor != null ||
      node.computed ||
      node.readOnly ||
      node.hidden ||
      node.rules.isNotEmpty ||
      node.enumValues.isNotEmpty ||
      _hasLink;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final title = node.title ?? '';
    final description = node.description ?? '';
    final marks = [
      if (node.required)
        const StatusPill(tone: StatusTone.warning, label: 'обов\'язкове'),
      if (node.requiredFor case final what?)
        StatusPill(tone: StatusTone.info, label: 'обов\'язкове $what'),
      if (node.computed)
        const StatusPill(tone: StatusTone.neutral, label: 'рахує сервер')
      else if (node.readOnly)
        const StatusPill(tone: StatusTone.neutral, label: 'лише читання'),
      if (node.hidden)
        const StatusPill(tone: StatusTone.neutral, label: 'службове'),
    ];
    final caption = DsText.captionMuted(context);
    final values = node.enumValues;
    final shown = values.take(DsSchema.enumLimit).toList();
    final lines = <Widget>[
      if (title.isNotEmpty || marks.isNotEmpty)
        Wrap(
          spacing: DsSpace.md,
          runSpacing: DsSpace.xxs,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            if (title.isNotEmpty) Text(title, style: DsText.strong(context)),
            ...marks,
          ],
        ),
      if (description.isNotEmpty && description != title)
        Text(description, style: DsText.body(context)),
      if (node.rules.isNotEmpty)
        Text([for (final r in node.rules) '• $r'].join('\n'), style: caption),
      if (shown.isNotEmpty)
        Text.rich(
          TextSpan(
            style: caption,
            children: [
              for (final (i, v) in shown.indexed) ...[
                if (i > 0) const TextSpan(text: '\n'),
                TextSpan(text: v.value, style: DsText.mono(context)),
                if (v.label ?? v.description case final String about
                    when about.isNotEmpty)
                  TextSpan(text: ' — $about'),
              ],
              if (values.length > shown.length)
                TextSpan(text: '\n… ще ${values.length - shown.length}'),
            ],
          ),
        ),
      if (_hasLink)
        GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => onOpenLink!(node.link!),
          child: Text(
            AppCommands.withKey(
              context,
              'Відкрити: ${node.linkLabel ?? node.link}',
              const SingleActivator(LogicalKeyboardKey.enter),
            ),
            style: DsText.caption(context).copyWith(
              color: scheme.primary,
              decoration: TextDecoration.underline,
              decorationColor: scheme.primary,
            ),
          ),
        ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (i, line) in lines.indexed) ...[
          if (i > 0) const SizedBox(height: DsSchema.lineGap),
          line,
        ],
      ],
    );
  }
}

/// The line under the tree: the path of the field under the cursor and
/// what its named type is.
class _Footer extends StatelessWidget {
  const _Footer({
    required this.node,
    required this.style,
    required this.showKeys,
  });

  final SchemaNode? node;
  final GridStyle style;

  /// Whether there is room for the reminder of the keys.
  final bool showKeys;

  @override
  Widget build(BuildContext context) {
    final n = node;
    final hint = n?.typeHint ?? '';
    final text = n == null
        ? ''
        : [
            if (n.path.isNotEmpty) n.path,
            hint.isEmpty ? n.type : '${n.type} — $hint',
          ].join('  ·  ');
    // The keys of the tree; a finger has none of them.
    final keys = AppCommands.byInput(
      context,
      keys:
          '→ ← розгорнути й згорнути · '
          '${AppCommands.hint(AppCommands.copyCells)} — шлях',
      touch: '',
    );
    return Container(
      height: DsSchema.footerHeight,
      decoration: style.footerDecoration,
      padding: const EdgeInsets.symmetric(horizontal: DsSpace.md),
      alignment: AlignmentDirectional.centerStart,
      child: Row(
        children: [
          Expanded(
            // The whole text in a tooltip only when it is cut: a tooltip that
            // repeats a visible line is not.
            child: OverflowText(
              text,
              maxLines: 2,
              style: DsText.caption(context),
            ),
          ),
          if (showKeys && keys.isNotEmpty) ...[
            const SizedBox(width: DsSpace.lg),
            Text(keys, style: DsText.captionMuted(context)),
          ],
        ],
      ),
    );
  }
}
