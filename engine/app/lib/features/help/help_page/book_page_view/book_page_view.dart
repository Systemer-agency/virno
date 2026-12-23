import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/actions/push_page.dart';
import '../../../../core/ui/async_view/async_view.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/page_frame/page_frame.dart';
import '../../../../shell/routes.dart';
import '../../help_book.dart';
import '../../help_markdown.dart';
import '../../help_models.dart';
import '../help_page.dart';
import '../help_table/help_table.dart';

/// A page of the book of accounting rules in the help. Its parts arrive one
/// after another ([bookPageProvider]), and each is shown as soon as it arrives.
/// The page is a lazy list of its pieces ([bookItems]), so a 490 КБ page with
/// hundreds of tables is not laid out all at once. The tables scroll sideways
/// on their own ([helpStyleSheet]); the page does not.
///
/// A link to another page of the book or of «Можливості програми» opens there
/// ([onLink]); a heading on the same page is scrolled to
/// ([BookPageViewState.showAnchor]); a link to a file of the repository (a YAML
/// case, a rule's source) is shown as its text, without the link, because the
/// program does not have those files.
class BookPageView extends ConsumerStatefulWidget {
  const BookPageView({
    super.key,
    required this.id,
    required this.onLink,
    required this.focusNode,
    this.anchor,
    this.onBack,
    this.actions = const [],
    this.handle,
  });

  /// The section and the search on the page ([HelpReader.handle]).
  final HelpReaderHandle? handle;

  /// `book`, `book/trade`, `book/trade/trade-1`.
  final String id;

  /// The heading to show first.
  final String? anchor;

  /// A link to another page.
  final ValueChanged<HelpLinkTarget> onLink;

  /// The text's focus node ([HelpReader]), for the scrolling and copying keys.
  final FocusNode focusNode;

  /// The help's «Назад» (`PageFrame.onBack`): the frame's «←», the keys and the
  /// system «назад»; `null` means no «←».
  final VoidCallback? onBack;
  final List<Widget> actions;

  @override
  ConsumerState<BookPageView> createState() => BookPageViewState();
}

class BookPageViewState extends ConsumerState<BookPageView>
    implements ReaderPieces {
  final _scroll = ScrollController();

  /// Keys of the items built so far: the offsets of the built ones guide
  /// the jump to an item not built yet.
  final _keys = <int, GlobalKey>{};

  /// What [_items] are made of: the text and the list of the pages (a link
  /// is a link only once the list has come).
  (String, BookReady?)? _itemsOf;
  var _items = const <BookItem>[];
  var _blocks = const <HelpBlock>[];
  var _anchorAt = const <String, int>{};

  /// Whether each item has a link or a button ([mayHaveTargets]).
  var _withTargets = const <bool>[];

  /// Each item's text as it reads ([textOf]).
  var _texts = const <String>[];

  /// The blocks of the just-copied rule, highlighted for a moment.
  var _lit = const <int>{};
  Timer? _unlight;

  /// The running sum of the weights of the items ([BookItem.weight]).
  var _weightBefore = const <int>[];

  /// The heading to show once its part has come.
  String? _pending;
  int _jumps = 0;

  @override
  void initState() {
    super.initState();
    _pending = widget.anchor;
  }

  @override
  void didUpdateWidget(BookPageView oldWidget) {
    super.didUpdateWidget(oldWidget);
    final anchor = widget.anchor;
    if (anchor != null && anchor != oldWidget.anchor) showAnchor(anchor);
  }

  @override
  void dispose() {
    _unlight?.cancel();
    _scroll.dispose();
    super.dispose();
  }

  /// Scrolls to the heading [anchor], immediately if its part has arrived,
  /// otherwise when it arrives.
  void showAnchor(String anchor) {
    widget.handle?.show(anchor);
    _pending = anchor;
    if (_anchorAt.containsKey(anchor)) unawaited(_jump(anchor));
  }

  /// To the start of the page.
  void showTop() {
    _pending = null;
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  void _prepare(BookPage page, BookReady? book) {
    final of = (page.markdown, book);
    if (_itemsOf case (final md, final b)
        when identical(md, page.markdown) && identical(b, book)) {
      return;
    }
    _itemsOf = of;
    bool isPage(String id) => book?.page(id) != null;
    _blocks = bookBlocks(page.markdown, page.headings);
    _items = bookItems(
      _blocks,
      link: (href) => bookLinkTarget(widget.id, href, isPage) != null,
    );
    _anchorAt = {
      for (final (i, item) in _items.indexed)
        if (item.heading case final h?) h.anchor: i,
    };
    // Computed once per text, not on every Tab.
    _withTargets = [
      for (final item in _items)
        item.heading?.level == 2 || markdownHasLink(item.markdown),
    ];
    _texts = [
      for (final item in _items)
        switch (item.heading) {
          final h? => helpHeadingLabel(h.text),
          null => markdownToPlain(item.markdown),
        },
    ];
    var sum = 0;
    _weightBefore = [
      for (final item in _items) (sum += item.weight) - item.weight,
      sum,
    ];
    final pending = _pending;
    if (pending != null && _anchorAt.containsKey(pending)) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _pending == pending) unawaited(_jump(pending));
      });
    }
  }

  /// Puts the heading [anchor] on top once its item is built ([_build]).
  Future<void> _jump(String anchor) async {
    final run = ++_jumps;
    final index = _anchorAt[anchor];
    if (index == null) return;
    final ctx = await _build(index, run);
    if (!mounted || run != _jumps || ctx == null || !ctx.mounted) return;
    _pending = null;
    await Scrollable.ensureVisible(ctx, alignment: 0);
    // The items above it that were built on the way may have changed the
    // heights: once more after their frame.
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || run != _jumps) return;
    final again = _keys[index]?.currentContext;
    if (again != null && again.mounted) {
      await Scrollable.ensureVisible(again, alignment: 0);
    }
  }

  /// The list is lazy, so an item far down is not built and has no offset. The
  /// jump goes to the offset estimated from its weight (from the nearest built
  /// item and the built items' height per weight) and retries on the next frame
  /// until the item is built.
  Future<BuildContext?> _build(int index, int run) async {
    for (var attempt = 0; attempt < 16; attempt++) {
      final ctx = _keys[index]?.currentContext;
      if (ctx != null && ctx.mounted) return ctx;
      if (_scroll.hasClients && index < _items.length) {
        final position = _scroll.position;
        position.jumpTo(
          _estimate(
            index,
            position,
          ).clamp(position.minScrollExtent, position.maxScrollExtent),
        );
      }
      await WidgetsBinding.instance.endOfFrame;
      if (!mounted || run != _jumps) return null;
    }
    return null;
  }

  // ---- ReaderPieces -----------------------------------------------------

  @override
  int get length => _items.length;

  @override
  bool mayHaveTargets(int i) => i < _withTargets.length && _withTargets[i];

  @override
  BuildContext? contextOf(int i) => _keys[i]?.currentContext;

  @override
  Future<BuildContext?> bring(int i) => _build(i, ++_jumps);

  @override
  int firstInView() =>
      firstInViewOf(_keys, _scroll.hasClients ? _scroll.position : null);

  @override
  int lastInView() =>
      lastInViewOf(_keys, _scroll.hasClients ? _scroll.position : null);

  @override
  HelpHeading? headingOf(int i) => i < _items.length ? _items[i].heading : null;

  @override
  String textOf(int i) => i < _texts.length ? _texts[i] : '';

  // ---- copying ----------------------------------------------------------

  /// The first heading of the currently highlighted rule, for the harnesses;
  /// empty if nothing is highlighted.
  List<String> get litHeadings => [
    for (final b in _lit)
      if (b < _blocks.length && _blocks[b].heading != null)
        helpHeadingLabel(_blocks[b].heading!.text),
  ];

  /// How long the just-copied rule stays highlighted.
  static const litFor = DsDuration.highlightHold;

  /// Highlights the blocks [from]… [ to) for a moment, so the copied rule can
  /// be seen in place.
  void _light(int from, int to) {
    _unlight?.cancel();
    setState(() => _lit = {for (var b = from; b < to; b++) b});
    _unlight = Timer(litFor, () {
      if (mounted) setState(() => _lit = const {});
    });
  }

  /// A page of rules (a part of an area): its sections are rules.
  bool get _ofRules {
    final book = ref.read(bookIndexProvider).value;
    final meta = book is BookReady ? book.page(widget.id) : null;
    return meta != null && !meta.isArea && meta.parent != null;
  }

  ({String text, String what}) _copyAll() {
    final page = ref.read(bookPageProvider(widget.id)).value;
    final title = page?.title ?? '';
    return (
      text: markdownToCopyText(page?.markdown ?? ''),
      what: page == null || page.complete
          ? 'сторінку «${helpHeadingLabel(title)}»'
          : 'те, що вже прийшло, зі сторінки «${helpHeadingLabel(title)}»',
    );
  }

  /// The rule (`##` section) containing block [block], highlighted for a
  /// moment; its name is the heading the server gives.
  ({String text, String what})? _copySectionOf(int block) {
    final section = sectionAt(_blocks, block);
    if (section == null) return null;
    final start = _blocks.indexOf(section.first);
    _light(start, start + section.length);
    final heading = helpHeadingLabel(section.first.heading!.text);
    return (
      text: markdownToCopyText(blocksToMarkdown(section)),
      what: _ofRules ? 'правило «$heading»' : 'розділ «$heading»',
    );
  }

  /// The rule the reader is at: the one of the first item in view.
  ({String text, String what})? _copySection(int? piece) {
    if (_items.isEmpty) return null;
    final first = (piece ?? firstInView()).clamp(0, _items.length - 1);
    return _copySectionOf(_items[first].block) ??
        // Before the first rule: the first rule.
        _copySectionOf(
          _blocks.indexWhere((b) => b.heading?.level == 2).clamp(0, 1 << 30),
        );
  }

  Future<void> _copyBlock(int block) async {
    final what = _copySectionOf(block);
    if (what == null) return;
    await Clipboard.setData(ClipboardData(text: what.text));
    if (mounted) {
      showSnack(context, 'Скопійовано ${what.what}', replace: true);
    }
  }

  double _estimate(int index, ScrollPosition position) {
    // The built items with their offsets.
    final built = <(int, double, double)>[];
    for (final MapEntry(key: i, value: key) in _keys.entries) {
      final box = key.currentContext?.findRenderObject();
      if (box is! RenderBox || !box.hasSize || !box.attached) continue;
      final viewport = RenderAbstractViewport.maybeOf(box);
      if (viewport == null) continue;
      built.add((
        i,
        viewport.getOffsetToReveal(box, 0).offset,
        box.size.height,
      ));
    }
    final total = _weightBefore.last;
    if (built.isEmpty || total == 0) {
      final extent = position.maxScrollExtent + position.viewportDimension;
      return total == 0 ? 0 : extent * _weightBefore[index] / total;
    }
    var heights = 0.0;
    var weights = 0;
    for (final (i, _, h) in built) {
      heights += h;
      weights += _items[i].weight;
    }
    final perWeight = weights == 0 ? 1.0 : heights / weights;
    final (near, offset, _) = built.reduce(
      (a, b) => (a.$1 - index).abs() <= (b.$1 - index).abs() ? a : b,
    );
    return offset + (_weightBefore[index] - _weightBefore[near]) * perWeight;
  }

  void _onLink(String? href) {
    if (href == null || href.isEmpty) return;
    final book = ref.read(bookIndexProvider).value;
    final target = bookLinkTarget(
      widget.id,
      href,
      (id) => book is BookReady && book.page(id) != null,
    );
    switch (target) {
      case null:
        return;
      case HelpLinkAnchor(:final anchor):
        showAnchor(anchor);
      case final other:
        widget.onLink(other);
    }
  }

  @override
  Widget build(BuildContext context) {
    final async = ref.watch(bookPageProvider(widget.id));
    final book = switch (ref.watch(bookIndexProvider).value) {
      final BookReady b => b,
      _ => null,
    };
    final meta = book?.page(widget.id);
    final area = book?.areaOf(widget.id);
    final loaded = async.value;
    final title = meta != null
        ? book!.shortTitle(meta)
        : loaded != null && loaded.title.isNotEmpty
        ? helpHeadingLabel(loaded.title)
        : HelpPart.book.label;
    final subtitle = title == HelpPart.book.label
        ? null
        : [
            HelpPart.book.label,
            if (area != null && area.id != widget.id) area.title,
          ].join(' · ');
    Widget frame(Widget child, {bool? busy}) => PageFrame(
      title: title,
      subtitle: subtitle,
      onBack: widget.onBack,
      actions: widget.actions,
      busy: busy,
      child: child,
    );
    // A failure of the first part is the error of the page (a later one arrives
    // as a value), so the value kept from before the failure is not shown.
    final page = async.hasError ? null : async.value;
    if (page != null && page.signedOut) {
      return frame(
        EmptyState(
          key: const Key('book-page-signed-out'),
          icon: Icons.lock_outline,
          message: bookSignedOutMessage,
          action: FilledButton(
            key: const Key('book-page-sign-in'),
            // Back here after the sign-in: the address at the click.
            onPressed: () =>
                context.go(AppRoutes.loginPage(from: routerLocation(context))),
            child: const Text('Увійти'),
          ),
        ),
      );
    }
    if (page == null) {
      return frame(
        async.hasError
            ? ErrorPanel(
                error: async.error!,
                onRetry: () => ref.invalidate(bookPageProvider(widget.id)),
              )
            : const LoadingIndicator(label: 'Завантаження сторінки…'),
      );
    }
    _prepare(page, book);
    final phone = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
    final sheet = helpStyleSheet(Theme.of(context));
    final pad = phone ? DsPage.gutter : DsSpace.xl;
    final error = page.error;
    return frame(
      busy: !page.complete && error == null,
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(
            child: HelpReader(
              key: ValueKey('reader-${widget.id}'),
              controller: _scroll,
              focusNode: widget.focusNode,
              handle: widget.handle,
              pieces: this,
              copyAll: _copyAll,
              copySection: _copySection,
              child: ListView.builder(
                key: Key('book-page-${widget.id}'),
                controller: _scroll,
                padding: EdgeInsets.fromLTRB(pad, DsSpace.lg, pad, 48),
                itemCount: _items.length,
                itemBuilder: (context, i) => KeyedSubtree(
                  key: _keys.putIfAbsent(i, GlobalKey.new),
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: ConstrainedBox(
                      constraints: BoxConstraints(
                        maxWidth: _items[i].isTable
                            ? double.infinity
                            : helpReadingWidth,
                      ),
                      child: AnimatedContainer(
                        // Highlights immediately and fades slowly, so the
                        // just-copied rule can be seen in place.
                        duration: DsMotion.of(
                          context,
                          _lit.contains(_items[i].block)
                              ? DsDuration.highlightIn
                              : DsDuration.highlightFade,
                        ),
                        curve: DsMotion.standard,
                        color: _lit.contains(_items[i].block)
                            ? Theme.of(context).colorScheme.secondaryContainer
                            : Colors.transparent,
                        child: _item(_items[i], sheet, i),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
          if (error != null)
            NoticeBanner(
              key: const Key('book-page-error'),
              tone: StatusTone.error,
              strip: true,
              text: 'Сторінку завантажено не до кінця: ${describeError(error)}',
              actions: [
                TextButton(
                  onPressed: () => ref.invalidate(bookPageProvider(widget.id)),
                  child: const Text('Повторити'),
                ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _item(BookItem item, MarkdownStyleSheet sheet, int i) {
    if (item.heading case final h?) {
      if (h.level != 2) return HelpHeadingText(heading: h);
      // A rule (a section) gets «Копіювати правило» beside its heading: it is a
      // Tab stop of the text ([HelpReader]), and Ctrl+Shift+C works from
      // anywhere in the rule.
      final label = _ofRules ? 'Копіювати правило' : 'Копіювати розділ';
      void copy() => unawaited(_copyBlock(item.block));
      return Row(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          Flexible(child: HelpHeadingText(heading: h)),
          const SizedBox(width: DsSpace.xs),
          ReaderAction(
            key: Key('book-copy-${h.anchor}'),
            onActivate: copy,
            child: ToolbarIconButton(
              icon: Icons.content_copy,
              tooltip: AppCommands.withKey(context, label, helpCopySectionKey),
              dense: true,
              inTabOrder: false,
              onPressed: copy,
            ),
          ),
        ],
      );
    }
    final body = MarkdownBody(
      data: item.markdown,
      styleSheet: sheet,
      onTapLink: (_, href, _) => _onLink(href),
    );
    // «Копіювати таблицю».
    return item.isTable
        ? HelpTable(markdown: item.markdown, child: body)
        : body;
  }
}

/// A piece of a book page: a heading or a run of its text.
class BookItem {
  const BookItem.heading(HelpHeading this.heading, {this.block = 0})
    : markdown = '';
  const BookItem.text(this.markdown, {this.block = 0}) : heading = null;

  final HelpHeading? heading;
  final String markdown;

  /// The page block ([bookBlocks]) that the item belongs to.
  final int block;

  /// A table: it takes the page width while the text keeps the reading width
  /// ([helpReadingWidth]), so on a wide screen a wide table of norms is not cut
  /// to the text width.
  bool get isTable => heading == null && _tableLine.hasMatch(markdown);

  /// A rough measure of its height: the characters and the lines (a row of
  /// a table is a line).
  int get weight => heading != null
      ? 80
      : markdown.length + 60 * '\n'.allMatches(markdown).length + 60;
}

/// The items of a page's list: each heading, then its text in runs of about
/// [run] characters, cut at an empty line before a new paragraph, table or
/// heading, never inside a fenced block, list or table. A table is a separate
/// run ([BookItem.isTable]). A link whose target the program does not have
/// ([link] false) becomes its text.
List<BookItem> bookItems(
  List<HelpBlock> blocks, {
  required bool Function(String href) link,
  int run = 3000,
}) => [
  for (final (i, b) in blocks.indexed) ...[
    // The page title is already in the frame, so it is skipped.
    if (b.heading case final h? when !(i == 0 && h.level == 1))
      BookItem.heading(h, block: i),
    for (final text in splitRuns(unlinkMissing(b.body, link), run))
      BookItem.text(text, block: i),
  ],
];

final _mdLink = RegExp(r'(?<!!)\[([^\]]*)\]\(([^)\s]*)\)');

/// [markdown] with the links whose target is not a page ([link] false)
/// replaced by their text.
String unlinkMissing(String markdown, bool Function(String href) link) =>
    markdown.replaceAllMapped(_mdLink, (m) => link(m[2]!) ? m[0]! : m[1]!);

final _continuation = RegExp(r'^(\s|[-*+]\s|\d+[.)]\s|>)');
final _fenceLine = RegExp(r'^\s*(```|~~~)');
final _tableLine = RegExp(r'^\s*\|');

/// Cuts [markdown] into runs of at least [run] characters at the empty lines
/// after which a new paragraph, table or quote starts (not a list item, not an
/// indented line, not inside a fenced block).
List<String> splitRuns(String markdown, int run) {
  if (markdown.isEmpty) return const [];
  final lines = markdown.split('\n');
  final out = <String>[];
  final buf = <String>[];
  var size = 0;
  var fenced = false;
  for (var i = 0; i < lines.length; i++) {
    final line = lines[i];
    if (_fenceLine.hasMatch(line)) fenced = !fenced;
    if (!fenced && line.trim().isEmpty) {
      final next = lines.skip(i + 1).where((l) => l.trim().isNotEmpty);
      final last = buf.lastWhere((l) => l.trim().isNotEmpty, orElse: () => '');
      // A table is a separate piece (it takes the page width).
      final table =
          _tableLine.hasMatch(last) ||
          (next.isNotEmpty && _tableLine.hasMatch(next.first));
      if (buf.isNotEmpty &&
          next.isNotEmpty &&
          (table || size >= run) &&
          !_continuation.hasMatch(next.first)) {
        out.add(buf.join('\n').trim());
        buf.clear();
        size = 0;
        continue;
      }
    }
    buf.add(line);
    size += line.length + 1;
  }
  final rest = buf.join('\n').trim();
  if (rest.isNotEmpty) out.add(rest);
  return out;
}

/// The longest line of text of the help: the pages are read, not scanned.
const double helpReadingWidth = 980;
