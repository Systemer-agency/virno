import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/models/target.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/tab_order.dart';
import '../../../core/ui/typed_ahead.dart';
import '../../../shell/client_screens.dart';
import '../../../shell/routes.dart';
import '../../../shell/target_place.dart';
import '../../documents/document_journal_page/create_type_dialog/create_type_dialog.dart';
import '../../reports/report_prefs.dart';
import '../menu_layout.dart';
import '../section_slots.dart';
import '../recent_documents.dart';
import '../sections_provider.dart';
import 'attention_block/attention_block.dart';
import 'create_sheet/create_sheet.dart';
import 'recent_block/recent_block.dart';
import 'section_bar/section_bar.dart';
import 'section_index/section_index.dart';
import 'section_search/section_search.dart';
import 'workspace_actions/workspace_actions.dart';
import 'workspace_data.dart';

/// The page of a business section — the workplace of its accounting area: the
/// search of the section, «Створити» (the main actions, keys 1…5), «Потребує
/// уваги» (the signals of the area with their numbers), «Нещодавні» (the latest
/// documents of the section) and the index «Усе в розділі» — every journal,
/// catalog, report and processor of the menu of the section, as the former page
/// had them.
///
/// Everything that differs between the sections is data of the server
/// (`meta.sections` and its `workspace`, `review.signal.list`): the page knows
/// no code of a type, a module or a section. It is built from the menu at once;
/// the numbers come later into tiles that already stand.
///
/// **A phone and a tablet**: the same blocks, laid out by the width. In the
/// window of a phone ([CompactWindow]) one column: the search, «Створити» as a
/// grid of two columns with the rest in its sheet ([CreateSheet]), «Потребує
/// уваги» as rows, «Нещодавні» as cards, the index folded into its groups. A
/// tablet held upright puts the index under «Нещодавні» as a grid of groups;
/// wider — the desktop, the index at the start of the page.
/// Pulling the page down asks the numbers and «Нещодавні» again, the heavy
/// counters too (Ctrl+Shift+F5).
///
/// **A section on the page of another one** ([SectionInfo.annex]: «Довідники» on
/// «Адміністрування», `menu_layout.dart`): under the lists of the page stand the
/// name of that section, its «Відкрити» buttons (the keys 1…5 are theirs) and
/// its lists. The address of that section (`/section/catalogs`: a bookmark, a
/// link of the help, Ctrl+K) opens the same page at the block.
class SectionPage extends ConsumerWidget {
  const SectionPage({super.key, required this.code});

  final String code;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final async = ref.watch(sectionsProvider);
    if (async.isLoading && !async.hasValue) {
      return const LoadingIndicator();
    }
    if (async.hasError && !async.hasValue) {
      return PageFrame(
        title: 'Розділ',
        child: ErrorPanel(
          error: async.error!,
          onRetry: () => ref.invalidate(sectionsProvider),
        ),
      );
    }
    final sections = async.value!;
    final entry = menuEntryOf(sections, code);
    final section = sections.where((s) => s.code == entry).firstOrNull;
    if (section == null) {
      return PageFrame(
        title: 'Розділ',
        child: EmptyState(
          icon: DsIcons.hide,
          message:
              'Розділ не використовується вибраною організацією або у ваших '
              'ролях немає жодного його пункту. Увімкнути показ усіх розділів '
              'можна в «Адміністрування → Налаштування інтерфейсу»; ролі '
              'призначає адміністратор бази.',
          action: FilledButton(
            onPressed: () => context.go(AppRoutes.dashboard),
            child: const Text('На Головну'),
          ),
        ),
      );
    }
    return _WorkspacePage(
      key: ValueKey('workspace:${section.code}'),
      section: section,
      atAnnex: section.code != code,
    );
  }
}

/// The workplace of [section] (see [SectionPage]).
class _WorkspacePage extends ConsumerStatefulWidget {
  const _WorkspacePage({
    super.key,
    required this.section,
    this.atAnnex = false,
  });

  final SectionInfo section;

  /// Whether the page opens at the block of [SectionInfo.annex].
  final bool atAnnex;

  @override
  ConsumerState<_WorkspacePage> createState() => _WorkspacePageState();
}

class _WorkspacePageState extends ConsumerState<_WorkspacePage> {
  final _search = TextEditingController();
  final _searchFocus = FocusNode(debugLabel: 'section-search');
  final _pageFocus = FocusNode(debugLabel: 'section-page', skipTraversal: true);
  final _recentFocus = FocusNode(debugLabel: 'section-recent');
  final _results = <FocusNode>[];
  final _actionsKey = GlobalKey<WorkspaceActionsState>();
  final _attentionKey = GlobalKey<AttentionBlockState>();
  final _indexKey = GlobalKey<SectionIndexState>();
  final _annexKey = GlobalKey();
  final _annexIndexKey = GlobalKey<SectionIndexState>();
  final _barKey = GlobalKey<SectionBarState>();

  /// The text the results are for (after the pause of the documents).
  String _query = '';
  Timer? _debounce;

  /// Timer that holds back the next request for the light counters
  /// ([signalsRefreshPause]).
  Timer? _refresh;

  /// Set when a change arrives while the page is under another one; the
  /// counters are requested when it is shown again.
  bool _stale = false;

  SectionInfo get _section => widget.section;

  @override
  void initState() {
    super.initState();
    // The floating button of a phone goes away while the search has the
    // keyboard.
    _searchFocus.addListener(_onSearchFocus);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (widget.atAnnex) _showAnnex();
      // Back in the section, the session's numbers are on screen immediately
      // and are requested again, including the heavy ones.
      final key = _signalsKey;
      if (key != null && ref.read(sectionSignalsProvider(key)).hasValue) {
        ref.read(sectionSignalsProvider(key).notifier).refreshAll();
      }
    });
  }

  /// Scrolls to the block of the annex, if the window does not show it whole.
  void _showAnnex() {
    if (_annexKey.currentContext case final block?) {
      unawaited(Scrollable.ensureVisible(block));
    }
  }

  /// The router the page follows to learn it is shown again.
  RouterDelegate<Object?>? _router;

  /// Set while another page covers this one (a form, a journal, a report); when
  /// it closes, the light counters are requested again.
  bool _covered = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // On return from a page over this one (a form opened from here, from
    // «Нещодавні» or from the search; «←», Esc, Alt+←), the light counters are
    // requested again in the background (back in the section, the numbers are
    // on screen immediately and are requested again). This does not rely on a
    // change that arrived meanwhile: a page out of view does not receive
    // changes (its listeners are paused), and `ModalRoute.of` does not call
    // this again when the page becomes current (otherwise the tile would keep
    // «Усе гаразд» after a draft is written in its form).
    final router = GoRouter.maybeOf(context)?.routerDelegate;
    if (router != _router) {
      _router?.removeListener(_onRoute);
      _router = router?..addListener(_onRoute);
    }
  }

  void _onRoute() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (!_shown) {
        _covered = true;
        _barKey.currentState?.close(navigates: true);
        return;
      }
      if (_covered || _stale) {
        _covered = false;
        _scheduleRefresh();
      }
    });
  }

  @override
  void dispose() {
    _router?.removeListener(_onRoute);
    _debounce?.cancel();
    _refresh?.cancel();
    _search.dispose();
    _searchFocus.dispose();
    _pageFocus.dispose();
    _recentFocus.dispose();
    for (final n in _results) {
      n.dispose();
    }
    super.dispose();
  }

  bool get _shown => ModalRoute.of(context)?.isCurrent ?? true;

  void _onSearchFocus() {
    if (!mounted) return;
    if (_searchFocus.hasFocus) _barKey.currentState?.close();
    setState(() {});
  }

  // --- data ------------------------------------------------------------------

  List<SignalInfo> get _signals => workspaceSignals(_section);

  /// The actions of the section itself, in the block over its lists.
  List<WorkspaceAction> get _ownActions =>
      _section.workspace?.actions ?? const [];

  /// The actions of the annex, in its block. A section with actions of its own
  /// keeps the keys 1…5 for them.
  List<WorkspaceAction> get _annexActions => _ownActions.isEmpty
      ? _section.annex?.workspace?.actions ?? const []
      : const [];

  /// What the keys 1…5 run.
  List<WorkspaceAction> get _actions => [..._ownActions, ..._annexActions];

  /// The section's document types that the user may view (the menu has no
  /// others).
  List<String> get _documentTypes => [
    for (final i in _section.items)
      if (i.kind == MenuItemKind.document) i.code,
  ];

  WorkspaceKey? get _signalsKey {
    final org = ref.read(activeOrgIdProvider);
    if (org == null || _signals.isEmpty) return null;
    return workspaceKey(
      org: org,
      section: _section,
      period: ref.read(workingPeriodProvider).toString(),
    );
  }

  void _scheduleRefresh() {
    _stale = true;
    _refresh?.cancel();
    _refresh = Timer(signalsRefreshPause, () {
      if (!mounted || !_shown) return;
      _stale = false;
      if (_signalsKey case final key?) {
        unawaited(
          ref.read(sectionSignalsProvider(key).notifier).refreshLight(),
        );
      }
    });
  }

  void _refreshAll() {
    if (_signalsKey case final key?) {
      ref.read(sectionSignalsProvider(key).notifier).refreshAll();
    }
    ref.invalidate(recentDocumentsProvider);
  }

  /// A finger pull-down, the same as Ctrl+Shift+F5; the refresh spinner stays
  /// until the numbers arrive.
  Future<void> _pullRefresh() async {
    _refreshAll();
    final key = _signalsKey;
    if (key == null) return;
    try {
      await ref.read(sectionSignalsProvider(key).future);
    } on Object catch (_) {
      // The block shows its error itself.
    }
  }

  /// Whether the user may create a document in the section (Ins, «Усі види
  /// документів…»).
  bool get _canCreate =>
      _section.items.any((i) => i.kind == MenuItemKind.document && i.create);

  /// The floating button «Створити» of a phone: the sheet of the actions
  /// of the area; a section without actions — the types of its documents
  /// at once.
  Future<void> _openCreateSheet() async {
    final actions = _actions;
    if (actions.isEmpty) return _createMenu();
    final choice = await showAppDialog<CreateSheetChoice>(
      context,
      builder: (context) => CreateSheet(actions: actions, allTypes: _canCreate),
    );
    if (!mounted) return;
    switch (choice) {
      case CreateSheetAction(:final action):
        _runAction(action);
      case CreateSheetAllTypes():
        await _createMenu();
      case null:
    }
  }

  // --- opening ---------------------------------------------------------------

  Future<void> _go(String location) async {
    ref.read(lastSectionProvider.notifier).set(_section.code);
    await pushPage(context, location);
  }

  Future<void> _runProcessor(SectionItem item) async {
    final route = item.route ?? '';
    if (route.isNotEmpty &&
        isClientRoute(route, ref.read(clientScreensProvider))) {
      // Opens over the section, like the other items, so the screen's «←»
      // returns here.
      await _go(route);
      return;
    }
    // The page the module of the processor draws (processorScreen), on the
    // working period, over the section as the other items.
    if (processorScreenOf(ref.read(activeModulesProvider), item.code)
        case final screen?) {
      await _go(screen.route);
      return;
    }
    final org = ref.read(activeOrgIdProvider);
    if (org == null) {
      showErrorSnack(context, const UserError('Спершу створіть організацію'));
      return;
    }
    if (item.method != null) {
      await _go(AppRoutes.processor(_section.code, item.code));
      return;
    }
    showErrorSnack(
      context,
      UserError('Обробка «${item.label}» недоступна в цій версії клієнта'),
    );
  }

  void _openItem(SectionItem item) {
    switch (item.kind) {
      case MenuItemKind.document:
        unawaited(_go(AppRoutes.documentJournal(type: item.code)));
      case MenuItemKind.catalog:
        unawaited(_go(AppRoutes.catalog(item.code)));
      case MenuItemKind.report:
        unawaited(_go(AppRoutes.report(item.code, params: item.params)));
      case MenuItemKind.processor:
        unawaited(_runProcessor(item));
    }
  }

  /// Opens [target] where the menu, Ctrl+K and a link open it.
  void _openTarget(Target target) {
    final modules = ref.read(activeModulesProvider);
    final place = targetPlace(
      target,
      sections: ref.read(sectionsProvider).value ?? const [],
      screens: ref.read(clientScreensProvider),
      moduleScreen: (code, period) => processorScreenOf(
        modules,
        code,
      )?.location(period: Period.tryParse(period)),
    );
    switch (place) {
      case TargetRoute(:final location):
        unawaited(_go(location));
      case TargetNowhere(:final reason):
        showErrorSnack(context, UserError(reason));
    }
  }

  void _runAction(WorkspaceAction action) => _openTarget(action.target);

  void _openSignal(SignalValue value) {
    if (value.target case final t?) _openTarget(t);
  }

  void _openAll() => unawaited(
    _go(
      _documentTypes.length == 1
          ? AppRoutes.documentJournal(type: _documentTypes.single)
          : AppRoutes.documentJournal(section: _section.code),
    ),
  );

  /// «ⓘ» beside the section name on a phone: what the area is about (the line
  /// under the title in a wider window).
  Future<void> _about(String summary) => showAppDialog<void>(
    context,
    builder: (context) => AppDialog(
      key: const Key('ws-about'),
      title: _section.label,
      size: DialogSize.small,
      dismiss: DialogDismiss.close,
      child: Text(summary),
    ),
  );

  Future<void> _explain(SignalInfo signal) => showAppDialog<void>(
    context,
    builder: (context) => AppDialog(
      key: const Key('ws-signal-explain'),
      title: signal.label,
      size: DialogSize.small,
      dismiss: DialogDismiss.close,
      child: Text(signal.explain ?? ''),
    ),
  );

  /// Ins: «Створити…» lists every document type in the section that the user
  /// may create, those on the «Створити» cards first.
  Future<void> _createMenu() async {
    final creatable = {
      for (final i in _section.items)
        if (i.kind == MenuItemKind.document && i.create) i.code,
    };
    if (creatable.isEmpty) {
      showErrorSnack(
        context,
        UserError(
          'Немає права створювати документи розділу «${_section.label}»',
        ),
      );
      return;
    }
    final List<DocumentTypeMeta> types;
    try {
      types = await ref.read(documentTypesProvider.future);
    } on Object catch (e) {
      if (mounted) showErrorSnack(context, e);
      return;
    }
    if (!mounted) return;
    final byCode = {
      for (final t in types)
        if (t.editable && creatable.contains(t.code)) t.code: t,
    };
    final first = [for (final a in _actions) ?byCode[a.documentType]];
    final rest = [
      for (final i in _section.items)
        if (i.kind == MenuItemKind.document)
          if (byCode[i.code] case final t? when !first.contains(t)) t,
    ];
    final picked = await showAppDialog<DocumentTypeMeta>(
      context,
      builder: (context) => CreateTypeDialog(
        groups: [
          if (first.isNotEmpty) (label: 'Створити', types: first),
          if (rest.isNotEmpty)
            (
              label: first.isEmpty ? _section.label : 'Інші документи розділу',
              types: rest,
            ),
        ],
      ),
    );
    if (picked != null && mounted) {
      unawaited(_go(AppRoutes.newDocument(picked.code)));
    }
  }

  // --- the keyboard ------------------------------------------------------------

  /// Page keys: 1…5 run the «Створити» cards; any other digit or a letter
  /// starts the section search with it, so no typed character is lost. This
  /// applies outside a text field, a menu and a dialog (they hold the keyboard
  /// themselves).
  KeyEventResult _onKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    if (_searchFocus.hasFocus) {
      if (event.logicalKey == LogicalKeyboardKey.escape) {
        if (_search.text.isNotEmpty) {
          _clearSearch();
        } else {
          _pageFocus.requestFocus();
        }
        return KeyEventResult.handled;
      }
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
    if (ch == null || ch.runes.length != 1 || ch.trim().isEmpty) {
      return KeyEventResult.ignored;
    }
    final code = ch.runes.single;
    // Printable only: Esc, Enter and Tab carry control characters on some
    // platforms.
    if (code < 0x20 || code == 0x7f || (code >= 0x80 && code <= 0x9f)) {
      return KeyEventResult.ignored;
    }
    final digit = int.tryParse(ch);
    final actions = _actions;
    if (event is KeyDownEvent &&
        digit != null &&
        digit >= 1 &&
        digit <= workspaceActionKeys &&
        digit <= actions.length) {
      _runAction(actions[digit - 1]);
      return KeyEventResult.handled;
    }
    TypedIntoField.begin(_searchFocus, typed: ch, atEnd: true);
    _searchFocus.requestFocus();
    return KeyEventResult.handled;
  }

  // --- the search --------------------------------------------------------------

  void _onQuery(String text) {
    setState(() {});
    _debounce?.cancel();
    _debounce = Timer(DsDuration.searchDebounce, () {
      if (mounted) setState(() => _query = _search.text);
    });
  }

  void _clearSearch() {
    _debounce?.cancel();
    _search.clear();
    setState(() => _query = '');
  }

  FocusNode _resultFocus(int i) {
    while (_results.length <= i) {
      _results.add(FocusNode(debugLabel: 'section-search/${_results.length}'));
    }
    return _results[i];
  }

  void _openHit(SectionHit hit) {
    switch (hit) {
      case ActionHit(:final action):
        _runAction(action);
      case SignalHit(:final signal):
        final key = _signalsKey;
        final value = key == null
            ? null
            : ref.read(sectionSignalsProvider(key)).value?.values[signal.code];
        if (value != null && value.target != null) {
          _openSignal(value);
        } else {
          _clearSearch();
          _attentionKey.currentState?.focus();
        }
      case ItemHit(:final item):
        _openItem(item);
    }
  }

  /// Enter in the search: the first result.
  void _submitSearch(String text) {
    final hits = sectionHits(_section, _actions, _signals, text);
    if (hits.isNotEmpty) {
      _openHit(hits.first);
      return;
    }
    final docs = _docSearch(text);
    final found = docs == null
        ? null
        : ref.read(sectionDocSearchProvider(docs)).value;
    if (found != null && found.isNotEmpty) {
      unawaited(_go(AppRoutes.document(found.first.id)));
    }
  }

  SectionDocSearch? _docSearch(String text) {
    final org = ref.read(activeOrgIdProvider);
    final types = _documentTypes;
    if (org == null || types.isEmpty || text.trim().isEmpty) return null;
    return (org: org, types: types.join(','), query: text.trim());
  }

  // --- moving between the blocks -------------------------------------------------

  /// An arrow past the edge of a block: the next block down or up.
  void _leave(String from, {required bool up}) {
    final order = ['actions', 'signals', 'recent'];
    final at = order.indexOf(from);
    for (var i = up ? at - 1 : at + 1; i >= 0 && i < order.length;) {
      final done = switch (order[i]) {
        'actions' => _actionsKey.currentState?.focus() ?? false,
        'signals' => _attentionKey.currentState?.focus() ?? false,
        _ => _focusRecent(),
      };
      if (done) return;
      i += up ? -1 : 1;
    }
    if (up) _searchFocus.requestFocus();
  }

  bool _focusRecent() {
    if (_recentFocus.context == null) return false;
    _recentFocus.requestFocus();
    return true;
  }

  // --- the page ------------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    ref.listen(workspaceChangesProvider, (_, _) => _scheduleRefresh());
    final section = _section;
    final org = ref.watch(activeOrgIdProvider);
    final period = ref.watch(workingPeriodProvider);
    final favourites = ref.watch(reportPrefsProvider).favourites;
    final signals = _signals;
    final key = org == null || signals.isEmpty
        ? null
        : workspaceKey(org: org, section: section, period: period.toString());
    final signalValue = key == null
        ? null
        : ref.watch(sectionSignalsProvider(key));
    final searching = _search.text.trim().isNotEmpty;
    final window = MediaQuery.sizeOf(context);
    final phone = CompactWindow.isCompact(window);
    final summary = section.workspace?.summary;

    SectionIndex index({
      int columns = 1,
      VoidCallback? beforeLeaving,
      SectionInfo? annex,
    }) => SectionIndex(
      key: annex == null ? _indexKey : _annexIndexKey,
      section: annex ?? section,
      title: _indexTitle(annex: annex),
      titleIcon: annex == null ? null : sectionIcon(annex),
      whole: section.annex != null,
      favourites: favourites,
      onOpen: (item) {
        beforeLeaving?.call();
        _openItem(item);
      },
      onCreate: (item) {
        beforeLeaving?.call();
        unawaited(_go(AppRoutes.newDocument(item.code)));
      },
      onStar: ref.read(reportPrefsProvider.notifier).toggleFavourite,
      columns: columns,
    );

    void help() => context.go(
      AppRoutes.help(section.help ?? section.code, section: section.code),
    );

    final page = PageFrame(
      title: section.label,
      // The blocks come in themselves ([_part]).
      enters: false,
      // The area's line under the name (one title bar, no separate band); a
      // phone keeps the title on one line and puts this line under «ⓘ».
      subtitle: !section.visible
          ? section.hiddenReason
          : phone
          ? null
          : summary,
      copySubtitle: false,
      mark: phone ? null : _SectionMark(section),
      actions: [
        if (phone && summary != null)
          ToolbarIconButton(
            key: const Key('ws-about-button'),
            icon: DsIcons.info,
            tooltip: summary,
            touchTarget: true,
            onPressed: () => unawaited(_about(summary)),
          ),
        // The section search in the title bar, first in Tab order.
        if (!phone)
          TabOrder.part(
            _tabHeader,
            SizedBox(
              width: DsWorkspace.searchWidth,
              child: _header(context, searching),
            ),
          ),
        if (!phone)
          TabOrder.part(
            _tabTitleBar,
            ToolbarIconButton(
              key: const Key('ws-refresh'),
              icon: DsIcons.refresh,
              tooltip: AppCommands.withKey(
                context,
                'Оновити показники й нещодавні',
                AppCommands.refresh,
              ),
              onPressed: _refreshAll,
            ),
          ),
        TabOrder.part(
          _tabTitleBar + 1,
          ToolbarIconButton(
            key: const Key('section-help'),
            icon: DsIcons.help,
            tooltip: 'Можливості розділу',
            touchTarget: phone,
            onPressed: help,
          ),
        ),
      ],
      child: LayoutBuilder(
        builder: (context, box) {
          if (phone) {
            return _phoneBody(
              context,
              org: org,
              signals: signals,
              signalValue: signalValue,
              searching: searching,
              favourites: favourites,
              window: window,
            );
          }
          final width = box.maxWidth;
          final wide = width >= DsWorkspace.recentFillFrom;
          final top = _parts(_tabTop, _topBlocks(context, org));
          final lower = _parts(
            _tabAttention,
            _lowerBlocks(signals, signalValue),
          );
          // Beside the blocks «Нещодавні» take the rest of the window; on a
          // narrow one they are as high as their rows.
          final block = org == null || !section.visible
              ? null
              : _recent(org, fill: wide);
          final recent = block == null ? null : _part(_tabRecent, block);
          final footer = _legend(context);
          // A section without journals («Довідники», «Адміністрування») has
          // nothing to fill the page under the blocks, so the index takes the
          // full width under them, in as many columns as that width allows.
          if (recent == null) {
            // Two sections on one page: every group is a tile of its own.
            final tiles = section.annex != null;
            final room = width - 2 * DsPage.gutter;
            final columns = tiles
                ? DsWorkspace.indexTileColumns(room)
                : DsWorkspace.indexColumns(room - 2 * DsWorkspace.indexPadding);
            Widget framed(Widget index) =>
                tiles ? DsEnter(child: index) : _indexCard(index);
            return RefreshIndicator(
              onRefresh: _pullRefresh,
              child: _MainColumn(
                blocks: [...top, ...lower],
                footer: footer,
                below: TabOrder.part(
                  _tabIndex,
                  framed(index(columns: columns)),
                ),
                annex: switch (section.annex) {
                  final annex? => _annex(
                    annex,
                    framed(index(columns: columns, annex: annex)),
                  ),
                  null => null,
                },
              ),
            );
          }
          // With journals the index is one button under the title, so the page
          // keeps its width for the blocks.
          return SectionBar(
            key: _barKey,
            section: section,
            favourites: favourites,
            onOpen: _openItem,
            order: _tabBar,
            onShown: () => _indexKey.currentState?.focus(),
            index: (context, inner) => index(
              columns: DsWorkspace.indexColumns(inner),
              beforeLeaving: () => _barKey.currentState?.close(navigates: true),
            ),
            child: wide
                ? _MainColumn(
                    blocks: [...top, ...lower],
                    recent: recent,
                    footer: footer,
                  )
                // A tablet held upright: a finger pulls the page to refresh it.
                : RefreshIndicator(
                    onRefresh: _pullRefresh,
                    child: _MainColumn(
                      blocks: [...top, ...lower],
                      recent: recent,
                      footer: footer,
                      fill: false,
                    ),
                  ),
          );
        },
      ),
    );
    return DsFindScope(
      search: _searchFocus,
      controller: _search,
      child: CallbackShortcuts(
        bindings: {
          AppCommands.create: () => unawaited(_createMenu()),
          AppCommands.refresh: _refreshAll,
        },
        child: Focus(
          focusNode: _pageFocus,
          autofocus: true,
          onKeyEvent: _onKey,
          // Tab follows page order (the title bar search, «Створити», «Потребує
          // уваги», «Нещодавні», the index, then the title bar buttons), not
          // the geometry or the order in which the blocks joined the tree.
          child: TabOrder.group(page),
        ),
      ),
    );
  }

  /// The page of a phone: one column — the search, «Потребує уваги» as rows,
  /// «Нещодавні» as cards, the index folded into its groups — that a finger
  /// pulls down to refresh, and the floating button «Створити» in the corner
  /// with room left for it under the last block. The button is a circle in a
  /// window as low as a phone held landscape, and goes away while the search
  /// has the keyboard.
  Widget _phoneBody(
    BuildContext context, {
    required String? org,
    required List<SignalInfo> signals,
    required AsyncValue<SectionSignals>? signalValue,
    required bool searching,
    required List<String> favourites,
    required Size window,
  }) {
    final section = _section;
    final recent = org == null || !section.visible ? null : _recent(org);
    final footer = _legend(context);
    SectionIndex index({SectionInfo? annex}) => SectionIndex(
      key: annex == null ? _indexKey : _annexIndexKey,
      section: annex ?? section,
      title: _indexTitle(annex: annex),
      titleIcon: annex == null ? null : sectionIcon(annex),
      favourites: favourites,
      onOpen: _openItem,
      onCreate: (item) => unawaited(_go(AppRoutes.newDocument(item.code))),
      onStar: ref.read(reportPrefsProvider.notifier).toggleFavourite,
      accordion: true,
      // A section without journals is its index; with a second one on the page,
      // the rows of the groups are its contents.
      unfolded: recent == null && section.annex == null,
    );
    final page = SingleChildScrollView(
      physics: const AlwaysScrollableScrollPhysics(),
      padding: EdgeInsets.fromLTRB(
        DsPage.gutter,
        DsPage.gutter,
        DsPage.gutter,
        DsPage.gutter,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TabOrder.part(_tabHeader, _header(context, searching, compact: true)),
          if (org == null) ...[
            const SizedBox(height: DsWorkspace.blockGap),
            _part(_tabTop, _noOrganization(context)),
          ] else if (_ownActions.isNotEmpty || _canCreate) ...[
            // «Створити» sits directly under the search, visible immediately: a
            // two-column grid of finger-height buttons, where «Ще» opens the
            // sheet with every action and type (neither a row to scroll nor a
            // floating button over the content).
            const SizedBox(height: DsWorkspace.blockGap),
            _part(
              _tabTop,
              WorkspaceActions(
                key: _actionsKey,
                actions: _ownActions,
                onRun: _runAction,
                grid: true,
                onMore: _canCreate ? () => unawaited(_openCreateSheet()) : null,
                onLeave: ({required bool up}) => _leave('actions', up: up),
              ),
            ),
          ],
          for (final b in _parts(
            _tabAttention,
            _lowerBlocks(signals, signalValue),
          )) ...[const SizedBox(height: DsWorkspace.blockGap), b],
          if (recent != null) ...[
            const SizedBox(height: DsWorkspace.blockGap),
            // The cards have their natural height and no separate scrolling, so
            // a finger on them scrolls the page (RecentBlock).
            _part(_tabRecent, recent),
          ],
          if (footer is! SizedBox) ...[
            const SizedBox(height: DsSpace.md),
            footer,
          ],
          const SizedBox(height: DsWorkspace.blockGap),
          _part(_tabIndex, index()),
          if (section.annex case final annex?) ...[
            const SizedBox(height: DsWorkspace.blockGap),
            _annex(annex, index(annex: annex), grid: true),
          ],
        ],
      ),
    );
    // The parts are in the order of Tab of the whole page ([TabOrder.group]
    // around the frame).
    return RefreshIndicator(onRefresh: _pullRefresh, child: page);
  }

  /// The title of the index: the page of two sections names the first one
  /// itself, and the second by the block of its actions if it has any.
  String? _indexTitle({SectionInfo? annex}) {
    if (_section.annex == null) return 'Усе в розділі';
    return annex == null || _annexActions.isNotEmpty ? null : annex.label;
  }

  /// The block of the section [annex]: its name over the buttons of its daily
  /// lists, then its [index].
  Widget _annex(SectionInfo annex, Widget index, {bool grid = false}) {
    final actions = _annexActions;
    return Column(
      key: _annexKey,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (actions.isNotEmpty) ...[
          _part(
            _tabAnnex,
            WorkspaceActions(
              key: _actionsKey,
              title: annex.label,
              titleIcon: sectionIcon(annex),
              actions: actions,
              onRun: _runAction,
              grid: grid,
              onLeave: ({required bool up}) =>
                  (up ? _indexKey : _annexIndexKey).currentState?.focus(),
            ),
          ),
          SizedBox(height: grid ? DsSpace.md : DsWorkspace.blockGap),
        ],
        TabOrder.part(_tabAnnex + 1, index),
      ],
    );
  }

  /// The blocks' positions in Tab order ([TabOrder]): search, the row «Усе в
  /// розділі», «Створити», «Потребує уваги», «Нещодавні», and the index where
  /// it stands under them.
  static const double _tabHeader = 0;
  static const double _tabBar = 5;
  static const double _tabTop = 10;
  static const double _tabAttention = 20;
  static const double _tabRecent = 30;
  static const double _tabIndex = 40;
  static const double _tabAnnex = 41;
  static const double _tabTitleBar = 50;

  /// [blocks] at their places from [from] on, in their order.
  static List<Widget> _parts(double from, List<Widget> blocks) => [
    for (final (i, b) in blocks.indexed) _part(from + i, b),
  ];

  /// [block] at its place [order] in Tab order; it comes in with the page, the
  /// blocks one after another in the same order ([DsEnter]).
  static Widget _part(double order, Widget block) =>
      TabOrder.part(order, DsEnter(child: block));

  /// The search field of the section: in the title bar of a wider window,
  /// over the whole width of a phone ([compact]), its results under it.
  Widget _header(
    BuildContext context,
    bool searching, {
    bool compact = false,
  }) => SectionSearchField(
    sectionLabel: _section.label,
    controller: _search,
    focusNode: _searchFocus,
    onChanged: _onQuery,
    onSubmitted: _submitSearch,
    onClear: _clearSearch,
    // Always the same node: a field whose `list` comes and goes is rebuilt and
    // loses the letters typed into it (the first letter starts the results).
    results: _resultFocus(0),
    panel: searching ? _searchResults(_signals, compact: compact) : null,
    compact: compact,
  );

  /// The index «Усе в розділі» in its card.
  static Widget _indexCard(Widget index) => DsEnter(
    child: Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(DsWorkspace.indexPadding),
        child: index,
      ),
    ),
  );

  /// The blocks over the whole width: «Створити» (or what to do without
  /// an organization).
  List<Widget> _topBlocks(BuildContext context, String? org) {
    if (org == null) return [_noOrganization(context)];
    final actions = _ownActions;
    return [
      if (actions.isNotEmpty)
        WorkspaceActions(
          key: _actionsKey,
          actions: actions,
          onRun: _runAction,
          onLeave: ({required bool up}) => _leave('actions', up: up),
        ),
    ];
  }

  /// The blocks beside the index: «Потребує уваги».
  List<Widget> _lowerBlocks(
    List<SignalInfo> signals,
    AsyncValue<SectionSignals>? signalValue,
  ) => [
    if (signalValue != null)
      AttentionBlock(
        key: _attentionKey,
        signals: signals,
        value: signalValue,
        onOpen: _openSignal,
        onExplain: (s) => unawaited(_explain(s)),
        onRetry: (code) {
          if (_signalsKey case final key?) {
            unawaited(
              ref.read(sectionSignalsProvider(key).notifier).retry(code),
            );
          }
        },
        onRetryAll: _refreshAll,
        refreshing: signalValue.isRefreshing && signalValue.hasValue,
        onLeave: ({required bool up}) => _leave('signals', up: up),
      ),
  ];

  Widget _noOrganization(BuildContext context) {
    final sections = ref.watch(sectionsProvider).value ?? const [];
    // The new-organization wizard, if the user may run it: its menu item, found
    // by the screen it opens.
    final wizard = sections
        .expand((s) => s.items)
        .where(
          (i) => i.kind == MenuItemKind.processor && i.route == AppRoutes.setup,
        )
        .firstOrNull;
    return EmptyState(
      key: const Key('ws-no-org'),
      icon: DsIcons.company,
      message: wizard != null
          ? 'Спершу створіть організацію'
          : 'Спершу створіть організацію. Організацію створює адміністратор '
                'бази.',
      action: wizard != null
          ? FilledButton(
              key: const Key('ws-setup'),
              onPressed: () => context.go(AppRoutes.setup),
              child: Text(wizard.label),
            )
          : null,
    );
  }

  /// «Нещодавні»; `null` if the section has no journal the user may view.
  Widget? _recent(String org, {bool fill = true}) {
    final types = _documentTypes;
    if (types.isEmpty) return null;
    return RecentBlock(
      org: org,
      fill: fill,
      types: types,
      hasActions: _actions.isNotEmpty,
      focusNode: _recentFocus,
      onAll: _openAll,
    );
  }

  Widget _searchResults(List<SignalInfo> signals, {bool compact = false}) {
    final text = _search.text;
    final hits = sectionHits(_section, _actions, signals, text);
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, e) {
        if (e is KeyDownEvent && e.logicalKey == LogicalKeyboardKey.escape) {
          _searchFocus.requestFocus();
          return KeyEventResult.handled;
        }
        return KeyEventResult.ignored;
      },
      child: _resultsOf(hits, compact: compact),
    );
  }

  Widget _resultsOf(List<SectionHit> hits, {bool compact = false}) {
    final docs = _docSearch(_query);
    return SectionSearchResults(
      hits: hits,
      documents: _documentTypes.isEmpty
          ? null
          : docs == null
          ? const AsyncLoading()
          : ref.watch(sectionDocSearchProvider(docs)),
      focusOf: _resultFocus,
      onHit: _openHit,
      onDocument: (d) => unawaited(_go(AppRoutes.document(d.id))),
      onAllDocuments: _openAll,
      compact: compact,
    );
  }

  Widget _legend(BuildContext context) {
    final verb = workspaceActionsVerb(_actions).toLowerCase();
    final text = AppCommands.byInput(
      context,
      keys: [
        if (_actions.isNotEmpty)
          _actions.length == 1
              ? '1 — $verb'
              : '1–${_actions.length.clamp(1, workspaceActionKeys)} — $verb',
        // A user who may create nothing here (Ins says why) is not offered it.
        if (_section.items.any(
          (i) => i.kind == MenuItemKind.document && i.create,
        ))
          '${AppCommands.createKey} — створити документ',
        'Tab — між блоками',
        'набір тексту — пошук у розділі',
        'Enter — відкрити',
      ].join(' · '),
      touch: '',
    );
    if (text.isEmpty) return const SizedBox.shrink();
    return Text(
      text,
      key: const Key('ws-legend'),
      style: DsText.captionMuted(context),
    );
  }
}

/// The workplace's main column: the blocks, «Нещодавні» filling the remaining
/// height (at least [DsWorkspace.recentMinHeight]: in a lower window the column
/// scrolls) or, without [fill], as high as their rows, and the key legend;
/// without «Нещодавні», the index below.
class _MainColumn extends StatelessWidget {
  const _MainColumn({
    required this.blocks,
    this.recent,
    this.footer,
    this.below,
    this.annex,
    this.fill = true,
  });

  final List<Widget> blocks;
  final Widget? recent;
  final Widget? footer;

  /// The index under the blocks of a section without «Нещодавні».
  final Widget? below;

  /// The block of another section under [below] ([SectionInfo.annex]).
  final Widget? annex;

  /// Whether «Нещодавні» take the rest of the window.
  final bool fill;

  @override
  Widget build(BuildContext context) {
    final recent = this.recent;
    final footer = this.footer;
    final below = this.below;
    final annex = this.annex;
    const sides = EdgeInsets.symmetric(horizontal: DsPage.gutter);
    return CustomScrollView(
      // A finger pulls the page down to refresh it even when it fits.
      physics: below == null && fill
          ? null
          : const AlwaysScrollableScrollPhysics(),
      slivers: [
        SliverPadding(
          padding: sides,
          sliver: SliverList.list(
            children: [
              for (final (i, b) in blocks.indexed) ...[
                SizedBox(height: i == 0 ? DsSpace.xs : DsWorkspace.blockGap),
                b,
              ],
              SizedBox(
                height: blocks.isEmpty ? DsSpace.xs : DsWorkspace.blockGap,
              ),
            ],
          ),
        ),
        if (recent != null && !fill)
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(
              DsPage.gutter,
              0,
              DsPage.gutter,
              DsPage.gutter,
            ),
            sliver: SliverToBoxAdapter(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  recent,
                  if (footer != null) ...[
                    const SizedBox(height: DsSpace.md),
                    footer,
                  ],
                ],
              ),
            ),
          )
        else if (recent != null)
          SliverLayoutBuilder(
            builder: (context, constraints) {
              // The height is the rest of the window below the blocks, but at
              // least the minimum, so it is stable (it uses the extent
              // preceding it, not the paint extent, which changes as the column
              // scrolls).
              final rest =
                  constraints.viewportMainAxisExtent -
                  constraints.precedingScrollExtent -
                  DsPage.gutter;
              final height = rest < DsWorkspace.recentMinHeight
                  ? DsWorkspace.recentMinHeight
                  : rest;
              return SliverPadding(
                padding: const EdgeInsets.fromLTRB(
                  DsPage.gutter,
                  0,
                  DsPage.gutter,
                  DsPage.gutter,
                ),
                sliver: SliverToBoxAdapter(
                  child: SizedBox(
                    height: height,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        // As high as its rows: the legend right under a
                        // short table, not at the bottom of the window.
                        Flexible(child: recent),
                        if (footer != null) ...[
                          const SizedBox(height: DsSpace.md),
                          footer,
                        ],
                      ],
                    ),
                  ),
                ),
              );
            },
          )
        else
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(
              DsPage.gutter,
              0,
              DsPage.gutter,
              DsPage.gutter,
            ),
            sliver: SliverToBoxAdapter(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  ?below,
                  if (annex != null) ...[
                    const SizedBox(height: DsWorkspace.blockGap),
                    annex,
                  ],
                  if (footer != null) ...[
                    if (below != null) const SizedBox(height: DsSpace.md),
                    footer,
                  ],
                ],
              ),
            ),
          ),
      ],
    );
  }
}

/// The section icon before its name in the title bar, the same as in the side
/// menu.
class _SectionMark extends StatelessWidget {
  const _SectionMark(this.section);

  final SectionInfo section;

  @override
  Widget build(BuildContext context) => IconMark(
    key: const Key('ws-section-mark'),
    sectionIcon(section),
    size: DsWorkspace.sectionBadge,
  );
}
