import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../format/plural.dart';
import '../../../../format/search_text.dart';
import '../../../actions/app_commands.dart';
import '../../../overflow_text/overflow_text.dart';
import '../../../typed_ahead.dart';
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../fields/search_field/search_field.dart';
import '../../grid/grid_style.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_syntax.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../schema_style.dart';

/// A [JsonTree] node as currently shown: a member of an object, an item of an
/// array, or the value itself if it is not a container.
@immutable
class JsonTreeRow {
  const JsonTreeRow({
    required this.id,
    required this.name,
    required this.index,
    required this.value,
    required this.depth,
    required this.parent,
    required this.path,
  });

  /// The location of the node: its JSON Pointer (RFC 6901) from the root, such
  /// as `/schema/properties/number`; `''` for a root that is not a container.
  final String id;

  /// The name of a member of an object; `null` for an item of an array.
  final String? name;

  /// The position of an item of an array; `null` for a member.
  final int? index;

  final Object? value;
  final int depth;

  /// The [id] of the container the node is in; `null` for a root.
  final String? parent;

  /// The path as a script writes it: `schema.properties.number.title`,
  /// `methods[3].name`, `x["a.b"]`.
  final String path;

  /// Whether the node has child nodes (an object, an array).
  bool get isContainer => value is Map || value is List;

  /// How many members or items the node has; 0 for a scalar.
  int get size => switch (value) {
    final Map<Object?, Object?> m => m.length,
    final List<Object?> l => l.length,
    _ => 0,
  };
}

/// A found node of a search ([JsonTreeState.matches]).
typedef _Hit = ({String id, List<String> ancestors});

/// A JSON value as a tree («Дерево JSON»): the response of an API call on the
/// «Специфікація (JSON)» tab of «Опис API». It complements [SchemaTree]: that
/// one explains a JSON Schema, while this one shows any JSON as it is.
///
/// - **One node per line** ([DsJsonTree.rowHeight]): the arrow of a container,
///   the name of a member (or the index of an item) and its value (a string in
///   quotes as JSON writes it, a number, `true` / `false` / `null`), or for a
///   container `{…} 5 полів` / `[…] 12 елементів`. It uses the colours of
///   machine text ([DsSyntax]) and a monospace font. A value cut at the edge
///   shows in full on hover and in the line under the tree.
/// - **Lazy.** Only the rows on screen are built, so even the largest response
///   (the module `payroll`, more than 5 000 lines of text) opens immediately
///   and the cursor jumps to any row.
/// - **Search** over the tree covers the names and values of every node, open
///   or not, by the client's single rule ([searchFold]). Matches are
///   highlighted and «3 з 17» shows the current position; Enter and F3 go to
///   the next hit and Shift+Enter and Shift+F3 to the previous one, opening the
///   containers around it; ↓ moves into the tree, Esc clears the search. Ctrl+F
///   anywhere in the tree moves the keyboard to the search.
/// - **Tree keys**: ↑ ↓ PgUp PgDn Home End move the cursor; → opens a container
///   or goes to its first node, ← closes it or goes to its parent container;
///   Enter and Space open and close; `*` opens everything under the cursor, `-`
///   closes it. Ctrl+C and the letters are left to the screen (on «Опис API»,
///   Ctrl+C copies the whole response and a letter starts its search).
///
/// With an [id] the tree is `grid:<id>` in the semantics tree, its rows are
/// `grid:<id>/<position>` and the search is `field:<id>.search`.
class JsonTree extends StatefulWidget {
  const JsonTree({
    super.key,
    required this.value,
    this.id,
    this.focusNode,
    this.autofocus = false,
  });

  /// The decoded JSON (`jsonDecode`): maps, lists, strings, numbers,
  /// booleans and `null`.
  final Object? value;
  final String? id;
  final FocusNode? focusNode;
  final bool autofocus;

  /// Ctrl+F moves to the search over the tree.
  static const searchKey = PrimaryActivator(LogicalKeyboardKey.keyF);

  @override
  State<JsonTree> createState() => JsonTreeState();
}

class JsonTreeState extends State<JsonTree> {
  final _scroll = ScrollController();
  final _search = TextEditingController();
  final _searchFocus = FocusNode(debugLabel: 'JsonTree.search');
  final _open = <String>{};
  FocusNode? _ownFocus;
  List<JsonTreeRow> _rows = const [];
  String? _cursorId;

  /// Every node in text order with its folded name and value (built on the
  /// first search).
  List<({String id, List<String> ancestors, String name, String text})>? _index;

  /// The folded query and its hits in the order of the text.
  String _query = '';
  List<_Hit> _hits = const [];
  Set<String> _hitIds = const {};

  /// The hit the cursor was last placed on; -1 if none.
  int _hit = -1;

  FocusNode get focusNode =>
      widget.focusNode ?? (_ownFocus ??= FocusNode(debugLabel: 'JsonTree'));

  /// The rows shown now, top to bottom.
  List<JsonTreeRow> get rows => _rows;

  /// The position of the row under the cursor; -1 for an empty tree.
  int get cursor => _rows.indexWhere((r) => r.id == _cursorId);

  /// The node under the cursor.
  JsonTreeRow? get current => switch (cursor) {
    -1 => null,
    final i => _rows[i],
  };

  /// Whether the row at [position] shows its nodes.
  bool isOpen(int position) => _open.contains(_rows[position].id);

  /// The ids of the found nodes, in text order.
  List<String> get matches => [for (final h in _hits) h.id];

  /// The index of the current hit in [matches]; -1 if none.
  int get currentMatch => _hit;

  /// The focus node of the search field.
  FocusNode get searchFocusNode => _searchFocus;

  @override
  void initState() {
    super.initState();
    _reset();
  }

  @override
  void didUpdateWidget(JsonTree oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (identical(oldWidget.value, widget.value)) return;
    _index = null;
    _reset();
    _find(_search.text, move: false);
  }

  @override
  void dispose() {
    _scroll.dispose();
    _search.dispose();
    _searchFocus.dispose();
    _ownFocus?.dispose();
    super.dispose();
  }

  // ---- the model ---------------------------------------------------------

  static final _plainName = RegExp(r'^[A-Za-z_$][A-Za-z0-9_$]*$');

  /// The child nodes of the container [value] (whose row is [parent]).
  static Iterable<JsonTreeRow> _childrenOf(
    Object? value,
    JsonTreeRow? parent,
  ) sync* {
    final base = parent?.id ?? '';
    final path = parent?.path ?? '';
    final depth = parent == null ? 0 : parent.depth + 1;
    switch (value) {
      case final Map<Object?, Object?> m:
        for (final e in m.entries) {
          final name = '${e.key}';
          final step = _plainName.hasMatch(name)
              ? (path.isEmpty ? name : '.$name')
              : '[${jsonEncode(name)}]';
          yield JsonTreeRow(
            id: '$base/${name.replaceAll('~', '~0').replaceAll('/', '~1')}',
            name: name,
            index: null,
            value: e.value,
            depth: depth,
            parent: parent?.id,
            path: '$path$step',
          );
        }
      case final List<Object?> l:
        for (final (i, v) in l.indexed) {
          yield JsonTreeRow(
            id: '$base/$i',
            name: null,
            index: i,
            value: v,
            depth: depth,
            parent: parent?.id,
            path: '$path[$i]',
          );
        }
    }
  }

  /// The roots: the nodes of the value, or the value itself when it is no
  /// container.
  Iterable<JsonTreeRow> get _roots {
    final v = widget.value;
    if (v is Map || v is List) return _childrenOf(v, null);
    return [
      JsonTreeRow(
        id: '',
        name: null,
        index: null,
        value: v,
        depth: 0,
        parent: null,
        path: '',
      ),
    ];
  }

  /// A new value: the first levels open, the cursor on the first row.
  void _reset() {
    _open.clear();
    void open(Iterable<JsonTreeRow> rows) {
      for (final r in rows) {
        if (!r.isContainer || r.depth >= DsSchema.openLevels - 1) continue;
        _open.add(r.id);
        open(_childrenOf(r.value, r));
      }
    }

    open(_roots);
    _layoutRows();
    _cursorId = _rows.firstOrNull?.id;
  }

  void _layoutRows() {
    final rows = <JsonTreeRow>[];
    void walk(Iterable<JsonTreeRow> nodes) {
      for (final r in nodes) {
        rows.add(r);
        if (r.isContainer && _open.contains(r.id)) {
          walk(_childrenOf(r.value, r));
        }
      }
    }

    walk(_roots);
    _rows = rows;
  }

  // ---- cursor ------------------------------------------------------------

  /// Puts the cursor on the row at [position] (clamped) and shows it.
  void moveTo(int position) {
    if (_rows.isEmpty) return;
    final at = position.clamp(0, _rows.length - 1);
    final id = _rows[at].id;
    if (id != _cursorId) setState(() => _cursorId = id);
    _reveal(at);
  }

  /// Scrolls the row at [position] into the view, if it is not there.
  void _reveal(int position) {
    void jump() {
      if (!mounted || !_scroll.hasClients) return;
      final p = _scroll.position;
      final top = position * DsJsonTree.rowHeight;
      final bottom = top + DsJsonTree.rowHeight;
      final target = top < p.pixels
          ? top
          : (bottom > p.pixels + p.viewportDimension
                ? bottom - p.viewportDimension
                : null);
      if (target == null) return;
      _scroll.jumpTo(target.clamp(p.minScrollExtent, p.maxScrollExtent));
    }

    // The extent of a list that has just grown is known only after its layout.
    WidgetsBinding.instance.addPostFrameCallback((_) => jump());
  }

  // ---- open / close --------------------------------------------------------

  /// Opens or closes the row at [position].
  void toggle(int position) {
    final row = _rows[position];
    if (!row.isContainer) return;
    setState(() {
      if (!_open.remove(row.id)) _open.add(row.id);
      _cursorId = row.id;
      _layoutRows();
    });
    _reveal(cursor);
  }

  /// Opens every node under the row at [position] (the whole tree for
  /// `null`).
  void expandAll([int? position]) {
    void open(Iterable<JsonTreeRow> nodes) {
      for (final r in nodes) {
        if (!r.isContainer) continue;
        _open.add(r.id);
        open(_childrenOf(r.value, r));
      }
    }

    setState(() {
      if (position == null) {
        open(_roots);
      } else {
        final row = _rows[position];
        if (row.isContainer) open([row]);
      }
      _layoutRows();
    });
  }

  /// Closes every node under the row at [position] (for `null`, the whole tree,
  /// so only the roots stay).
  void collapseAll([int? position]) {
    setState(() {
      if (position == null) {
        _open.clear();
      } else {
        final id = _rows[position].id;
        _open.removeWhere((o) => o == id || o.startsWith('$id/'));
        _cursorId = id;
      }
      _layoutRows();
      if (cursor < 0) _cursorId = _rows.firstOrNull?.id;
    });
    _reveal(cursor < 0 ? 0 : cursor);
  }

  // ---- search ------------------------------------------------------------

  /// Puts the keyboard into the search, its text selected.
  void focusSearch() {
    // The letters typed right after Ctrl+F go into it.
    TypedIntoField.begin(_searchFocus);
    _searchFocus.requestFocus();
    _search.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _search.text.length,
    );
  }

  /// Every node with its folded name and value, in text order.
  List<({String id, List<String> ancestors, String name, String text})>
  _buildIndex() {
    final out =
        <({String id, List<String> ancestors, String name, String text})>[];
    void walk(Iterable<JsonTreeRow> nodes, List<String> ancestors) {
      for (final r in nodes) {
        out.add((
          id: r.id,
          ancestors: ancestors,
          name: searchFold(r.name ?? ''),
          text: r.isContainer ? '' : searchFold(_scalarText(r.value)),
        ));
        if (r.isContainer) walk(_childrenOf(r.value, r), [...ancestors, r.id]);
      }
    }

    walk(_roots, const []);
    return out;
  }

  /// Searches for [text]; with [move] the cursor goes to the first hit.
  void _find(String text, {bool move = true}) {
    final q = searchFold(text.trim());
    if (q.isEmpty) {
      setState(() {
        _query = '';
        _hits = const [];
        _hitIds = const {};
        _hit = -1;
      });
      return;
    }
    final index = _index ??= _buildIndex();
    final hits = <_Hit>[
      for (final n in index)
        if (n.name.contains(q) || n.text.contains(q))
          (id: n.id, ancestors: n.ancestors),
    ];
    setState(() {
      _query = q;
      _hits = hits;
      _hitIds = {for (final h in hits) h.id};
      _hit = -1;
    });
    if (move && hits.isNotEmpty) _goToHit(0);
  }

  /// Goes to the next hit (or, with [back], the previous one), wrapping around.
  void nextMatch({bool back = false}) {
    if (_hits.isEmpty) return;
    final next = _hit < 0
        ? (back ? _hits.length - 1 : 0)
        : (_hit + (back ? -1 : 1)) % _hits.length;
    _goToHit(next < 0 ? _hits.length - 1 : next);
  }

  /// Opens the containers around the hit [i] and puts the cursor on it.
  void _goToHit(int i) {
    final hit = _hits[i];
    setState(() {
      _open.addAll(hit.ancestors);
      _layoutRows();
      _cursorId = hit.id;
      _hit = i;
    });
    _reveal(cursor);
  }

  void _clearSearch() {
    _search.clear();
    _find('');
  }

  // ---- keys ----------------------------------------------------------------

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    if (!node.hasPrimaryFocus) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isAltPressed ||
        keyboard.isControlPressed ||
        keyboard.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final at = cursor;
    if (at < 0) return KeyEventResult.ignored;
    final row = _rows[at];
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.f3) {
      nextMatch(back: keyboard.isShiftPressed);
      return KeyEventResult.handled;
    }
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
        if (row.isContainer && !_open.contains(row.id)) {
          toggle(at);
        } else if (row.isContainer && row.size > 0) {
          moveTo(at + 1);
        }
      case LogicalKeyboardKey.arrowLeft:
        if (row.isContainer && _open.contains(row.id)) {
          toggle(at);
        } else if (row.parent case final parent?) {
          moveTo(_rows.indexWhere((r) => r.id == parent));
        }
      case LogicalKeyboardKey.enter ||
          LogicalKeyboardKey.numpadEnter ||
          LogicalKeyboardKey.space:
        toggle(at);
      case LogicalKeyboardKey.numpadMultiply:
        expandAll(at);
      case LogicalKeyboardKey.numpadSubtract:
        collapseAll(at);
      default:
        switch (event.character) {
          case '*':
            expandAll(at);
          case '-':
            collapseAll(at);
          default:
            return KeyEventResult.ignored;
        }
    }
    return KeyEventResult.handled;
  }

  /// The keys of the search field: Enter and F3 go to the next hit, Shift+Enter
  /// and Shift+F3 to the previous one, ↓ moves into the tree, Esc clears the
  /// search.
  KeyEventResult _onSearchKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isAltPressed ||
        keyboard.isControlPressed ||
        keyboard.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter ||
        key == LogicalKeyboardKey.f3) {
      nextMatch(back: keyboard.isShiftPressed);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowDown && _rows.isNotEmpty) {
      focusNode.requestFocus();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.escape && _search.text.isNotEmpty) {
      _clearSearch();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  // ---- build ---------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    final id = widget.id;
    final gridId = id == null ? null : 'grid:$id';
    final style = GridStyle.of(context);
    final syntax = DsSyntax.of(Theme.of(context).colorScheme);
    final focused = focusNode.hasFocus;
    return CallbackShortcuts(
      bindings: {JsonTree.searchKey: focusSearch},
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _SearchBar(
            id: id,
            controller: _search,
            focusNode: _searchFocus,
            onKey: _onSearchKey,
            onChanged: _find,
            onClear: _clearSearch,
            query: _query,
            hits: _hits.length,
            hit: _hit,
            onNext: () => nextMatch(),
            onPrevious: () => nextMatch(back: true),
            onExpandAll: () => expandAll(),
            onCollapseAll: () => collapseAll(),
          ),
          Expanded(
            child: withSemanticsId(
              gridId,
              Focus(
                focusNode: focusNode,
                autofocus: widget.autofocus,
                onKeyEvent: _onKey,
                onFocusChange: (_) => setState(() {}),
                child: Scrollbar(
                  controller: _scroll,
                  child: ListView.builder(
                    controller: _scroll,
                    itemExtent: DsJsonTree.rowHeight,
                    itemCount: _rows.length,
                    itemBuilder: (context, position) {
                      final row = _rows[position];
                      return withSemanticsId(
                        gridId == null ? null : '$gridId/$position',
                        _RowView(
                          row: row,
                          open: _open.contains(row.id),
                          query: _hitIds.contains(row.id) ? _query : '',
                          syntax: syntax,
                          color: style.rowColor(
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
                        ),
                      );
                    },
                  ),
                ),
              ),
            ),
          ),
          _Footer(row: current, style: style),
        ],
      ),
    );
  }
}

/// The text of a scalar as JSON writes it: a string in quotes with its
/// escapes, a number, `true`, `false`, `null`.
String _scalarText(Object? value) => jsonEncode(value);

/// The search over the tree, «3 з 17», the buttons of the hits and of
/// opening and closing everything (for the mouse: the keyboard has
/// Enter, Shift+Enter, `*` and `-`).
class _SearchBar extends StatelessWidget {
  const _SearchBar({
    required this.id,
    required this.controller,
    required this.focusNode,
    required this.onKey,
    required this.onChanged,
    required this.onClear,
    required this.query,
    required this.hits,
    required this.hit,
    required this.onNext,
    required this.onPrevious,
    required this.onExpandAll,
    required this.onCollapseAll,
  });

  final String? id;
  final TextEditingController controller;
  final FocusNode focusNode;
  final FocusOnKeyEventCallback onKey;
  final ValueChanged<String> onChanged;
  final VoidCallback onClear;
  final String query;
  final int hits;
  final int hit;
  final VoidCallback onNext;
  final VoidCallback onPrevious;
  final VoidCallback onExpandAll;
  final VoidCallback onCollapseAll;

  /// «3 з 17», «Знайдено: 17», «Не знайдено»; empty without a query.
  String get _count => query.isEmpty
      ? ''
      : hits == 0
      ? 'Не знайдено'
      : hit < 0
      ? 'Знайдено: $hits'
      : '${hit + 1} з $hits';

  @override
  Widget build(BuildContext context) {
    final field = id == null ? null : 'field:$id.search';
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: DsSpace.xl,
        vertical: DsSpace.sm,
      ),
      // The search takes the room the buttons leave (up to its maximum width),
      // with its hit count right after it; the buttons to open and close
      // everything are at the right edge. A phone gets a search field it can
      // read, not one squeezed into half the room.
      child: Row(
        children: [
          Expanded(
            child: Row(
              children: [
                Flexible(
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(
                      maxWidth: DsJsonTree.searchMaxWidth,
                    ),
                    child: withSemanticsId(
                      field,
                      Focus(
                        onKeyEvent: onKey,
                        canRequestFocus: false,
                        skipTraversal: true,
                        child: DsSearchField(
                          key: const Key('json-tree-search'),
                          controller: controller,
                          focusNode: focusNode,
                          hint: AppCommands.withKey(
                            context,
                            'Пошук у тексті',
                            const PrimaryActivator(LogicalKeyboardKey.keyF),
                          ),
                          onChanged: onChanged,
                          onClear: controller.text.isEmpty ? null : onClear,
                        ),
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: DsSpace.md),
                Text(
                  _count,
                  key: const Key('json-tree-count'),
                  style: DsText.captionMuted(context),
                ),
                ToolbarIconButton(
                  key: const Key('json-tree-previous'),
                  tooltip: AppCommands.withKey(
                    context,
                    'Попередній збіг',
                    const SingleActivator(
                      LogicalKeyboardKey.enter,
                      shift: true,
                    ),
                  ),
                  icon: DsIcons.chevronUp,
                  inTabOrder: false,
                  onPressed: hits == 0 ? null : onPrevious,
                ),
                ToolbarIconButton(
                  key: const Key('json-tree-next'),
                  tooltip: AppCommands.withKey(
                    context,
                    'Наступний збіг',
                    const SingleActivator(LogicalKeyboardKey.enter),
                  ),
                  icon: DsIcons.chevronDown,
                  inTabOrder: false,
                  onPressed: hits == 0 ? null : onNext,
                ),
              ],
            ),
          ),
          ToolbarIconButton(
            key: const Key('json-tree-expand'),
            tooltip: 'Розгорнути все',
            icon: DsIcons.expandAll,
            inTabOrder: false,
            onPressed: onExpandAll,
          ),
          ToolbarIconButton(
            key: const Key('json-tree-collapse'),
            tooltip: 'Згорнути все',
            icon: DsIcons.collapseAll,
            inTabOrder: false,
            onPressed: onCollapseAll,
          ),
        ],
      ),
    );
  }
}

/// One node: the indentation of its level, the arrow of a container, the
/// name (or the index) and the value in the colours of [DsSyntax], the
/// found pieces marked.
class _RowView extends StatelessWidget {
  const _RowView({
    required this.row,
    required this.open,
    required this.query,
    required this.syntax,
    required this.color,
    required this.onSelect,
    required this.onToggle,
  });

  final JsonTreeRow row;
  final bool open;

  /// The folded query when the node is a hit, else empty.
  final String query;
  final DsSyntax syntax;
  final Color? color;
  final VoidCallback onSelect;
  final VoidCallback onToggle;

  /// [text] in [style] with the pieces that fold to [query] marked.
  List<TextSpan> _marked(String text, TextStyle style) {
    if (query.isEmpty) return [TextSpan(text: text, style: style)];
    final folded = searchFold(text);
    // A fold that changes the length (a rare letter) cannot be mapped back:
    // the whole text is marked then.
    final mark = style.copyWith(
      backgroundColor: syntax.mark,
      fontWeight: DsFontWeight.strong,
    );
    if (folded.length != text.length) {
      return [
        TextSpan(text: text, style: folded.contains(query) ? mark : style),
      ];
    }
    final spans = <TextSpan>[];
    var at = 0;
    while (true) {
      final i = folded.indexOf(query, at);
      if (i < 0) break;
      if (i > at) {
        spans.add(TextSpan(text: text.substring(at, i), style: style));
      }
      spans.add(
        TextSpan(text: text.substring(i, i + query.length), style: mark),
      );
      at = i + query.length;
    }
    if (at < text.length) {
      spans.add(TextSpan(text: text.substring(at), style: style));
    }
    return spans;
  }

  @override
  Widget build(BuildContext context) {
    final base = DsText.body(context).copyWith(fontFamily: DsFont.mono);
    final muted = base.copyWith(color: syntax.punctuation);
    final value = row.value;
    final spans = <TextSpan>[
      if (row.name case final name?)
        ..._marked(name, base.copyWith(color: syntax.name))
      else if (row.index case final i?)
        TextSpan(text: '$i', style: muted),
      if (row.name != null || row.index != null)
        TextSpan(text: ': ', style: muted),
      ...switch (value) {
        final Map<Object?, Object?> m => [
          TextSpan(
            text: m.isEmpty
                ? '{}'
                : '{…} ${counted(m.length, 'поле', 'поля', 'полів')}',
            style: muted,
          ),
        ],
        final List<Object?> l => [
          TextSpan(
            text: l.isEmpty
                ? '[]'
                : '[…] ${counted(l.length, 'елемент', 'елементи', 'елементів')}',
            style: muted,
          ),
        ],
        final String _ => _marked(
          _scalarText(value),
          base.copyWith(color: syntax.string),
        ),
        _ => _marked(_scalarText(value), base.copyWith(color: syntax.literal)),
      },
    ];
    final scheme = Theme.of(context).colorScheme;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onSelect,
      child: ColoredBox(
        color: color ?? scheme.surface,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xl),
          child: Row(
            children: [
              SizedBox(width: row.depth * DsSchema.indent),
              SizedBox(
                width: DsSchema.toggle,
                child: row.isContainer && row.size > 0
                    ? GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: onToggle,
                        child: Icon(
                          open ? DsIcons.chevronDown : DsIcons.chevronRight,
                          size: DsSchema.toggle,
                          color: scheme.onSurfaceVariant,
                        ),
                      )
                    : null,
              ),
              const SizedBox(width: DsSpace.xs),
              Expanded(child: _CutLine(TextSpan(children: spans))),
            ],
          ),
        ),
      ),
    );
  }
}

/// A line of [text] cut with «…» at the edge and shown in full on hover when
/// (and only when) it is cut: `OverflowText` for a coloured text.
class _CutLine extends StatelessWidget {
  const _CutLine(this.text);

  final TextSpan text;

  @override
  Widget build(BuildContext context) {
    final line = Text.rich(text, maxLines: 1, overflow: TextOverflow.ellipsis);
    return LayoutBuilder(
      builder: (context, constraints) {
        if (!constraints.hasBoundedWidth) return line;
        final painter = TextPainter(
          text: TextSpan(
            style: DefaultTextStyle.of(context).style,
            children: [text],
          ),
          maxLines: 1,
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
        )..layout(maxWidth: constraints.maxWidth);
        final cut = painter.didExceedMaxLines;
        painter.dispose();
        if (!cut) return line;
        return Tooltip(
          message: text.toPlainText(),
          excludeFromSemantics: true,
          child: line,
        );
      },
    );
  }
}

/// The line under the tree: the path of the node under the cursor, its value in
/// full (for a container, the count) and the keys.
class _Footer extends StatelessWidget {
  const _Footer({required this.row, required this.style});

  final JsonTreeRow? row;
  final GridStyle style;

  /// The most of the line that the keys may take.
  static const double _keysShare = 0.6;

  @override
  Widget build(BuildContext context) {
    final r = row;
    final value = r == null
        ? ''
        : switch (r.value) {
            final Map<Object?, Object?> m => counted(
              m.length,
              'поле',
              'поля',
              'полів',
            ),
            final List<Object?> l => counted(
              l.length,
              'елемент',
              'елементи',
              'елементів',
            ),
            final v => _scalarText(v),
          };
    final text = r == null
        ? ''
        : [if (r.path.isNotEmpty) r.path, value].join('  ·  ');
    return Container(
      key: const Key('json-tree-footer'),
      height: DsJsonTree.footerHeight,
      decoration: style.footerDecoration,
      padding: const EdgeInsets.symmetric(horizontal: DsSpace.md),
      alignment: AlignmentDirectional.centerStart,
      child: LayoutBuilder(
        builder: (context, constraints) => Row(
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
            if (constraints.maxWidth >= DsSchema.stackedBelow) ...[
              const SizedBox(width: DsSpace.lg),
              // On two lines where one would leave no room for the path.
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxWidth: constraints.maxWidth * _keysShare,
                ),
                child: Text(
                  '→ ← розгорнути й згорнути · * і - — усе під курсором',
                  maxLines: 2,
                  style: DsText.captionMuted(context),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
