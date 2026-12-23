import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/api_docs.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/typed_ahead.dart';
import '../../help/help_link.dart';
import '../api_docs_api.dart';
import '../api_docs_labels.dart';
import '../api_docs_routes.dart';
import 'api_search_results.dart';

/// The layout of the contents of «Опис API»: cards, the only view of a list of
/// names. The grid still shows its «Таблиця / Картки» switch. A table picked
/// there stays while the user is in «Опис API» (from a module to a method and
/// back, or to another module, since every page of the section watches it) and
/// is never kept on the device (no id): a reload or leaving the section brings
/// the cards back, and a table kept by an older version under
/// `ui.gridLayout.apiDocs.nav` is not read.
final apiDocsNavLayoutProvider = Provider.autoDispose<GridLayoutChoice>((ref) {
  final choice = GridLayoutChoice(initial: GridLayout.cards);
  ref.onDispose(choice.dispose);
  return choice;
});

/// Opens a page of «Опис API» over the current one, so «Назад» returns to the
/// same row of the same list.
void openApiDocs(BuildContext context, String location) =>
    unawaited(context.push<void>(location));

/// Esc goes back: it closes the search first, then goes up (the page binds it).
const _escapeKey = SingleActivator(LogicalKeyboardKey.escape);

/// An entry of the contents of «Опис API».
class ApiDocsNavEntry {
  const ApiDocsNavEntry({
    required this.location,
    required this.label,
    this.code = '',
    this.hint = '',
  });

  /// The address the entry opens.
  final String location;

  /// The entry name: for a module, its name («ПДВ»), not the line describing
  /// what it does.
  final String label;

  /// The code of a module (`vat`) or the prefix of a namespace (`doc.*`).
  final String code;

  /// What a module does («Податкові накладні, ЄРПН, декларація»): the
  /// second line of its card, under the name and the code. Empty for the
  /// other entries.
  final String hint;
}

/// The contents: the overview, the model, the recipes, then every module and
/// namespace of [overview]. A module is listed by its name (`label`); the line
/// describing what it does is shown separately ([ApiDocsNavEntry.hint]).
List<ApiDocsNavEntry> apiDocsNav(ApiOverview overview) => [
  const ApiDocsNavEntry(location: ApiDocsRoutes.root, label: 'Огляд'),
  ApiDocsNavEntry(location: ApiDocsRoutes.model(), label: 'Модель даних'),
  const ApiDocsNavEntry(location: ApiDocsRoutes.guidesPath, label: 'Рецепти'),
  for (final m in overview.modules)
    ApiDocsNavEntry(
      location: ApiDocsRoutes.module(m.code),
      label: m.label.isEmpty ? m.code : m.label,
      code: m.code,
      hint: m.summary == m.label ? '' : m.summary,
    ),
  for (final n in overview.namespaces)
    ApiDocsNavEntry(
      location: ApiDocsRoutes.namespace(n.code),
      label: n.label,
      code: '${n.code}.*',
    ),
];

/// The frame of every page of «Опис API»: the contents and the search on the
/// left, the page on the right.
///
/// Keys:
/// * typing anywhere outside a field goes into the search, and the results
///   replace the page while the search has text; ↓ or Enter in the search move
///   to the list below it;
/// * F6 moves the keyboard between the contents and the page, and Tab goes
///   through both;
/// * Enter opens the row under the cursor in the contents;
/// * Esc, Alt+← or Alt+Backspace go back: the search is cleared first, then the
///   page that opened this one is shown again; a page opened by its address
///   goes to [parent].
class ApiDocsFrame extends ConsumerStatefulWidget {
  const ApiDocsFrame({
    super.key,
    required this.location,
    required this.title,
    required this.child,
    this.subtitle,
    this.actions = const [],
    this.parent = ApiDocsRoutes.root,
    this.parentLabel = 'До огляду',
    this.initialQuery = '',
    this.searchFirst = false,
  });

  /// The address of the contents entry the page belongs to.
  final String location;
  final String title;
  final String? subtitle;
  final List<Widget> actions;
  final Widget child;

  /// Where «Назад» leads when no page is under this one.
  final String parent;

  /// The text of «Назад» in that case.
  final String parentLabel;

  /// The text the search starts with (`/api-docs/search?q=…`).
  final String initialQuery;

  /// The page is the search itself: it opens with the keyboard in the
  /// search field.
  final bool searchFirst;

  /// The least and the most width of the contents, and its share of the
  /// window.
  static const double navMinWidth = 240;
  static const double navMaxWidth = 380;
  static const double navShare = 0.22;

  /// The width of the contents beside a page [width] wide: a share of the
  /// window, but never less than the longest entry name in [overview] (a module
  /// or a namespace) needs on the first line of its card, within [navMinWidth]
  /// and [navMaxWidth]. A name must be readable in full without a mouse.
  static double navWidthOf(
    BuildContext context,
    double width,
    ApiOverview? overview,
  ) {
    var need = 0.0;
    if (overview != null) {
      final style = DefaultTextStyle.of(context).style
          .merge(DsText.body(context))
          .copyWith(fontWeight: DsFontWeight.medium);
      final scaler = MediaQuery.textScalerOf(context);
      final direction = Directionality.of(context);
      for (final name in [
        for (final m in overview.modules) m.label,
        for (final n in overview.namespaces) n.label,
      ]) {
        final painter = TextPainter(
          text: TextSpan(text: name, style: style),
          textDirection: direction,
          textScaler: scaler,
          maxLines: 1,
        )..layout();
        // Adds the card paddings and a pixel for the rounding.
        final w = painter.width + 2 * DsGrid.cellPaddingX + 1;
        painter.dispose();
        if (w > need) need = w;
      }
    }
    final share = width * navShare;
    return (share > need ? share : need).clamp(navMinWidth, navMaxWidth);
  }

  /// How long the search waits for the next letter.
  static const searchDelay = DsDuration.searchDebounce;

  /// How long the page keeps taking the keyboard back after putting it on its
  /// main part, as long as the user has pressed no key and clicked nowhere.
  static const keepFocusFor = Duration(seconds: 2);

  /// The focus node of the main part of the page under [context]: the list,
  /// tree or text the page opens with. The page gives it to that part
  /// (`focusNode:`), and the frame puts the keyboard there when the page
  /// appears, after the search is closed and on F6. `autofocus` alone is not
  /// enough: the contents are built before the page has its data, and with
  /// semantics on, the browser gives the keyboard to the first field it finds,
  /// which is the search.
  static FocusNode mainFocusOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_ApiDocsScope>()!.mainFocus;

  @override
  ConsumerState<ApiDocsFrame> createState() => _ApiDocsFrameState();
}

class _ApiDocsFrameState extends ConsumerState<ApiDocsFrame> {
  late final _search = TextEditingController(text: widget.initialQuery);
  final _searchFocus = FocusNode(debugLabel: 'apiDocs.search');
  final _navFocus = FocusNode(debugLabel: 'apiDocs.nav');
  final _resultsFocus = FocusNode(debugLabel: 'apiDocs.results');

  /// The table of the contents: a new one for each page
  /// ([ApiDocsFrame.location]), so its cursor starts on the entry of the
  /// page.
  var _navTable = GlobalKey<DenseTableState<ApiDocsNavEntry>>();

  /// The page whose entry the contents have been scrolled to. The cursor alone
  /// does not scroll them, and the entry of a namespace is below the modules,
  /// out of sight. This happens once per page, so a rebuild does not undo the
  /// user's scrolling.
  String? _navShown;

  /// The page as a whole. It has the keyboard from its first frame until the
  /// main part takes it, so Esc and type-to-search work while the page is still
  /// loading, and on a page that failed to load. Tab skips it.
  final _pageNode = FocusNode(debugLabel: 'apiDocs.page', skipTraversal: true);

  /// The main part of the page ([ApiDocsFrame.mainFocusOf]).
  final _mainFocus = FocusNode(debugLabel: 'apiDocs.main');

  /// The layout of the contents ([apiDocsNavLayoutProvider]), watched by
  /// [build], so the frame keeps it alive while a page of «Опис API» is open.
  late GridLayoutChoice _navLayout;

  /// Whether the page has got the keyboard once.
  bool _placed = false;

  /// Whether no key has been pressed and nothing clicked since the page
  /// appeared: whatever moves the keyboard now is then not the user.
  bool _untouched = true;

  /// The time stamp of the frame in which the main part got the keyboard
  /// ([ApiDocsFrame.keepFocusFor]). This is frame time, not the wall clock: the
  /// frames of a widget test run on the test's fake clock, so a slow machine
  /// does not end that period early (with a stopwatch, the test «a keyboard
  /// moved away … returns to the page» would fail under load).
  Duration? _placedAt;

  /// What had the focus in the page when F6 left it.
  FocusNode? _lastInPage;
  Timer? _debounce;
  late String _query = widget.initialQuery.trim();

  bool get _searching => _query.isNotEmpty;

  /// On a phone the contents and the page take the whole width in turn
  /// («Зміст» switches); a page opens with the page.
  bool _contentsOpen = false;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(_rememberFocus);
    HardwareKeyboard.instance.addHandler(_onAnyKey);
    // The search page has no main part: the keyboard is in its field.
    if (!widget.searchFirst) {
      WidgetsBinding.instance.addPostFrameCallback(_placeFocus);
    }
  }

  @override
  void didUpdateWidget(ApiDocsFrame oldWidget) {
    super.didUpdateWidget(oldWidget);
    // A method knows its module only once it is loaded, so the page then names
    // another entry.
    if (oldWidget.location != widget.location) {
      _navTable = GlobalKey<DenseTableState<ApiDocsNavEntry>>();
      _contentsOpen = false;
    }
  }

  @override
  void dispose() {
    FocusManager.instance.removeListener(_rememberFocus);
    HardwareKeyboard.instance.removeHandler(_onAnyKey);
    _debounce?.cancel();
    _search.dispose();
    _searchFocus.dispose();
    _navFocus.dispose();
    _resultsFocus.dispose();
    _pageNode.dispose();
    _mainFocus.dispose();
    super.dispose();
  }

  /// Sees every key the user presses, wherever the keyboard is (a list handles
  /// its arrows before the frame sees them). Never takes the key.
  bool _onAnyKey(KeyEvent event) {
    if (event is KeyDownEvent) _untouched = false;
    return false;
  }

  void _rememberFocus() {
    if (_pageNode.hasFocus && !_pageNode.hasPrimaryFocus) {
      _lastInPage = FocusManager.instance.primaryFocus;
    }
  }

  // ---- search ----------------------------------------------------------

  void _onQuery(String text) {
    _debounce?.cancel();
    _debounce = Timer(ApiDocsFrame.searchDelay, () {
      if (mounted) setState(() => _query = text.trim());
    });
  }

  void _clearSearch() {
    _debounce?.cancel();
    _search.clear();
    // The results are gone with their focus: back to the page.
    _lastInPage = null;
    setState(() => _query = '');
  }

  // ---- keys --------------------------------------------------------------

  void _back() {
    if (_search.text.isNotEmpty) {
      _clearSearch();
      // The page is shown again in the next frame, and only then does it take
      // the keyboard.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focusPage();
      });
    } else if (context.canPop()) {
      context.pop();
    } else {
      context.go(widget.parent);
    }
  }

  /// Puts the keyboard into the page: where it was, else on the main part
  /// (the results while the search has text).
  void _focusPage() {
    final last = _lastInPage;
    if (last != null && last.context != null && last.canRequestFocus) {
      last.requestFocus();
    } else if (_searching) {
      _resultsFocus.requestFocus();
    } else if (_mainFocus.context != null) {
      _mainFocus.requestFocus();
    } else {
      _pageNode.requestFocus();
    }
  }

  /// Puts the keyboard on the page's main part once that part exists (the page
  /// may still be waiting for its data), unless the user is already searching.
  /// This is checked after every frame until then.
  void _placeFocus(Duration frame) {
    if (!mounted || _placed) return;
    if (_mainFocus.context == null) {
      WidgetsBinding.instance.addPostFrameCallback(_placeFocus);
      return;
    }
    _placed = true;
    // Not when the user has already gone somewhere: into the contents,
    // into the search, onto a button of the page.
    final elsewhere =
        !_untouched &&
        (_search.text.isNotEmpty ||
            _navFocus.hasFocus ||
            (_pageNode.hasFocus && !_pageNode.hasPrimaryFocus));
    if (elsewhere) return;
    _mainFocus.requestFocus();
    _placedAt = frame;
    WidgetsBinding.instance.addPostFrameCallback(_keepFocus);
  }

  /// On the web with the semantics tree on, the browser may move its focus
  /// right after the page appears (the palette closing, the engine rebuilding
  /// the elements of the page), and the framework follows it, so the keyboard
  /// would land in the search or on «Назад» of the overview. Until the user
  /// presses a key or clicks, and only for a short while, the main part takes
  /// the keyboard back. This is checked after the frames that happen anyway,
  /// since a focus change rebuilds whatever shows it.
  void _keepFocus(Duration frame) {
    final placedAt = _placedAt;
    if (!mounted ||
        !_untouched ||
        placedAt == null ||
        frame - placedAt > ApiDocsFrame.keepFocusFor) {
      return;
    }
    if (!_mainFocus.hasFocus &&
        _mainFocus.context != null &&
        _mainFocus.canRequestFocus) {
      _mainFocus.requestFocus();
    }
    WidgetsBinding.instance.addPostFrameCallback(_keepFocus);
  }

  void _switchPane() {
    if (_pageNode.hasFocus && _navFocus.context != null) {
      _navFocus.requestFocus();
    } else {
      _focusPage();
    }
  }

  /// A letter typed outside a field goes into the search: the search gets the
  /// keyboard, and the letter and those typed before the field can take them
  /// are appended to its text ([TypedIntoField]), so none is lost. Later on the
  /// web, a letter that reaches the search before the browser has moved its
  /// text input there arrives without its text; it is added too
  /// ([keepTypedKey]).
  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    if (_searchFocus.hasFocus) {
      keepTypedKey(
        event,
        controller: _search,
        typing: () => mounted && _searchFocus.hasFocus,
        onText: _onQuery,
      );
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed ||
        focusInText()) {
      return KeyEventResult.ignored;
    }
    final ch = event.character;
    if (ch == null || ch.runes.length != 1) return KeyEventResult.ignored;
    // A search does not start with a space: Space belongs to the lists.
    if (ch.trim().isEmpty && _search.text.isEmpty) {
      return KeyEventResult.ignored;
    }
    final code = ch.runes.single;
    // Printable only: Esc, Enter and Tab carry control characters on some
    // platforms.
    if (code < 0x20 || code == 0x7f || (code >= 0x80 && code <= 0x9f)) {
      return KeyEventResult.ignored;
    }
    TypedIntoField.begin(_searchFocus, typed: ch, atEnd: true);
    _searchFocus.requestFocus();
    return KeyEventResult.handled;
  }

  // ---- build -------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    _navLayout = ref.watch(apiDocsNavLayoutProvider);
    final back = ToolbarIconButton(
      key: const Key('api-docs-back'),
      tooltip: AppCommands.withKey(
        context,
        _searching
            ? 'Закрити пошук'
            : context.canPop()
            ? 'Назад'
            : widget.parentLabel,
        _escapeKey,
      ),
      icon: Icons.arrow_back,
      onPressed: _back,
    );
    final page = PageFrame(
      title: widget.title,
      subtitle: widget.subtitle,
      leading: back,
      actions: widget.actions,
      child: _ApiDocsScope(mainFocus: _mainFocus, child: widget.child),
    );
    return HelpTopicScope(
      topic: const PageHelpTopic('admin', anchor: 'api-docs'),
      child: CallbackShortcuts(
        bindings: {
          _escapeKey: _back,
          const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true): _back,
          const SingleActivator(LogicalKeyboardKey.backspace, alt: true): _back,
          const SingleActivator(LogicalKeyboardKey.f6): _switchPane,
          const SingleActivator(LogicalKeyboardKey.f6, shift: true):
              _switchPane,
        },
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          includeSemantics: false,
          onKeyEvent: _onKey,
          child: Listener(
            behavior: HitTestBehavior.translucent,
            onPointerDown: (_) => _untouched = false,
            child: LayoutBuilder(
              builder: (context, constraints) {
                final main = Focus(
                  focusNode: _pageNode,
                  autofocus: !widget.searchFirst,
                  includeSemantics: false,
                  child: IndexedStack(
                    index: _searching ? 1 : 0,
                    children: [
                      page,
                      if (_searching)
                        PageFrame(
                          title: 'Пошук: $_query',
                          leading: back,
                          child: ApiSearchResults(
                            query: _query,
                            focusNode: _resultsFocus,
                          ),
                        )
                      else
                        const SizedBox.shrink(),
                    ],
                  ),
                );
                // On a phone, the search is on top, with the contents or the
                // page below it in turn: beside the contents, the page would
                // have no width left and its buttons would break into one
                // letter per line.
                if (DsBreakpoint.isPhone(constraints.maxWidth)) {
                  final showContents = _contentsOpen && !_searching;
                  return ColoredBox(
                    color: Theme.of(context).colorScheme.surfaceContainerLow,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Padding(
                          padding: const EdgeInsets.all(DsPage.gutter),
                          child: Row(
                            children: [
                              ToolbarIconButton(
                                key: const Key('api-docs-contents'),
                                tooltip: showContents ? 'До сторінки' : 'Зміст',
                                icon: showContents
                                    ? Icons.article_outlined
                                    : Icons.toc,
                                onPressed: () => setState(
                                  () => _contentsOpen = !showContents,
                                ),
                              ),
                              const SizedBox(width: DsSpace.md),
                              Expanded(child: _searchField()),
                            ],
                          ),
                        ),
                        const Divider(height: 1),
                        Expanded(
                          child: IndexedStack(
                            index: showContents ? 0 : 1,
                            sizing: StackFit.expand,
                            children: [
                              _navList(),
                              Material(child: main),
                            ],
                          ),
                        ),
                      ],
                    ),
                  );
                }
                return Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    SizedBox(
                      width: ApiDocsFrame.navWidthOf(
                        context,
                        constraints.maxWidth,
                        ref.watch(apiOverviewProvider).value,
                      ),
                      child: _contents(context),
                    ),
                    const VerticalDivider(width: 1),
                    Expanded(child: main),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }

  /// The contents beside the page: the search, the list, the version.
  Widget _contents(BuildContext context) => ColoredBox(
    color: Theme.of(context).colorScheme.surfaceContainerLow,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(DsPage.gutter),
          child: _searchField(),
        ),
        const Divider(height: 1),
        Expanded(child: _navList()),
      ],
    ),
  );

  Widget _searchField() => DsSearchField(
    key: const Key('api-docs-search'),
    controller: _search,
    focusNode: _searchFocus,
    autofocus: widget.searchFirst,
    hint: 'Пошук: метод, документ, звіт…',
    selectAllOnFocus: false,
    onChanged: _onQuery,
    onClear: _clearSearch,
    list: _searching ? _resultsFocus : _navFocus,
  );

  /// The contents entries and, below them, the program and the number of its
  /// methods. Each entry is a two-line card, both beside the page and on a
  /// phone: the name on the first line, and the code and what a module does on
  /// the second, readable without a mouse, also on the row the keyboard is on.
  Widget _navList() {
    final overview = ref.watch(apiOverviewProvider);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: AsyncView<ApiOverview>(
            value: overview,
            compact: true,
            onRetry: () => ref.invalidate(apiOverviewProvider),
            data: (o) {
              final entries = apiDocsNav(o);
              final current = entries.indexWhere(
                (e) => e.location == widget.location,
              );
              if (current >= 0 && _navShown != widget.location) {
                _navShown = widget.location;
                WidgetsBinding.instance.addPostFrameCallback((_) {
                  if (mounted) _navTable.currentState?.select(current);
                });
              }
              final name = GridColumn<ApiDocsNavEntry>(
                id: 'label',
                label: 'Зміст',
                sortable: false,
                value: (e) => e.label,
                card: RowCardPlace.title,
              );
              return ListenableBuilder(
                listenable: _navLayout,
                builder: (context, _) => DenseTable<ApiDocsNavEntry>(
                  // The cursor moves to the page's entry whenever the page
                  // names another one ([didUpdateWidget]).
                  key: _navTable,
                  semanticsId: 'apiDocs.nav',
                  focusNode: _navFocus,
                  rows: entries,
                  rowKey: (e) => e.location,
                  initialSelected: current < 0 ? 0 : current,
                  onActivate: (_, e) {
                    setState(() => _contentsOpen = false);
                    context.go(e.location);
                  },
                  layout: GridLayout.cards,
                  layoutChoice: _navLayout,
                  // A card shows the name and, below it, the code and what a
                  // module does. A table, if the user picks it, shows only the
                  // names across the full width, because nobody could read
                  // three columns in 240 px.
                  columns:
                      _navLayout.resolve(MediaQuery.sizeOf(context).width) ==
                          GridLayout.table
                      ? [name]
                      : [
                          name,
                          GridColumn(
                            id: 'code',
                            label: 'Код',
                            sortable: false,
                            value: (e) => e.code,
                            card: RowCardPlace.detail,
                          ),
                          GridColumn(
                            id: 'hint',
                            label: 'Що в ньому',
                            sortable: false,
                            value: (e) => e.hint,
                            card: RowCardPlace.detail,
                          ),
                        ],
                ),
              );
            },
          ),
        ),
        const Divider(height: 1),
        Padding(
          padding: const EdgeInsets.all(DsSpace.md),
          child: Text(switch (overview.value) {
            final o? =>
              '${o.system.name} ${o.system.version} · '
                  '${methodsCount(o.methods)}',
            null => '',
          }, style: DsText.captionMuted(context)),
        ),
      ],
    );
  }
}

/// Gives the pages the focus of their main part
/// ([ApiDocsFrame.mainFocusOf]).
class _ApiDocsScope extends InheritedWidget {
  const _ApiDocsScope({required this.mainFocus, required super.child});

  final FocusNode mainFocus;

  @override
  bool updateShouldNotify(_ApiDocsScope oldWidget) =>
      mainFocus != oldWidget.mainFocus;
}
