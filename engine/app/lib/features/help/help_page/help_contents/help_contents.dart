import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../sections/sections_provider.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../help_book.dart';
import '../../help_markdown.dart';
import '../../help_models.dart';

/// The help's table of contents: two parts in one list, «Можливості програми»
/// (how to work in the program, its pages with their status) and «Облікові
/// правила» (the book: its first page, the areas and, under the open area, its
/// parts). The headings of the open page are listed under it.
///
/// It is one list, not a switch between two: F1 opens a «Можливості програми»
/// page, and the rules of the same area are a few lines below it, with no mode
/// to find first; the search goes through both anyway. The title of a part
/// folds it (Enter or a click), so a long part does not get in the way.
///
/// Keys: ↑ ↓ go to the previous / next entry ([ArrowFocus]), PgUp PgDn move ten
/// entries, Home End go to the first and the last, Ctrl+↑ Ctrl+↓ to the title
/// of the previous / next part; Enter opens the entry or folds the part.
///
/// The contents scroll to the open page's entry once it is there (a page of the
/// book is listed below «Можливості програми», and the book's list arrives
/// after the page).
///
/// The heading of the section that the page's reader is in ([section]) is
/// filled like the selected entry; as the page scrolls, long contents scroll
/// too, so that the heading stays in sight.
class HelpContents extends ConsumerStatefulWidget {
  const HelpContents({
    super.key,
    required this.features,
    required this.current,
    required this.headings,
    required this.onOpen,
    this.search,
    this.entryFocus,
    this.section,
  });

  /// The anchor of the open page's section that the reader is in
  /// (`HelpReaderHandle.section`); `null` if none is marked.
  final ValueListenable<String?>? section;

  /// The «Можливості програми» pages; `null` if not loaded (not yet, or never:
  /// the page itself says why).
  final List<HelpPageMeta>? features;

  /// The open page's id.
  final String? current;

  /// The headings of the open page.
  final List<HelpHeading> headings;
  final void Function(String id, {String? anchor}) onOpen;

  /// The search field above the list; `null` if it is elsewhere (phone).
  final Widget? search;

  /// The focus node of the open page's entry (of the first entry when none is
  /// open): F6 moves the keyboard here.
  final FocusNode? entryFocus;

  @override
  ConsumerState<HelpContents> createState() => _HelpContentsState();
}

class _HelpContentsState extends ConsumerState<HelpContents> {
  /// The focus node of each entry, by its key, and the order of the entries in
  /// the list.
  final _nodes = <String, FocusNode>{};
  var _order = <FocusNode>[];
  final _titles = <FocusNode>[];

  /// The page whose entry the contents have been scrolled to.
  String? _shownFor;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(_onFocus);
    widget.section?.addListener(_onSection);
  }

  @override
  void didUpdateWidget(HelpContents oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.section != widget.section) {
      oldWidget.section?.removeListener(_onSection);
      widget.section?.addListener(_onSection);
    }
  }

  /// The reader is now in another section: its heading gets the fill and is
  /// brought into sight. The contents move only if it is out of sight, and then
  /// by the smallest step; the keyboard stays where it is.
  void _onSection() {
    if (!mounted) return;
    setState(() {});
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final anchor = widget.section?.value;
      if (!mounted || anchor == null) return;
      final ctx = _nodes['toc-${widget.current}-$anchor']?.context;
      final box = ctx?.findRenderObject();
      if (box is RenderBox && box.attached && box.hasSize) {
        // Scrolls smoothly, like every scroll to a target (immediately when the
        // system asks for no animations). If the section changes again during
        // the motion, it turns toward the new heading.
        box.showOnScreen(
          rect: (Offset.zero & box.size).inflate(DsSpace.md),
          duration: DsMotion.of(context, DsDuration.scroll),
          curve: DsMotion.standard,
        );
      }
    });
  }

  @override
  void dispose() {
    widget.section?.removeListener(_onSection);
    FocusManager.instance.removeListener(_onFocus);
    for (final n in _nodes.values) {
      n.dispose();
    }
    super.dispose();
  }

  /// However the keyboard reached an entry (↑ ↓, Home, End, PgUp, PgDn, Ctrl+↑
  /// ↓, F6, a page being opened), the entry is shown whole with a little room
  /// around it, so the focus frame is never out of sight and Enter never folds
  /// a part you cannot see.
  void _onFocus() {
    final focused = FocusManager.instance.primaryFocus;
    if (focused == null ||
        !(_order.contains(focused) || focused == widget.entryFocus)) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final ctx = focused.context;
      if (!mounted || ctx == null || !ctx.mounted || !focused.hasFocus) {
        return;
      }
      final box = ctx.findRenderObject();
      if (box is RenderBox && box.attached && box.hasSize) {
        box.showOnScreen(rect: (Offset.zero & box.size).inflate(DsSpace.md));
      }
    });
  }

  static HelpPart _partOf(String? id) =>
      isBookPage(id) ? HelpPart.book : HelpPart.features;

  FocusNode _node(String key) =>
      _nodes.putIfAbsent(key, () => FocusNode(debugLabel: 'help.toc.$key'));

  KeyEventResult _onKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final order = _order.where((n) => n.context != null).toList();
    if (order.isEmpty) return KeyEventResult.ignored;
    final at = order.indexWhere((n) => n.hasPrimaryFocus);
    final ctrl = HardwareKeyboard.instance.isControlPressed;
    final key = event.logicalKey;
    FocusNode? to;
    if (key == LogicalKeyboardKey.home) {
      to = order.first;
    } else if (key == LogicalKeyboardKey.end) {
      to = order.last;
    } else if (key == LogicalKeyboardKey.pageDown) {
      to = order[(at + 10).clamp(0, order.length - 1)];
    } else if (key == LogicalKeyboardKey.pageUp) {
      to = order[(at - 10).clamp(0, order.length - 1)];
    } else if (ctrl &&
        (key == LogicalKeyboardKey.arrowDown ||
            key == LogicalKeyboardKey.arrowUp)) {
      final titles = _titles.where((n) => n.context != null).toList();
      final here = at < 0 ? -1 : at;
      final down = key == LogicalKeyboardKey.arrowDown;
      final pos = [for (final t in titles) order.indexOf(t)];
      for (var i = 0; i < titles.length; i++) {
        final j = down ? i : titles.length - 1 - i;
        if (down ? pos[j] > here : pos[j] < here) {
          to = titles[j];
          break;
        }
      }
      to ??= titles.isEmpty ? null : (down ? titles.last : titles.first);
    }
    if (to == null) return KeyEventResult.ignored;
    to.requestFocus();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final features = widget.features;
    final current = widget.current;
    final headings = widget.headings;
    final onOpen = widget.onOpen;
    final search = widget.search;
    final entryFocus = widget.entryFocus;
    final section = widget.section?.value;
    final featureNodes = <FocusNode>[];
    final bookNodes = <FocusNode>[];
    var sink = featureNodes;
    final used = <String>{};
    FocusNode track(String key, FocusNode? own) {
      final n = own ?? _node(key);
      if (own == null) used.add(key);
      sink.add(n);
      return n;
    }

    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final kind = ref.watch(orgProfileProvider).kind;
    final folded = ref.watch(helpFoldedPartsProvider);
    final bookAsync = ref.watch(bookIndexProvider);
    final pages = features;
    var focusGiven = false;
    var selectedShown = false;
    FocusNode focusFor(String key, bool selected) {
      if (selected && !focusGiven && entryFocus != null) {
        focusGiven = true;
        selectedShown = true;
        return track(key, entryFocus);
      }
      return track(key, null);
    }

    List<Widget> headingsOf(String id) => [
      if (id == current)
        for (final h in headings)
          if (h.level >= 2 && h.level <= 3)
            HelpTocEntry(
              key: Key('help-toc-${h.anchor}'),
              focusNode: track('toc-$id-${h.anchor}', null),
              indent: h.level == 2 ? 2 : 3,
              label: helpHeadingLabel(h.text),
              small: true,
              selected: h.anchor == section,
              onTap: () => onOpen(id, anchor: h.anchor),
            ),
    ];

    final featureEntries = <Widget>[
      if (pages != null)
        for (final p in pages) ...[
          HelpTocEntry(
            key: Key('help-page-${p.id}'),
            page: p.id,
            focusNode: focusFor('page-${p.id}', p.id == current),
            label: p.title,
            selected: p.id == current,
            muted: !(p.orgKinds.isEmpty || p.orgKinds.contains(kind.wire)),
            trailing: StatusPill(
              tone: switch (p.status) {
                PageStatus.ready => StatusTone.success,
                PageStatus.partial => StatusTone.warning,
                PageStatus.planned => StatusTone.neutral,
              },
              label: p.status.label,
            ),
            onTap: () => onOpen(p.id),
          ),
          ...headingsOf(p.id),
        ],
    ];

    sink = bookNodes;
    final book = bookAsync.value;
    final currentArea = book is BookReady && current != null
        ? book.areaOf(current)
        : null;
    final bookEntries = <Widget>[
      if (book case final BookReady b) ...[
        if (b.root case final root?) ...[
          HelpTocEntry(
            key: const Key('help-page-book'),
            page: root.id,
            focusNode: focusFor('page-${root.id}', root.id == current),
            label: root.title,
            selected: root.id == current,
            onTap: () => onOpen(root.id),
          ),
          ...headingsOf(root.id),
        ],
        for (final area in b.areas) ...[
          HelpTocEntry(
            key: Key('help-page-${area.id}'),
            page: area.id,
            focusNode: focusFor('page-${area.id}', area.id == current),
            label: area.title,
            selected: area.id == current,
            onTap: () => onOpen(area.id),
          ),
          ...headingsOf(area.id),
          if (area.id == currentArea?.id)
            for (final part in b.childrenOf(area.id)) ...[
              HelpTocEntry(
                key: Key('help-page-${part.id}'),
                page: part.id,
                focusNode: focusFor('page-${part.id}', part.id == current),
                indent: 2,
                label: b.shortTitle(part),
                selected: part.id == current,
                onTap: () => onOpen(part.id),
              ),
              ...headingsOf(part.id),
            ],
        ],
      ] else if (bookAsync.hasError)
        _Note(
          key: const Key('help-book-note'),
          text: 'Облікові правила не завантажено.',
          onRetry: () => ref.invalidate(bookIndexProvider),
        ),
    ];
    // The book part appears only when the server provides it (a module of
    // another edition brings it): the open build, a server before login and an
    // older server show only «Можливості програми», with no title and no line
    // about a book they do not have.
    final hasBook = book is BookReady || bookAsync.hasError;

    final order = <FocusNode>[];
    final titles = <FocusNode>[];
    Widget part(HelpPart p, List<Widget> entries, List<FocusNode> nodes) {
      final isFolded = folded.contains(p);
      // If the open page has no entry (a search, a page not in the contents, a
      // folded part), F6 goes to the first title.
      final own = p == HelpPart.features && !focusGiven ? entryFocus : null;
      final title = own ?? _node('part-${p.name}');
      if (own == null) used.add('part-${p.name}');
      titles.add(title);
      order
        ..add(title)
        ..addAll(isFolded ? const [] : nodes);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PartTitle(
            key: Key('help-part-${p.name}'),
            focusNode: title,
            label: p.label,
            folded: isFolded,
            onTap: () => ref.read(helpFoldedPartsProvider.notifier).toggle(p),
          ),
          if (!isFolded) ...entries,
        ],
      );
    }

    final partsColumn = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        part(HelpPart.features, featureEntries, featureNodes),
        if (hasBook) part(HelpPart.book, bookEntries, bookNodes),
      ],
    );
    _order = order;
    _titles
      ..clear()
      ..addAll(titles);
    final stale = [
      for (final k in _nodes.keys)
        if (!used.contains(k)) k,
    ];
    final selected = selectedShown && !folded.contains(_partOf(current));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      for (final k in stale) {
        if (!used.contains(k)) _nodes.remove(k)?.dispose();
      }
      final ctx = entryFocus?.context;
      if (mounted && selected && _shownFor != current && ctx != null) {
        _shownFor = current;
        unawaited(Scrollable.ensureVisible(ctx, alignment: 0.3));
      }
    });
    return Container(
      color: scheme.surfaceContainerLow,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (search case final field?) ...[
            Padding(padding: const EdgeInsets.all(DsSpace.lg), child: field),
            const Divider(),
          ],
          Expanded(
            child: Focus(
              canRequestFocus: false,
              skipTraversal: true,
              includeSemantics: false,
              onKeyEvent: _onKey,
              child: ArrowFocus(
                order: ArrowFocusOrder.reading,
                child: FocusTraversalGroup(
                  child: SingleChildScrollView(
                    key: const Key('help-contents-list'),
                    padding: const EdgeInsets.only(bottom: DsSpace.lg),
                    child: partsColumn,
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// The folded parts of the contents, for the run of the program.
final helpFoldedPartsProvider =
    NotifierProvider<HelpFoldedParts, Set<HelpPart>>(HelpFoldedParts.new);

class HelpFoldedParts extends Notifier<Set<HelpPart>> {
  @override
  Set<HelpPart> build() => const {};

  void toggle(HelpPart part) => state = state.contains(part)
      ? ({...state}..remove(part))
      : {...state, part};
}

class _PartTitle extends StatelessWidget {
  const _PartTitle({
    super.key,
    required this.label,
    required this.folded,
    required this.onTap,
    this.focusNode,
  });

  final FocusNode? focusNode;
  final String label;
  final bool folded;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Semantics(
    expanded: !folded,
    // Uses a separate Material, so that the focus and hover ink is painted here
    // and not under the contents' colour, where it was not visible.
    child: Material(
      type: MaterialType.transparency,
      child: InkWell(
        focusNode: focusNode,
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(
            DsSpace.md,
            DsSpace.lg,
            DsSpace.md,
            DsSpace.sm,
          ),
          child: Row(
            children: [
              Icon(
                folded ? Icons.chevron_right : Icons.expand_more,
                size: DsSize.fieldIcon,
              ),
              const SizedBox(width: DsSpace.xs),
              Expanded(child: Text(label, style: DsText.strong(context))),
            ],
          ),
        ),
      ),
    ),
  );
}

/// A contents entry: a page of «Можливості програми», a page of the book or a
/// heading of the open page; [selected] marks the open page or the section the
/// reader is in.
class HelpTocEntry extends StatelessWidget {
  const HelpTocEntry({
    super.key,
    required this.label,
    required this.onTap,
    this.focusNode,
    this.indent = 1,
    this.selected = false,
    this.muted = false,
    this.small = false,
    this.trailing,
    this.page,
  });

  /// The page the entry opens, `item:help:<id>` in the semantics tree (a `/` in
  /// a book page id becomes `.`: `item:help:book.trade.trade-1`).
  final String? page;
  final String label;
  final VoidCallback onTap;
  final FocusNode? focusNode;

  /// 1 — a page, 2 — a part of an area or a heading `##`, 3 — `###`.
  final int indent;
  final bool selected;
  final bool muted;
  final bool small;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final style = small
        ? theme.textTheme.bodySmall?.copyWith(
            fontWeight: selected ? DsFontWeight.medium : null,
          )
        : TextStyle(
            fontWeight: selected ? DsFontWeight.strong : null,
            color: muted ? scheme.outline : null,
          );
    final id = page;
    return withSemanticsId(
      id == null ? null : 'item:help:${id.replaceAll('/', '.')}',
      _material(scheme, style),
    );
  }

  Widget _material(ColorScheme scheme, TextStyle? style) {
    return Material(
      color: selected ? scheme.secondaryContainer : Colors.transparent,
      child: InkWell(
        focusNode: focusNode,
        onTap: onTap,
        child: Padding(
          padding: EdgeInsetsDirectional.fromSTEB(
            12.0 + 16.0 * (indent - 1),
            small ? 4 : 8,
            12,
            small ? 4 : 8,
          ),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  label,
                  style: style,
                  maxLines: small ? 2 : 3,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              ?trailing,
            ],
          ),
        ),
      ),
    );
  }
}

class _Note extends StatelessWidget {
  const _Note({super.key, required this.text, this.onRetry});

  final String text;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      DsSpace.lg,
      DsSpace.xs,
      DsSpace.lg,
      DsSpace.sm,
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(text, style: DsText.muted(context)),
        if (onRetry case final retry?)
          TextButton(onPressed: retry, child: const Text('Повторити')),
      ],
    ),
  );
}
