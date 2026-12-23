import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/typed_ahead.dart';
import '../../../core/ui/url_opener.dart';
import '../../../core/ui_prefs.dart';
import '../../../shell/routes.dart';
import '../../sections/sections_provider.dart';
import '../help_book.dart';
import '../help_link.dart';
import '../help_markdown.dart';
import '../help_models.dart';
import '../help_search.dart';
import '../help_source.dart';
import 'book_page_view/book_page_view.dart';
import 'help_contents/help_contents.dart';
import 'help_reader.dart';
import 'help_search_results/help_search_results.dart';
import 'help_table/help_table.dart';

export 'help_reader.dart';

/// Id of the page opened by «?» outside a section.
const helpHomePage = 'about';

/// Ctrl+Shift+F: goes to the search of the whole help.
const helpSearchKey = PrimaryActivator(LogicalKeyboardKey.keyF, shift: true);

/// Ctrl+F: search on the open page ([HelpReader]); with no page in sight
/// (search results), goes to the search of the whole help.
const helpFindKey = PrimaryActivator(LogicalKeyboardKey.keyF);

/// Esc goes back: it closes the search first, then returns to the page that
/// opened this one.
const helpBackKey = SingleActivator(LogicalKeyboardKey.escape);

/// Alt+← — back, as in a browser.
const helpBackAltKey = SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true);

/// Alt+→: forward, to the page that «Назад» left.
const helpForwardKey = SingleActivator(
  LogicalKeyboardKey.arrowRight,
  alt: true,
);

/// F6 switches between the contents and the page.
const helpPaneKey = SingleActivator(LogicalKeyboardKey.f6);

/// The help: the contents of both parts, «Можливості програми» and the book of
/// accounting rules ([HelpContents]), on the left, the page on the right, and
/// one search for both on top.
///
/// A «Можливості програми» page comes over HTTP ([HelpSource]; the login screen
/// opens it too), a page of the book through `help.page.get` ([BookPageView],
/// only after login).
///
/// Keys: Ctrl+F searches the open page (F3 / Shift+F3 go to the next / previous
/// match, Esc closes the search), Ctrl+Shift+F searches the whole help, and ↓ /
/// Enter in that search go to the first hit; F6 switches between the contents
/// and the page; in the contents and in the hits, ↑ ↓ and Enter work; in the
/// page, ↑ ↓ PgUp PgDn Space Home End scroll, and Ctrl+A and Ctrl+C copy
/// ([HelpReader]); Esc and Alt+← go back (the search is closed first), Alt+→
/// goes forward. A page opened from another one lies on top of it
/// ([GoRouter.push]), so «Назад» returns to the same place.
class HelpPage extends ConsumerStatefulWidget {
  const HelpPage({super.key, this.id, this.anchor, this.section, this.query});

  /// The page id; `null` means the first page. `book…` is a page of the book.
  final String? id;

  /// Heading anchor to scroll to (`doc-trade.sales_invoice`).
  final String? anchor;

  /// Section code: used when there is no page [id] (the section page link).
  final String? section;

  /// Initial search query.
  final String? query;

  @override
  ConsumerState<HelpPage> createState() => _HelpPageState();
}

class _HelpPageState extends ConsumerState<HelpPage> {
  late final _search = TextEditingController(text: widget.query ?? '');
  final _scroll = ScrollController();
  final _anchors = <String, GlobalKey>{};
  final _pieceKeys = <int, GlobalKey>{};
  final _searchFocus = FocusNode(debugLabel: 'help.search');
  final _resultsFocus = FocusScopeNode(
    debugLabel: 'help.results',
    // Tab past the last hit goes on to the rest of the page.
    traversalEdgeBehavior: TraversalEdgeBehavior.parentScope,
  );
  final _contentsFocus = FocusNode(debugLabel: 'help.contents');
  final _readerFocus = FocusNode(debugLabel: 'help.page');
  final _bookView = GlobalKey<BookPageViewState>();

  /// The section that the reader of the open page is in, and its on-page
  /// search.
  final _reading = HelpReaderHandle();
  String? _pendingAnchor;
  Timer? _debounce;
  String _query = '';

  /// On a phone the contents and the page take the whole width in turn
  /// («Зміст» switches): `/help` without a page opens with the contents.
  late bool _contentsOpen =
      widget.id == null && widget.section == null && widget.anchor == null;

  bool get _book => isBookPage(widget.id);

  @override
  void initState() {
    super.initState();
    _query = _search.text.trim();
    _pendingAnchor = widget.anchor;
    HardwareKeyboard.instance.addHandler(_onAnyKey);
    WidgetsBinding.instance.addPostFrameCallback(_placeFocus);
  }

  /// The page as a whole: it has the keyboard from its first frame, so Esc,
  /// Alt+← and Ctrl+F work while the page still loads; Tab passes it by.
  final _pageNode = FocusNode(debugLabel: 'help.frame', skipTraversal: true);
  int _placing = 0;

  /// So that the page's keys work immediately, the keyboard goes into its text
  /// as soon as the text is there (a page of the book arrives after a call),
  /// unless the help opened with a search or the user has gone elsewhere.
  void _placeFocus(Duration frame) {
    if (!mounted || _query.isNotEmpty || !_untouched || ++_placing > 240) {
      return;
    }
    final focused = FocusManager.instance.primaryFocus;
    // The text is still waiting for the keyboard if nothing has it, the frame
    // of this page has it, it is still where the user was before the page
    // opened (the entry of the page under this one, the «?» button of the top
    // bar), or the browser gave it to the first field it found, the help's
    // search (with semantics on, the web engine moves its focus there itself).
    // A text the user is typing in elsewhere does not count.
    final inPage =
        focused != null &&
        focused != _pageNode &&
        focused != _searchFocus &&
        focused.ancestors.contains(_pageNode);
    final waiting = !inPage && (focused == _searchFocus || !focusInText());
    if (waiting && _readerFocus.context != null) {
      _readerFocus.requestFocus();
      _placedAt ??= frame;
    }
    // For a while after the keyboard is placed, until the user presses a key or
    // clicks, the text takes it back (ApiDocsFrame does the same).
    final placedAt = _placedAt;
    if (placedAt != null && frame - placedAt > const Duration(seconds: 2)) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback(_placeFocus);
  }

  /// The frame in which the text got the keyboard first.
  Duration? _placedAt;

  /// No key pressed and no click since the page appeared.
  bool _untouched = true;

  bool _onAnyKey(KeyEvent event) {
    if (event is KeyDownEvent) _untouched = false;
    return false;
  }

  /// Whether the page was on top last time: when it is back on top («Назад»
  /// from a page opened from this one), it moves the keyboard back into its
  /// text.
  bool _wasCurrent = true;

  /// The frame the text took the keyboard back in ([_keepReader]).
  Duration? _keptFrom;

  /// On the web the browser moves its focus once more after the page is back on
  /// top (onto «Відкрити в новій вкладці», the top bar): for a short while,
  /// until the user presses a key or clicks, the text takes the keyboard back
  /// (as [_placeFocus] does on the first opening).
  void _keepReader(Duration frame) {
    if (!mounted || !_untouched || _query.isNotEmpty) return;
    final from = _keptFrom ??= frame;
    if (frame - from > const Duration(seconds: 2)) return;
    if (!_readerFocus.hasFocus && _readerFocus.context != null) {
      _readerFocus.requestFocus();
    }
    WidgetsBinding.instance.addPostFrameCallback(_keepReader);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final current = ModalRoute.of(context)?.isCurrent ?? true;
    if (current && !_wasCurrent) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        // Search results keep the hit the keyboard was on. A page gets the
        // keyboard back into its text, where it was when the link was followed
        // (the browser and the route scope leave it elsewhere, on the top bar
        // or in the contents).
        if (_query.isEmpty && _readerFocus.context != null) {
          _untouched = true;
          _keptFrom = null;
          _readerFocus.requestFocus();
          WidgetsBinding.instance.addPostFrameCallback(_keepReader);
        }
      });
    }
    _wasCurrent = current;
  }

  @override
  void didUpdateWidget(HelpPage old) {
    super.didUpdateWidget(old);
    final anchor = widget.anchor;
    if (anchor != null && anchor != old.anchor) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _scrollTo(anchor);
      });
    }
  }

  @override
  void dispose() {
    _debounce?.cancel();
    _search.dispose();
    _scroll.dispose();
    _searchFocus.dispose();
    _resultsFocus.dispose();
    _contentsFocus.dispose();
    _readerFocus.dispose();
    _reading.dispose();
    _pageNode.dispose();
    HardwareKeyboard.instance.removeHandler(_onAnyKey);
    super.dispose();
  }

  // ---- search ----------------------------------------------------------

  void _onQuery(String text) {
    _debounce?.cancel();
    _debounce = Timer(DsDuration.searchDebounce, () {
      if (mounted) setState(() => _query = text.trim());
    });
  }

  void _clearSearch() {
    _debounce?.cancel();
    _search.clear();
    setState(() => _query = '');
  }

  /// Ctrl+F searches the page in sight; with none (search results, the contents
  /// on a phone, a page still loading), it goes to the search of the whole
  /// help.
  void _findOnPage() {
    if (_query.isEmpty && _reading.attached && !_phoneContentsShown) {
      _reading.openFind();
    } else {
      _focusSearch();
    }
  }

  /// On a phone the contents take the place of the page.
  bool _phoneContentsShown = false;

  void _focusSearch() {
    // The letters typed right after the key go into it.
    TypedIntoField.begin(_searchFocus);
    _searchFocus.requestFocus();
    _search.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _search.text.length,
    );
  }

  // ---- navigation ------------------------------------------------------

  void _scrollTo(String anchor) {
    // Makes the heading's section the current one in the contents immediately.
    _reading.show(
      _anchors.containsKey(anchor) ? anchor : _aliases[anchor] ?? anchor,
    );
    if (_book) {
      _bookView.currentState?.showAnchor(anchor);
      return;
    }
    final key = _anchors[anchor] ?? _anchors[_aliases[anchor]];
    final ctx = key?.currentContext;
    final box = ctx?.findRenderObject();
    if (ctx == null || (box is RenderBox && !box.hasSize)) {
      _pendingAnchor = anchor;
      return;
    }
    _pendingAnchor = null;
    unawaited(
      Scrollable.ensureVisible(
        ctx,
        duration: DsMotion.of(context, DsDuration.scroll),
        curve: DsMotion.standard,
        alignment: 0.02,
      ),
    );
  }

  /// Maps the server's anchors ([bookAnchorOf]) of the headings on a
  /// «Можливості програми» page to their anchors in the client, because a
  /// `help.search` hit names the server ones.
  final _aliases = <String, String>{};

  String? _resolvedId;

  /// Opens page [id] (at [anchor]). From search results the page opens on top
  /// of this one, with the search kept here: «Назад» (Esc, Alt+←) returns to
  /// the same results on the same hit, and the next hit opens without retyping
  /// the query; so does a hit on the page that is already open.
  void _openPage(String id, {String? anchor}) {
    final searching = _query.isNotEmpty;
    setState(() => _contentsOpen = false);
    final same =
        id == _resolvedId || (isBookPage(id) && id == widget.id && _book);
    if (same && !searching) {
      if (anchor != null) {
        _scrollTo(anchor);
      } else {
        _toTop();
      }
      _readerFocus.requestFocus();
      return;
    }
    ref.read(helpForwardProvider.notifier).clear();
    unawaited(context.push<void>(AppRoutes.help(id, anchor: anchor)));
  }

  void _toTop() {
    _reading.forget();
    if (_book) {
      _bookView.currentState?.showTop();
    } else if (_scroll.hasClients) {
      _scroll.jumpTo(0);
    }
  }

  /// Where «Назад» goes from a page opened by its address, with nothing under
  /// it: from a part of an area to the area, from an area to the first page of
  /// the book, from the book or a «Можливості програми» page to the help; from
  /// the help itself, nowhere.
  String? get _parentLocation {
    final id = widget.id;
    if (id == null) return null;
    if (isBookPage(id) && id != bookRootId) {
      return AppRoutes.help(id.substring(0, id.lastIndexOf('/')));
    }
    return AppRoutes.helpRoot;
  }

  /// Whether «Назад» has something to do here.
  bool get _canBack =>
      _search.text.isNotEmpty || context.canPop() || _parentLocation != null;

  /// The help's «Назад»: the frame's «←», Esc, Alt+←, Alt+Backspace and a
  /// phone's system «назад» (`PageFrame.onBack`). The search is closed first;
  /// then it returns to the page this one was opened from (search results,
  /// another help page, the screen F1 was pressed on); a page opened by its
  /// address goes to its parent ([_parentLocation]).
  void _back() {
    if (_search.text.isNotEmpty) {
      _clearSearch();
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _readerFocus.requestFocus();
      });
      return;
    }
    final here = routerLocation(context);
    if (context.canPop()) {
      ref.read(helpForwardProvider.notifier).push(here);
      context.pop();
      return;
    }
    final parent = _parentLocation;
    if (parent == null) return;
    ref.read(helpForwardProvider.notifier).push(here);
    context.go(parent);
  }

  void _forward() {
    final next = ref.read(helpForwardProvider.notifier).take();
    if (next != null) unawaited(context.push<void>(next));
  }

  void _switchPane() {
    if (_contentsFocus.hasFocus && _readerFocus.context != null) {
      _readerFocus.requestFocus();
    } else if (_contentsFocus.context != null) {
      _contentsFocus.requestFocus();
    } else {
      _readerFocus.requestFocus();
    }
  }

  /// The page to show: [HelpPage.id] if it exists, otherwise the page of
  /// [HelpPage.section], otherwise the first page.
  HelpPageMeta? _resolve(List<HelpPageMeta> index) {
    if (index.isEmpty) return null;
    HelpPageMeta? byId(String? id) {
      if (id == null) return null;
      // `02-main` (a file name) and `main` (the id) name the same page.
      final bare = id.replaceFirst(RegExp(r'^\d+-'), '');
      return index.where((p) => p.id == id).firstOrNull ??
          index.where((p) => p.id == bare).firstOrNull;
    }

    final section = widget.section;
    // A document's anchor (`doc-<code>`) identifies its page, because a
    // document of one section may be described on the page of its module (ФОП
    // documents are placed in «Головне» and described in «ФОП»).
    final anchor = widget.anchor;
    if (anchor != null) {
      final requested = byId(widget.id);
      bool holds(HelpPageMeta p) => p.headings.any((h) => h.anchor == anchor);
      if (requested == null || !holds(requested)) {
        final holders = index.where(holds).toList();
        final holder =
            holders.where((p) => p.section == section).firstOrNull ??
            holders.firstOrNull;
        if (holder != null) return holder;
      }
    }
    return byId(widget.id) ??
        (section == null
            ? null
            : index.where((p) => p.section == section).firstOrNull) ??
        byId(helpHomePage) ??
        index.first;
  }

  /// Opens links of the pages: `app:` deep links into the program,
  /// anchors and other help pages, external norms.
  void _onLink(String? href) {
    if (href == null || href.isEmpty) return;
    _follow(helpLinkTarget(href));
  }

  void _follow(HelpLinkTarget target) {
    switch (target) {
      case HelpLinkApp(:final location):
        context.go(location);
      case HelpLinkAnchor(:final anchor):
        _scrollTo(anchor);
      case HelpLinkPage(:final id, :final anchor):
        _openPage(id, anchor: anchor);
      case HelpLinkExternal(:final url):
        unawaited(_openExternal(url));
    }
  }

  Future<void> _openExternal(String url) async {
    final ok = await ref.read(urlOpenerProvider)(url);
    if (!ok && mounted) {
      showErrorSnack(
        context,
        UserError('Не вдалося відкрити посилання $url. Скопіюйте його вручну.'),
      );
    }
  }

  // ---- build -------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    final index = ref.watch(helpIndexProvider);
    final pages = index.value;
    // A page of the book does not wait for the contents of «Можливості
    // програми»; a page of those does.
    if (!_book && pages == null) {
      return _keys(
        index.hasError
            ? PageFrame(
                title: 'Можливості програми',
                onBack: _onBack,
                child: ErrorPanel(
                  error: index.error is HelpUnavailable
                      ? UserError((index.error! as HelpUnavailable).message)
                      : index.error!,
                  onRetry: () => ref.invalidate(helpIndexProvider),
                ),
              )
            : const LoadingIndicator(label: 'Завантаження довідки…'),
      );
    }
    final current = _book || pages == null ? null : _resolve(pages);
    _resolvedId = _book ? widget.id : current?.id;
    // For `/help?anchor=doc-…` (opened before the contents were loaded), goes
    // to the canonical address of the page that has the anchor, so that the URL
    // can be shared and «Назад» returns to the same place.
    final anchor = widget.anchor;
    if (!_book &&
        widget.id == null &&
        current != null &&
        anchor != null &&
        current.headings.any((h) => h.anchor == anchor)) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        final canonical = AppRoutes.help(
          current.id,
          anchor: anchor,
          section: widget.section,
        );
        // If the help was put over a screen (F1 puts it over the journal or
        // form it was pressed on), replaces this page and keeps what lies under
        // it, so «Назад» returns there; a page opened by its address uses `go`.
        if (PageBack.isPushed(context)) {
          context.replace(canonical);
        } else {
          context.go(canonical);
        }
      });
      return const LoadingIndicator();
    }
    final List<HelpHeading> headings;
    if (_book) {
      headings =
          ref.watch(bookPageProvider(widget.id!)).value?.headings ?? const [];
    } else if (current == null) {
      headings = const [];
    } else {
      headings =
          ref
              .watch(helpDocumentProvider(current.id))
              .value
              ?.headings
              .toList() ??
          current.headings;
    }
    Widget contents({required bool withSearch}) => HelpContents(
      features: pages,
      current: _resolvedId,
      headings: headings,
      onOpen: _openPage,
      search: withSearch ? _searchField() : null,
      entryFocus: _contentsFocus,
      section: _reading.section,
    );
    final page = _book
        ? BookPageView(
            key: _bookView,
            id: widget.id!,
            anchor: widget.anchor,
            onLink: _follow,
            focusNode: _readerFocus,
            onBack: _onBack,
            actions: _pageActions(),
            handle: _reading,
          )
        : current == null
        ? PageFrame(
            title: 'Можливості програми',
            onBack: _onBack,
            actions: _forwardAction(),
            child: EmptyState(
              icon: Icons.help_outline,
              message: widget.id == null
                  ? 'Сторінок довідки ще немає.'
                  : 'Сторінки «${widget.id}» поки немає. Виберіть '
                        'розділ у змісті ліворуч.',
            ),
          )
        : _pageView(current);
    // Keeps the page under the search results, so Esc returns to the same place
    // and a hit on the open page scrolls it instead of opening a new one.
    final main = IndexedStack(
      index: _query.isEmpty ? 0 : 1,
      sizing: StackFit.expand,
      children: [
        page,
        if (_query.isNotEmpty)
          HelpSearchResults(
            query: _query,
            onOpen: _openPage,
            focusNode: _resultsFocus,
            onBack: _onBack,
            actions: _forwardAction(),
            current: _resolvedId,
          )
        else
          const SizedBox.shrink(),
      ],
    );
    return _keys(
      LayoutBuilder(
        builder: (context, constraints) {
          // On a phone the search is on top, with the contents or the page
          // under it in turn, because beside the contents the page would have
          // no width left.
          final phone = DsBreakpoint.isPhone(constraints.maxWidth);
          _phoneContentsShown = phone && _contentsOpen && _query.isEmpty;
          if (phone) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.all(DsSpace.lg),
                  child: Row(
                    children: [
                      ToolbarIconButton(
                        key: const Key('help-contents'),
                        tooltip: _contentsOpen ? 'До сторінки' : 'Зміст',
                        icon: _contentsOpen
                            ? Icons.article_outlined
                            : Icons.toc,
                        onPressed: () =>
                            setState(() => _contentsOpen = !_contentsOpen),
                      ),
                      const SizedBox(width: DsSpace.md),
                      Expanded(child: _searchField()),
                    ],
                  ),
                ),
                const Divider(),
                Expanded(
                  child: _contentsOpen && _query.isEmpty
                      ? contents(withSearch: false)
                      : main,
                ),
              ],
            );
          }
          // The contents take a share of the window between the minimum and
          // maximum width: at 1280 px the page keeps its text wide, and at 2560
          // px the book's long titles fit.
          final width = (constraints.maxWidth * _contentsShare).clamp(
            _contentsMinWidth,
            _contentsMaxWidth,
          );
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(width: width, child: contents(withSearch: true)),
              const VerticalDivider(width: 1),
              Expanded(child: main),
            ],
          );
        },
      ),
    );
  }

  /// The minimum and maximum width of the contents beside the page, and their
  /// share of the window.
  static const double _contentsMinWidth = 300;
  static const double _contentsMaxWidth = 420;
  static const double _contentsShare = 0.22;

  /// The keys of the whole help.
  Widget _keys(Widget child) => CallbackShortcuts(
    bindings: {
      helpFindKey: _findOnPage,
      helpSearchKey: _focusSearch,
      helpBackKey: _back,
      helpBackAltKey: _back,
      const SingleActivator(LogicalKeyboardKey.backspace, alt: true): _back,
      helpForwardKey: _forward,
      helpPaneKey: _switchPane,
      const SingleActivator(LogicalKeyboardKey.f6, shift: true): _switchPane,
    },
    child: Focus(
      focusNode: _pageNode,
      autofocus: true,
      includeSemantics: false,
      child: Listener(
        behavior: HitTestBehavior.translucent,
        onPointerDown: (_) => _untouched = false,
        child: FocusTraversalGroup(child: child),
      ),
    ),
  );

  /// «Назад» and «Вперед» before the page title. The way back of every help
  /// frame (`PageFrame.onBack`): the frame puts its «←», the same throughout
  /// the program, before the title, and Esc, Alt+← and a phone's system «назад»
  /// do the same. `null` if there is nowhere to go, so there is no «←».
  VoidCallback? get _onBack => _canBack ? _back : null;

  /// «Вперед» among the actions of the frame, while «Назад» has left a page
  /// to go forward to (Alt+→).
  List<Widget> _forwardAction() => [
    if (ref.watch(helpForwardProvider).isNotEmpty)
      ToolbarIconButton(
        key: const Key('help-forward'),
        tooltip: AppCommands.withKey(context, 'Вперед', helpForwardKey),
        icon: Icons.arrow_forward,
        onPressed: _forward,
      ),
  ];

  /// «Знайти на сторінці», the search on the open page (Ctrl+F), because a
  /// phone and a tablet without a keyboard have no Ctrl+F. It is an icon, so it
  /// takes no room from the title; it is there for the mouse too.
  Widget _findOnPageButton() => ToolbarIconButton(
    key: const Key('help-find-on-page'),
    tooltip: AppCommands.withKey(context, 'Знайти на сторінці', helpFindKey),
    icon: Icons.find_in_page_outlined,
    onPressed: _reading.openFind,
  );

  List<Widget> _pageActions() {
    final pageUri = currentPageUri();
    // On a phone the frame keeps its height for the text (a new tab is a
    // matter of a browser on a desktop).
    if (DsBreakpoint.isCompactWindow(MediaQuery.sizeOf(context))) {
      return [..._forwardAction(), _findOnPageButton()];
    }
    return [
      ..._forwardAction(),
      _findOnPageButton(),
      if (pageUri != null)
        TextButton.icon(
          onPressed: () => unawaited(openExternalUrl(pageUri.toString())),
          icon: const Icon(Icons.open_in_new),
          label: const Text('Відкрити в новій вкладці'),
        ),
    ];
  }

  Widget _searchField() => DsSearchField(
    key: const Key('help-search'),
    controller: _search,
    focusNode: _searchFocus,
    onChanged: _onQuery,
    hint: 'Пошук у довідці (ПН, 361, накладна…)',
    onClear: _clearSearch,
    list: _resultsFocus,
    onSubmitted: (text) {
      _debounce?.cancel();
      setState(() => _query = text.trim());
    },
  );

  Widget _pageView(HelpPageMeta meta) {
    final doc = ref.watch(helpDocumentProvider(meta.id));
    return doc.when(
      skipLoadingOnReload: true,
      loading: () => const LoadingIndicator(),
      error: (e, _) => PageFrame(
        title: meta.title,
        onBack: _onBack,
        actions: _forwardAction(),
        child: ErrorPanel(
          error: e is HelpUnavailable ? UserError(e.message) : e,
          onRetry: () => ref.invalidate(helpDocumentProvider(meta.id)),
        ),
      ),
      data: (d) {
        _aliases
          ..clear()
          ..addAll({
            for (final h in d.headings) bookAnchorOf(h.text): h.anchor,
          });
        if (_pendingAnchor != null) {
          final anchor = _pendingAnchor!;
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) _scrollTo(anchor);
          });
        }
        // The page status is shown in the contents, not here.
        return PageFrame(
          title: d.meta.title,
          onBack: _onBack,
          actions: _pageActions(),
          child: _Document(
            key: ValueKey(d.meta.id),
            doc: d,
            scroll: _scroll,
            anchors: _anchors,
            onLink: _onLink,
            focusNode: _readerFocus,
            pieceKeys: _pieceKeys,
            handle: _reading,
          ),
        );
      },
    );
  }
}

/// The pages «Назад» left, the last on top: Alt+→ and «Вперед» open them
/// again; opening another page forgets them.
final helpForwardProvider = NotifierProvider<HelpForward, List<String>>(
  HelpForward.new,
);

class HelpForward extends Notifier<List<String>> {
  @override
  List<String> build() => const [];

  void push(String location) => state = [...state, location];

  /// The last page left, taken off the list.
  String? take() {
    if (state.isEmpty) return null;
    final last = state.last;
    state = state.sublist(0, state.length - 1);
    return last;
  }

  void clear() {
    if (state.isNotEmpty) state = const [];
  }
}

/// Where a link of a help page leads.
sealed class HelpLinkTarget {
  const HelpLinkTarget();
}

class HelpLinkApp extends HelpLinkTarget {
  const HelpLinkApp(this.location);
  final String location;
}

class HelpLinkAnchor extends HelpLinkTarget {
  const HelpLinkAnchor(this.anchor);
  final String anchor;
}

class HelpLinkPage extends HelpLinkTarget {
  const HelpLinkPage(this.id, this.anchor);
  final String id;
  final String? anchor;
}

class HelpLinkExternal extends HelpLinkTarget {
  const HelpLinkExternal(this.url);
  final String url;
}

/// Classifies a link on a page:
/// - `app:/documents/new/trade.sales_invoice`, `app:report/trial_balance`,
///   `app:section/inventory`: a place in the program;
/// - `#doc-vat.tax_invoice`: a heading on the same page;
/// - `03-sales.md#doc-trade.sales_invoice`, `sales`: another page;
/// - `https://zakon.rada.gov.ua/…`: an external address.
HelpLinkTarget helpLinkTarget(String href) {
  if (href.startsWith('app:')) {
    var rest = href.substring(4);
    while (rest.startsWith('/')) {
      rest = rest.substring(1);
    }
    final uri = Uri.parse(rest);
    final seg = uri.pathSegments;
    if (seg.length >= 2 && seg.first == 'report') {
      return HelpLinkApp(
        AppRoutes.report(seg[1], params: uri.queryParameters, run: false),
      );
    }
    if (seg.length >= 2 && seg.first == 'section') {
      return HelpLinkApp(AppRoutes.section(seg[1]));
    }
    if (seg.length >= 2 && seg.first == 'catalog') {
      return HelpLinkApp(AppRoutes.catalog(seg[1]));
    }
    return HelpLinkApp('/$rest');
  }
  if (href.startsWith('#')) return HelpLinkAnchor(_decoded(href.substring(1)));
  final lower = href.toLowerCase();
  if (lower.startsWith('http://') ||
      lower.startsWith('https://') ||
      lower.startsWith('mailto:')) {
    return HelpLinkExternal(href);
  }
  final hash = href.indexOf('#');
  var path = hash < 0 ? href : href.substring(0, hash);
  final anchor = hash < 0 ? null : _decoded(href.substring(hash + 1));
  path = path.split('/').last;
  if (path.endsWith('.md')) path = path.substring(0, path.length - 3);
  // `03-sales` → `sales`: files are numbered, ids are not.
  path = path.replaceFirst(RegExp(r'^\d+-'), '');
  return HelpLinkPage(path, anchor);
}

/// A link's [anchor] as written: the renderer gives the address of a link
/// percent-encoded (`#%D0%B7…` for `#залік-авансу`).
String _decoded(String anchor) {
  try {
    return Uri.decodeComponent(anchor);
  } on ArgumentError {
    return anchor;
  }
}

/// A link on page [pageId] of the book (`book/trade/trade-1`). Links between
/// book pages are relative paths of their files (`../trade.md`,
/// `trade/trade-1.md#tradeadvance-…`) and become a [HelpLinkPage] of the book;
/// anchors, `app:` and external addresses are handled as by [helpLinkTarget].
/// `null` for a file the program does not have (a YAML case, a rule's source, a
/// developers' document) or a page [isPage] does not know: its text stays,
/// without the link.
HelpLinkTarget? bookLinkTarget(
  String pageId,
  String href,
  bool Function(String id) isPage,
) {
  final lower = href.toLowerCase();
  if (href.startsWith('#') ||
      href.startsWith('app:') ||
      lower.startsWith('http://') ||
      lower.startsWith('https://') ||
      lower.startsWith('mailto:')) {
    return helpLinkTarget(href);
  }
  final hash = href.indexOf('#');
  final path = hash < 0 ? href : href.substring(0, hash);
  final anchor = hash < 0 || hash == href.length - 1
      ? null
      : _decoded(href.substring(hash + 1));
  if (path.isEmpty) return anchor == null ? null : HelpLinkAnchor(anchor);
  // The directory of the file of [pageId]: `book` and `book/trade` are at the
  // root of the book, `book/trade/trade-1` is in `trade/`.
  final own = pageId == bookRootId
      ? const <String>[]
      : pageId.substring(bookRootId.length + 1).split('/');
  final parts = own.isEmpty ? <String>[] : own.sublist(0, own.length - 1);
  for (final s in path.split('/')) {
    if (s == '..') {
      if (parts.isEmpty) return null;
      parts.removeLast();
    } else if (s.isNotEmpty && s != '.') {
      parts.add(s);
    }
  }
  if (parts.isEmpty || !parts.last.endsWith('.md')) return null;
  parts.last = parts.last.substring(0, parts.last.length - 3);
  final id = parts.length == 1 && parts.single == 'README'
      ? bookRootId
      : '$bookRootId/${parts.join('/')}';
  return isPage(id) ? HelpLinkPage(id, anchor) : null;
}

class _Document extends ConsumerWidget {
  const _Document({
    super.key,
    required this.doc,
    required this.scroll,
    required this.anchors,
    required this.onLink,
    required this.focusNode,
    required this.pieceKeys,
    required this.handle,
  });

  /// The section and the search on the page ([HelpReader.handle]).
  final HelpReaderHandle handle;

  /// The keys of the blocks ([ReaderPieces]).
  final Map<int, GlobalKey> pieceKeys;
  final HelpDocument doc;
  final ScrollController scroll;
  final Map<String, GlobalKey> anchors;
  final ValueChanged<String?> onLink;
  final FocusNode focusNode;

  List<AutoRow> Function(String) _rows(WidgetRef ref) {
    final docs = ref.watch(documentTypesProvider).value ?? const [];
    final reports = ref.watch(reportsMetaProvider).value ?? const [];
    final sections = ref.watch(navSectionsProvider);
    String sectionOf(bool Function(SectionInfo) test) =>
        sections.where(test).map((s) => s.label).firstOrNull ?? '—';
    final index = ref.watch(helpIndexProvider).value ?? const [];
    final infoModules =
        ref.watch(systemInfoProvider).value?.modules ?? const <ModuleInfo>[];
    // A page of the closing lists the financial statements too ([helpAreaOf]).
    bool mine(String module) => helpPageCovers(
      doc.meta,
      module,
      helpAreaOf(module, index, infoModules),
    );
    return (kind) => switch (kind) {
      'documents' => [
        for (final d in docs)
          if (mine(d.module) && !d.system)
            (
              code: d.code,
              label: d.label,
              note: d.postable ? 'проводиться' : 'не проводиться',
            ),
      ],
      'reports' => [
        for (final r in reports)
          if (mine(r.module))
            (
              code: r.code,
              label: r.label,
              note: sectionOf((s) => s.containsReport(r.code)),
            ),
      ],
      'printForms' => [
        for (final DocumentTypeMeta d in docs)
          if (mine(d.module) && d.printable)
            (code: d.code, label: d.label, note: 'кнопка «Друк ▾» у формі'),
      ],
      _ => const [],
    };
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final theme = Theme.of(context);
    final showCodes = ref.watch(
      interfacePrefsProvider.select((p) => p.showTechCodes),
    );
    final rows = _rows(ref);
    final sheet = helpStyleSheet(theme);
    final phone = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
    final pad = phone ? DsPage.gutter : DsSpace.xl;
    anchors.clear();
    // The bodies as shown: the automatic appendices built.
    final bodies = [
      for (final b in doc.blocks)
        b.body.isEmpty
            ? ''
            : expandAutoMarkers(b.body, rows: rows, showCodes: showCodes),
    ];
    final pieces = _BlockPieces(doc.blocks, bodies, pieceKeys, scroll);
    Widget markdown(String data) => MarkdownBody(
      data: data,
      styleSheet: sheet,
      onTapLink: (_, href, _) => onLink(href),
    );
    return HelpReader(
      controller: scroll,
      focusNode: focusNode,
      handle: handle,
      pieces: pieces,
      copyAll: () => (
        text: markdownToCopyText(blocksToMarkdown(doc.blocks)),
        what: 'сторінку «${doc.meta.title}»',
      ),
      copySection: (piece) {
        final section = sectionAt(
          doc.blocks,
          piece ?? pieces.firstInView(),
          level: 3,
        );
        if (section == null) return null;
        return (
          text: markdownToCopyText(blocksToMarkdown(section)),
          what: 'розділ «${helpHeadingLabel(section.first.heading!.text)}»',
        );
      },
      child: SingleChildScrollView(
        controller: scroll,
        padding: EdgeInsets.fromLTRB(pad, DsSpace.lg, pad, 48),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: helpReadingWidth),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final (i, b) in doc.blocks.indexed)
                KeyedSubtree(
                  key: pieceKeys.putIfAbsent(i, GlobalKey.new),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      if (b.heading != null)
                        HelpHeadingText(
                          key: anchors.putIfAbsent(
                            b.heading!.anchor,
                            GlobalKey.new,
                          ),
                          heading: b.heading!,
                        ),
                      // A table apart, with «Копіювати таблицю».
                      for (final (k, run) in tableRuns(bodies[i]).indexed) ...[
                        if (k > 0) SizedBox(height: sheet.blockSpacing),
                        if (run.table)
                          HelpTable(
                            markdown: run.markdown,
                            child: markdown(run.markdown),
                          )
                        else
                          markdown(run.markdown),
                      ],
                    ],
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The blocks of a page of «Можливості програми» for [HelpReader]: all of
/// them are built (a page is short).
class _BlockPieces implements ReaderPieces {
  _BlockPieces(this.blocks, this.bodies, this.keys, this.scroll);

  final List<HelpBlock> blocks;

  /// The body of each block as shown (with the automatic appendices built).
  final List<String> bodies;
  late final _texts = [
    for (final (i, b) in blocks.indexed)
      [
        if (b.heading case final h?) helpHeadingLabel(h.text),
        markdownToPlain(bodies[i]),
      ].join('\n'),
  ];
  final Map<int, GlobalKey> keys;
  final ScrollController scroll;

  @override
  int get length => blocks.length;

  @override
  bool mayHaveTargets(int i) => markdownHasLink(blocks[i].body);

  @override
  BuildContext? contextOf(int i) => keys[i]?.currentContext;

  @override
  Future<BuildContext?> bring(int i) async => contextOf(i);

  @override
  int firstInView() =>
      firstInViewOf(keys, scroll.hasClients ? scroll.position : null);

  @override
  int lastInView() =>
      lastInViewOf(keys, scroll.hasClients ? scroll.position : null);

  @override
  HelpHeading? headingOf(int i) => blocks[i].heading;

  @override
  String textOf(int i) => _texts[i];
}

/// A heading of a page of the help: the levels of an article (h1…h4) on
/// the type scale of the theme.
class HelpHeadingText extends StatelessWidget {
  const HelpHeadingText({super.key, required this.heading});

  final HelpHeading heading;

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    final style = switch (heading.level) {
      1 => t.headlineSmall,
      2 => t.titleLarge,
      3 => t.titleMedium,
      _ => t.titleSmall,
    };
    return Padding(
      padding: EdgeInsets.only(top: heading.level <= 2 ? 20 : 14, bottom: 6),
      child: Text(helpHeadingLabel(heading.text), style: style),
    );
  }
}

/// Markdown styles from the application theme (the renderer would
/// otherwise use its own default theme).
MarkdownStyleSheet helpStyleSheet(ThemeData theme) {
  final t = theme.textTheme;
  final scheme = theme.colorScheme;
  final body = t.bodyMedium?.copyWith(
    fontSize: DsFontSize.reading,
    height: 1.45,
  );
  return MarkdownStyleSheet(
    p: body,
    a: body?.copyWith(
      color: scheme.primary,
      decoration: TextDecoration.underline,
    ),
    strong: const TextStyle(fontWeight: DsFontWeight.strong),
    em: const TextStyle(fontStyle: FontStyle.italic),
    code: body?.copyWith(
      fontFamily: DsFont.mono,
      fontSize: DsFontSize.body,
      backgroundColor: scheme.surfaceContainerHighest,
    ),
    h1: t.headlineSmall,
    h2: t.titleLarge,
    h3: t.titleMedium,
    h4: t.titleSmall,
    h5: t.titleSmall,
    h6: t.titleSmall,
    blockSpacing: 10,
    listIndent: 24,
    listBullet: body,
    blockquote: body,
    blockquotePadding: const EdgeInsets.all(10),
    blockquoteDecoration: BoxDecoration(
      color: scheme.surfaceContainerHigh,
      border: Border(left: BorderSide(color: scheme.primary, width: 3)),
    ),
    codeblockPadding: const EdgeInsets.all(10),
    codeblockDecoration: BoxDecoration(
      color: scheme.surfaceContainerHighest,
      borderRadius: BorderRadius.circular(DsShape.ofTheme(theme).radiusControl),
    ),
    tableHead: body?.copyWith(fontWeight: DsFontWeight.strong),
    tableBody: body,
    tableBorder: TableBorder.all(color: scheme.outlineVariant),
    tableCellsPadding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
    tableHeadCellsDecoration: BoxDecoration(color: scheme.surfaceContainerHigh),
    // A column is as wide as its text up to [helpCellMaxWidth], and longer text
    // wraps. A table wider than the page scrolls sideways on its own (an
    // intrinsic width puts it into a horizontal scroll view with a scroll bar),
    // but the page does not, even on a phone.
    tableColumnWidth: const _CappedColumnWidth(helpCellMaxWidth),
    tableScrollbarThumbVisibility: true,
    horizontalRuleDecoration: BoxDecoration(
      border: Border(top: BorderSide(color: scheme.outlineVariant)),
    ),
  );
}

/// The maximum width of a help table column before its text wraps.
const double helpCellMaxWidth = 360;

/// [IntrinsicColumnWidth] (so the renderer scrolls a wide table sideways)
/// no wider than [cap].
class _CappedColumnWidth extends IntrinsicColumnWidth {
  const _CappedColumnWidth(this.cap);

  final double cap;

  @override
  double minIntrinsicWidth(Iterable<RenderBox> cells, double containerWidth) =>
      math.min(super.minIntrinsicWidth(cells, containerWidth), cap);

  @override
  double maxIntrinsicWidth(Iterable<RenderBox> cells, double containerWidth) =>
      math.min(super.maxIntrinsicWidth(cells, containerWidth), cap);
}

/// The text of a search hit with the found words marked, like a highlighter on
/// paper: the shared look of found text ([MatchText.span]).
TextSpan helpHighlighted(BuildContext context, HelpSnippet s) =>
    MatchText.span(context, s.text, s.highlights);
