import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/ui/overflow_text/overflow_text.dart';
import '../../../../core/models/sections.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/input_mode/input_mode.dart';
import '../../menu_layout.dart';
import '../workspace_focus.dart';

/// The «Усе в розділі» index of a section's workplace: every journal, catalog,
/// report, processor and regulated form in the section menu, by group in menu
/// order. A journal has «+» (Ins on its row does the same), a report has its «в
/// обране» star (Ctrl+D on its row). The index is one Tab stop; ↑ ↓ move
/// through the entries of every group in sequence.
///
/// [accordion] (a phone): each group is folded into a «Документи · 5» row; a
/// tap (Enter, Space, →) unfolds one in place and folds it back (←); ↑ ↓ move
/// through the group rows and the entries of the open ones. [columns]: the
/// groups side by side (under the main column of a tablet, in a very wide
/// window). In touch mode every entry is at least [DsSize.touchTarget] high.
class SectionIndex extends StatefulWidget {
  const SectionIndex({
    super.key,
    required this.section,
    required this.favourites,
    required this.onOpen,
    required this.onCreate,
    required this.onStar,
    this.columns = 1,
    this.accordion = false,
    this.unfolded = false,
    this.title = 'Усе в розділі',
    this.titleIcon,
    this.whole = false,
  });

  final SectionInfo section;

  /// The title over the groups; `null` where the page has already named them.
  final String? title;
  final IconData? titleIcon;

  /// Whether every group is a tile of its own: a page of many short topics
  /// («Адміністрування») is read by their names, so none of them continues in
  /// the next column without its own.
  final bool whole;

  /// Codes of the favourite reports.
  final List<String> favourites;
  final ValueChanged<SectionItem> onOpen;

  /// «+» of a journal and Ins on its row.
  final ValueChanged<SectionItem> onCreate;

  /// Adds the report to favourites or removes it.
  final ValueChanged<String> onStar;

  /// Columns of groups: two in a very wide window, two to four under the
  /// main column.
  final int columns;

  /// The groups fold to their rows (a phone).
  final bool accordion;

  /// Whether the groups of the [accordion] start unfolded: in a section whose
  /// page is the index alone («Довідники», «Адміністрування»), folded groups
  /// would leave the page empty.
  final bool unfolded;

  @override
  State<SectionIndex> createState() => SectionIndexState();
}

class SectionIndexState extends State<SectionIndex> {
  final _focus = RovingFocus('workspace-index');

  /// Moves keyboard focus to the entry where Tab stops; `false` if there is
  /// none.
  bool focus() => _focus.focus();

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  /// The groups on a phone that the user folded or unfolded against
  /// [SectionIndex.unfolded], by their codes.
  final _toggled = <String>{};

  bool _isOpen(String code) => widget.unfolded != _toggled.contains(code);

  /// The position of group [code]'s row in the order of the entries.
  final _headerAt = <String, int>{};

  @override
  Widget build(BuildContext context) {
    final section = widget.section;
    final accordion = widget.accordion;
    final touch = InputModeScope.of(context) == InputMode.touch;
    var index = 0;
    // The entries a finger or an arrow can currently reach: on a phone, the
    // group rows and the entries of the open groups.
    final reachable = <int>[];
    _headerAt.clear();
    final groups = <Widget>[];
    final rowsOf = <List<Widget>>[];
    for (final g in section.groups) {
      final open = !accordion || _isOpen(g.code);
      int? header;
      if (accordion) {
        header = index++;
        _headerAt[g.code] = header;
        reachable.add(header);
      }
      final rows = <Widget>[];
      for (final item in g.items) {
        final at = index++;
        if (open) reachable.add(at);
        rows.add(
          _ItemRow(
            item: item,
            focusNode: _focus.node(at),
            tall: touch || accordion,
            onOpen: () => widget.onOpen(item),
            onCreate: item.kind == MenuItemKind.document && item.create
                ? () => widget.onCreate(item)
                : null,
            favourite: item.kind == MenuItemKind.report
                ? widget.favourites.contains(item.code)
                : null,
            onStar: item.kind == MenuItemKind.report
                ? () => widget.onStar(item.code)
                : null,
          ),
        );
      }
      rowsOf.add(rows);
      groups.add(
        accordion
            ? _FoldedGroup(
                key: Key('section-group-${g.code}'),
                group: g,
                open: open,
                focusNode: _focus.node(header!),
                onToggle: () => _toggle(g.code),
                rows: rows,
              )
            : _Group(key: Key('section-group-${g.code}'), group: g, rows: rows),
      );
    }
    final count = index;
    _focus.keep(count);
    final body = widget.columns <= 1
        ? Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (i, g) in groups.indexed) ...[
                if (i > 0 && !accordion)
                  const SizedBox(height: DsWorkspace.indexGroupGap),
                g,
              ],
            ],
          )
        : _columns(context, section.groups, rowsOf);
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, e) => accordion
          ? _onAccordionKey(e, reachable)
          : _focus.onKey(e, count: count, columns: 1),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (widget.title case final title?)
            Padding(
              padding: _titleInset,
              child: SectionTitle(
                title,
                icon: widget.titleIcon,
                key: const Key('ws-index-title'),
              ),
            ),
          if (!section.visible)
            Padding(
              padding: const EdgeInsets.only(top: DsSpace.sm),
              child: Text(
                'Розділ показано, бо ввімкнено «Показати всі розділи»: '
                '${section.hiddenReason ?? 'організація його не використовує'}.',
                style: DsText.captionMuted(context),
              ),
            ),
          if (widget.title != null || !section.visible)
            SizedBox(height: accordion ? DsSpace.xs : DsWorkspace.titleGap),
          body,
        ],
      ),
    );
  }

  /// Lays the groups out in [widget.columns] side-by-side columns, like
  /// newspaper columns: down the first column and on to the next, all as short
  /// as the entries allow ([_fill]). A long group continues at the top of the
  /// next column (without repeating its title), and a short one leaves no gap
  /// beside a long one. The order of the entries, and of ↑ ↓, is the menu order.
  Widget _columns(
    BuildContext context,
    List<SectionGroup> groups,
    List<List<Widget>> rowsOf,
  ) {
    final whole = widget.whole;
    final sizes = [for (final rows in rowsOf) rows.length];
    // Whole groups take no more columns than there are groups.
    final columns = whole
        ? math.max(1, math.min(widget.columns, groups.length))
        : widget.columns;
    var total = 0.0;
    for (final n in sizes) {
      total += _titleWeight + n;
    }
    // The lowest height at which the entries fit into the columns: from the
    // even share up, by half an entry (at the height of everything one column
    // is enough).
    final fill = whole ? _stack : _fill;
    var height = (total / columns * 2).ceil() / 2;
    var slices = fill(sizes, height);
    while (slices.length > columns && height < total) {
      height += 0.5;
      slices = fill(sizes, height);
    }
    final split = <List<Widget>>[
      for (final column in slices)
        [
          for (final (:group, :from, :to) in column)
            _Group(
              key: Key(
                from == 0
                    ? 'section-group-${groups[group].code}'
                    : 'section-group-${groups[group].code}-$from',
              ),
              group: groups[group],
              titled: from == 0,
              rows: rowsOf[group].sublist(from, to),
            ),
        ],
    ];
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (var c = 0; c < columns; c++) ...[
          if (c > 0)
            SizedBox(width: whole ? DsPage.gap : DsWorkspace.indexColumnGap),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (c < split.length)
                  for (final (i, g) in split[c].indexed) ...[
                    if (i > 0 && (g as _Group).titled)
                      const SizedBox(height: DsWorkspace.indexGroupGap),
                    if (whole)
                      DsCard(
                        margin: EdgeInsets.zero,
                        child: Padding(
                          padding: const EdgeInsets.all(
                            DsWorkspace.indexPadding,
                          ),
                          child: g,
                        ),
                      )
                    else
                      g,
                  ],
              ],
            ),
          ),
        ],
      ],
    );
  }

  /// How much a group title weighs against an entry: about one and a half.
  static const double _titleWeight = 1.5;

  /// The groups of [sizes] in columns at most [height] high (in entries), each
  /// whole in its column; a group higher than that stands alone.
  static List<List<({int group, int from, int to})>> _stack(
    List<int> sizes,
    double height,
  ) {
    final columns = <List<({int group, int from, int to})>>[[]];
    var load = 0.0;
    for (final (group, size) in sizes.indexed) {
      final weight = _titleWeight + size;
      if (columns.last.isNotEmpty && load + weight > height) {
        columns.add([]);
        load = 0;
      }
      columns.last.add((group: group, from: 0, to: size));
      load += weight;
    }
    return columns;
  }

  /// The entries of groups of [sizes] in columns at most [height] high (in
  /// entries). A title never stands alone at the bottom of a column, nor with a
  /// single one of its many entries, and a group does not leave a single entry
  /// for the next column.
  static List<List<({int group, int from, int to})>> _fill(
    List<int> sizes,
    double height,
  ) {
    final columns = <List<({int group, int from, int to})>>[[]];
    var load = 0.0;
    for (final (group, size) in sizes.indexed) {
      var from = 0;
      do {
        final title = from == 0 ? _titleWeight : 0.0;
        final left = size - from;
        var take = (height - load - title).floor().clamp(0, left);
        if (left - take == 1) take--;
        final least = math.min(2, left);
        if (take < least) {
          if (columns.last.isNotEmpty) {
            columns.add([]);
            load = 0;
            continue;
          }
          take = least;
        }
        columns.last.add((group: group, from: from, to: from + take));
        load += title + take;
        from += take;
      } while (from < size);
    }
    return columns;
  }

  /// Unfolds group [code] or folds it back; if the keyboard focus is inside a
  /// folding group, it moves to the group's row.
  void _toggle(String code) {
    final header = _headerAt[code];
    setState(() {
      if (!_toggled.remove(code)) _toggled.add(code);
    });
    if (header == null || _isOpen(code)) return;
    final inside = _focus.focusedIndex;
    if (inside != null && inside != header) _focus.node(header).requestFocus();
  }

  /// The keys of the folded index: ↑ ↓ Home End over the [reachable]
  /// entries; → unfolds the group of the focused row, ← folds the group the
  /// focus is in.
  KeyEventResult _onAccordionKey(KeyEvent event, List<int> reachable) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keys = HardwareKeyboard.instance;
    if (keys.isControlPressed ||
        keys.isAltPressed ||
        keys.isMetaPressed ||
        keys.isShiftPressed) {
      return KeyEventResult.ignored;
    }
    final at = _focus.focusedIndex;
    if (at == null) return KeyEventResult.ignored;
    final pos = reachable.indexOf(at);
    if (pos < 0) return KeyEventResult.ignored;
    // The group the entry belongs to: the last row of a group before it.
    String? groupOf(int entry) {
      String? found;
      for (final MapEntry(:key, :value) in _headerAt.entries) {
        if (value <= entry) found = key;
      }
      return found;
    }

    final int? to = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowUp => pos > 0 ? reachable[pos - 1] : null,
      LogicalKeyboardKey.arrowDown =>
        pos + 1 < reachable.length ? reachable[pos + 1] : null,
      LogicalKeyboardKey.home => reachable.first,
      LogicalKeyboardKey.end => reachable.last,
      _ => null,
    };
    if (to != null) {
      _focus.node(to).requestFocus();
      return KeyEventResult.handled;
    }
    final group = groupOf(at);
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowRight when group != null && !_isOpen(group):
        _toggle(group);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowLeft when group != null && _isOpen(group):
        _toggle(group);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowUp ||
          LogicalKeyboardKey.arrowDown ||
          LogicalKeyboardKey.arrowLeft ||
          LogicalKeyboardKey.arrowRight:
        return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }
}

/// The titles of the index start where the pictograms of its entries do.
const _titleInset = EdgeInsets.symmetric(horizontal: DsSpace.sm);

/// A group of the index: its name and its entries.
class _Group extends StatelessWidget {
  const _Group({
    super.key,
    required this.group,
    required this.rows,
    this.titled = true,
  });

  final SectionGroup group;
  final List<Widget> rows;

  /// Whether the group starts here (with its title); `false` if it continues
  /// from the previous column.
  final bool titled;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (titled)
        Padding(
          padding: _titleInset.copyWith(bottom: DsSpace.xs),
          child: SectionTitle.minor(group.label),
        ),
      ...rows,
    ],
  );
}

/// An index group on a phone: a «Документи · 5 ⌄» row that a finger unfolds,
/// with its entries below, unfolding and folding smoothly ([DsDuration.expand],
/// [DsDuration.collapse]). A folded group keeps its entries built, but they
/// take no taps, focus or room.
class _FoldedGroup extends StatelessWidget {
  const _FoldedGroup({
    super.key,
    required this.group,
    required this.open,
    required this.focusNode,
    required this.onToggle,
    required this.rows,
  });

  final SectionGroup group;
  final bool open;
  final FocusNode focusNode;
  final VoidCallback onToggle;
  final List<Widget> rows;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final header = InkWell(
      key: Key('section-group-toggle-${group.code}'),
      focusNode: focusNode,
      onTap: onToggle,
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: DsSize.touchTarget),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.sm),
          child: Row(
            children: [
              Expanded(
                child: Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(
                        text: group.label,
                        style: DsText.strong(context),
                      ),
                      TextSpan(
                        text: ' · ${group.items.length}',
                        style: DsText.muted(context),
                      ),
                    ],
                  ),
                ),
              ),
              AnimatedRotation(
                turns: open ? 0.5 : 0,
                duration: DsMotion.of(
                  context,
                  open ? DsDuration.expand : DsDuration.collapse,
                ),
                curve: DsMotion.standard,
                child: Icon(
                  DsIcons.chevronDown,
                  size: DsSize.iconLg,
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        withSemanticsId(
          'action:section-group-${group.code}',
          Semantics(
            button: true,
            expanded: open,
            label: '${group.label}: ${group.items.length}',
            excludeSemantics: true,
            onTap: onToggle,
            child: header,
          ),
        ),
        _Fold(
          open: open,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: rows,
          ),
        ),
      ],
    );
  }
}

/// [child], either unfolded below its row or folded away entirely.
class _Fold extends StatefulWidget {
  const _Fold({required this.open, required this.child});

  final bool open;
  final Widget child;

  @override
  State<_Fold> createState() => _FoldState();
}

class _FoldState extends State<_Fold> with SingleTickerProviderStateMixin {
  late final AnimationController _controller = AnimationController(
    vsync: this,
    duration: DsDuration.expand,
    reverseDuration: DsDuration.collapse,
    value: widget.open ? 1 : 0,
  );

  late final Animation<double> _size = CurvedAnimation(
    parent: _controller,
    curve: DsMotion.standard,
    reverseCurve: DsMotion.standardReverse,
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _controller
      ..duration = DsMotion.of(context, DsDuration.expand)
      ..reverseDuration = DsMotion.of(context, DsDuration.collapse);
  }

  @override
  void didUpdateWidget(_Fold old) {
    super.didUpdateWidget(old);
    if (widget.open != old.open) {
      widget.open ? _controller.forward() : _controller.reverse();
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SizeTransition(
    sizeFactor: _size,
    alignment: Alignment.topCenter,
    child: IgnorePointer(
      ignoring: !widget.open,
      child: ExcludeFocus(
        excluding: !widget.open,
        child: ExcludeSemantics(excluding: !widget.open, child: widget.child),
      ),
    ),
  );
}

class _ItemRow extends StatelessWidget {
  const _ItemRow({
    required this.item,
    required this.onOpen,
    required this.focusNode,
    this.tall = false,
    this.onCreate,
    this.favourite,
    this.onStar,
  });

  final SectionItem item;
  final VoidCallback onOpen;
  final FocusNode focusNode;

  /// A row a finger opens: at least [DsSize.touchTarget] high.
  final bool tall;
  final VoidCallback? onCreate;

  /// Whether the report is a favourite; `null` if the entry is not a report.
  final bool? favourite;
  final VoidCallback? onStar;

  /// Ctrl+D, the same key as in «Усі звіти».
  static const starKey = PrimaryActivator(LogicalKeyboardKey.keyD);

  IconData get _icon =>
      menuItemIcon(item.code) ??
      switch (item.kind) {
        MenuItemKind.document => DsIcons.journal,
        MenuItemKind.catalog => DsIcons.book,
        MenuItemKind.report => DsIcons.report,
        MenuItemKind.processor => DsIcons.run,
      };

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final hint = item.hint;
    // The line under the name: under it for a finger, in the tooltip for the
    // mouse (a row of the index keeps one line).
    final hintUnder = tall && hint != null;
    // One line: a name too long for it is shown whole on hover, in the tooltip
    // of its hint if it has one, otherwise in its own.
    final Widget name = tall
        ? Text(item.label)
        : hint == null
        ? OverflowText(item.label)
        : Text(item.label, maxLines: 1, overflow: TextOverflow.ellipsis);
    final row = InkWell(
      key: Key('section-item-${item.kind.name}-${item.code}'),
      focusNode: focusNode,
      onTap: onOpen,
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      child: ConstrainedBox(
        constraints: BoxConstraints(
          minHeight: tall ? DsSize.touchTarget : DsWorkspace.indexRow,
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.sm),
          child: Row(
            children: [
              Icon(
                _icon,
                size: DsSize.iconSm,
                color: theme.colorScheme.onSurfaceVariant,
              ),
              const SizedBox(width: DsSpace.md),
              Expanded(
                child: hintUnder
                    ? Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          name,
                          Text(hint, style: DsText.captionMuted(context)),
                        ],
                      )
                    : hint == null
                    ? name
                    : Tooltip(message: '${item.label}\n$hint', child: name),
              ),
              if (onCreate != null)
                ToolbarIconButton(
                  key: Key('section-create-${item.code}'),
                  tooltip: AppCommands.withKey(
                    context,
                    'Створити',
                    AppCommands.create,
                  ),
                  onPressed: onCreate,
                  icon: DsIcons.add,
                  dense: true,
                  touchTarget: true,
                  // Ins on the row is its key: Tab does not stop here
                  inTabOrder: false,
                ),
              if (favourite case final fav?)
                ToolbarIconButton(
                  key: Key('section-fav-${item.code}'),
                  tooltip: AppCommands.withKey(
                    context,
                    fav ? 'Вилучити з обраного' : 'Додати до обраного',
                    starKey,
                  ),
                  onPressed: onStar,
                  icon: fav ? DsIcons.starred : DsIcons.star,
                  color: fav ? theme.colorScheme.favourite : null,
                  // The small form of the button keeps the row's height; a
                  // finger gets a square of DsSize.touchTarget.
                  dense: true,
                  touchTarget: true,
                  // Ctrl+D on the row is its key: Tab does not stop here
                  inTabOrder: false,
                ),
            ],
          ),
        ),
      ),
    );
    final keyed = CallbackShortcuts(
      bindings: {starKey: ?onStar, AppCommands.create: ?onCreate},
      child: row,
    );
    return withSemanticsId(
      'item:${item.kind.name}:${item.code}',
      item.visible ? keyed : Opacity(opacity: 0.5, child: keyed),
    );
  }
}
