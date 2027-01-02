import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/client_update.dart';
import '../../core/diagnostics/ui_events.dart';
import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/sections.dart';
import '../../core/models/target.dart';
import '../../core/modules/active_modules.dart';
import '../../core/providers.dart';
import '../../core/session.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/actions/page_back_keys/page_back_keys.dart';
import '../../core/ui/actions/push_page.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/page_frame/compact_window.dart';
import '../../core/ui_prefs.dart';
import '../../features/bases/base_session.dart';
import '../../features/bases/bases_api.dart';
import '../../features/help/help_link.dart';
import '../../features/help/help_source.dart';
import '../../features/sections/menu_layout.dart';
import '../../features/sections/section_page/create_sheet/create_sheet.dart';
import '../../features/sections/sections_provider.dart';
import 'client_update_banner/client_update_banner.dart';
import 'demo_fill_banner/demo_fill_banner.dart';
import 'phone_bar/phone_bar.dart';
import 'phone_create.dart';
import 'section_tiles/section_tiles.dart';
import 'side_navigation/side_navigation.dart';
import 'command_palette/command_palette.dart';
import 'no_roles_banner/no_roles_banner.dart';
import '../app_search.dart';
import '../routes.dart';
import 'alt_hold.dart';
import 'shell_dock_area/shell_dock_area.dart';
import 'shell_drawer/shell_drawer.dart';
import 'shell_keys.dart';
import 'shell_slots.dart';
import 'top_bar/top_bar.dart';

export 'side_navigation/side_navigation.dart' show SideNavigation;

/// The application frame: the business sections of `meta.sections` on the left
/// and the global shortcuts: Ctrl+K for the command palette, Alt+1…9 for the
/// first nine visible sections, F1 for «Можливості програми» about the current
/// place. Databases are chosen on the login screen: the database button offers
/// «Вийти й обрати іншу базу».
///
/// The menu lies on paper and the page beside it is a sheet of the colour of its
/// section, with the [TopBar] at its head; everything of the page lies on that
/// colour ([DsPageGround]). The menu shows the names of the sections from
/// [SideNavigation.wideFrom], unless the user has folded it to the pictures; in
/// a narrower window it is folded, and «Розгорнути меню» slides the whole of it
/// out over the page.
///
/// A phone ([CompactWindow]) held upright has a bar under the page ([PhoneBar]);
/// its «Розділи» opens the sections as a page of tiles ([SectionTiles]). Held
/// sideways it has «☰» in the top bar, which slides the same [SideNavigation] out
/// over the page. Both are in the [ShellDrawer]: choosing a section closes it, as
/// do Esc, the scrim, a swipe and the system «назад». The shortcuts still work.
///
/// The side menu changes its width smoothly between the pictures and the
/// names ([DsDuration.navResize]).
///
/// The side menu shows no keys: each entry's key is in its tooltip («Продаж ·
/// Alt+2»), and while Alt alone is held ([AltHold]) the Alt+1…9 digits appear
/// beside the entries.
///
/// The banners over the page appear and disappear smoothly ([DsAppear]:
/// «Оновити програму», no roles, the demo data).
///
/// The modules add docks at the right edge ([ShellDockArea], slot `shell.dock`),
/// top bar actions (`shell.topBarAction`) and what floats over the page
/// (`shell.corner`, shell_slots.dart); their keys are bound here. Without such an addition the shell is exactly as it would be
/// without the slots.
class AppShell extends ConsumerStatefulWidget {
  const AppShell({
    super.key,
    required this.location,
    required this.child,
    this.uri,
  });

  final String location;

  /// Full location with the query (`/documents?type=…`).
  final Uri? uri;
  final Widget child;

  @override
  ConsumerState<AppShell> createState() => _AppShellState();
}

class _AppShellState extends ConsumerState<AppShell> {
  /// The paper around the sheet of the page; the menu is right at it, so the tab
  /// of the open section runs into the sheet.
  static const _sheetMargin = EdgeInsets.fromLTRB(
    0,
    DsSpace.lg,
    DsSpace.lg,
    DsSpace.lg,
  );

  /// The same in a low window, where the rows of the page need the room.
  static const _sheetMarginLow = EdgeInsets.fromLTRB(
    0,
    DsSpace.xs,
    DsSpace.lg,
    DsSpace.xs,
  );

  bool _paletteOpen = false;

  /// The «☰» drawer with the side menu on a phone.
  final _drawer = GlobalKey<ShellDrawerState>();

  /// The roles changed since the menu last arrived (an `access` row of
  /// `changes.since`), so a section that disappeared from the menu is one the
  /// user lost access to, not one the organization does not use.
  bool _accessChanged = false;

  /// Whether Alt alone is held: shows the Alt+1…9 digits beside the entries of
  /// the side menu.
  final _altHold = AltHold();

  Uri get _uri => widget.uri ?? Uri.parse(widget.location);

  @override
  void initState() {
    super.initState();
    ref.listenManual(serverPrefsProvider, (_, next) {
      final prefs = next.value;
      if (prefs != null) _applyPrefs(prefs);
    });
    // If the preferences have already been read (the shell is rebuilt after a
    // login), apply them after this frame, because a provider must not change
    // while the tree is building.
    final ready = ref.read(serverPrefsProvider).value;
    if (ready != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _applyPrefs(ready);
      });
    }
    // Record the server build that this page was loaded from.
    unawaited(ref.read(clientUpdateProvider.notifier).check());
  }

  @override
  void didUpdateWidget(AppShell oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.location == widget.location && oldWidget.uri == widget.uri) {
      return;
    }
    // The slid-out menu of a wide window leads elsewhere from its head and foot
    // too (the database, the user's menu): the page that opened is not left
    // under it.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final drawer = _drawer.currentState;
      if (mounted && (drawer?.isOpen ?? false)) drawer!.close(navigates: true);
    });
  }

  @override
  void dispose() {
    _altHold.dispose();
    super.dispose();
  }

  Future<void> _openPalette({String typed = ''}) async {
    if (_paletteOpen) return;
    _paletteOpen = true;
    // UI event: which shell command ran and what triggered it
    UiEvents.instance.command('shell:palette');
    // From the drawer of a phone: the palette instead of it.
    _drawer.currentState?.close();
    try {
      final command = await showCommandPalette(
        context,
        section: _selectedCode,
        typed: typed,
      );
      if (command != null && mounted) {
        UiEvents.instance.command('shell:palette-go');
        // What a section has opens over its page, as its buttons do, so «←»
        // returns there; from any other page the search goes to the place.
        if (command.over && _uri.pathSegments.firstOrNull == 'section') {
          unawaited(pushPage<void>(context, command.location));
        } else {
          context.go(command.location);
        }
      }
    } finally {
      _paletteOpen = false;
    }
  }

  void _goSection(SectionInfo s) {
    // A phone's drawer closes when a section is chosen, in the drawer or by a
    // key. The section page replaces the drawer's browser history entry
    // (`Router.neglect`: the address replaces it), so one «Назад» from it goes
    // to the page under the drawer rather than to the same page again. For the
    // section of the current page, the drawer just closes and takes its entry
    // back, and no address is written over it.
    UiEvents.instance.command('shell:section');
    final target = s.code == 'main'
        ? AppRoutes.dashboard
        : AppRoutes.section(s.code);
    final drawer = _drawer.currentState;
    ref.read(lastSectionProvider.notifier).set(s.code);
    if (!(drawer?.isOpen ?? false)) {
      context.go(target);
      return;
    }
    final here = GoRouter.maybeOf(context)?.routerDelegate.currentConfiguration;
    final same = here?.uri.toString() == target;
    drawer!.close(navigates: !same);
    if (!same) Router.neglect(context, () => context.go(target));
  }

  /// Whether the page of sections covers the page of a phone.
  bool get _sectionsOpen => _drawer.currentState?.isOpen ?? false;

  /// An entry of the phone bar: [location] under the sections, when they are open.
  void _goPhone(String location) {
    final same = _uri.toString() == location;
    _drawer.currentState?.close(navigates: !same);
    if (same) return;
    UiEvents.instance.command('shell:phone-bar');
    Router.neglect(context, () => context.go(location));
  }

  /// «+» of the phone bar: the documents of the open section, those of every day
  /// elsewhere.
  Future<void> _createOnPhone(List<WorkspaceAction> actions) async {
    _drawer.currentState?.close();
    final choice = await showAppDialog<CreateSheetChoice>(
      context,
      builder: (_) => CreateSheet(actions: actions, allTypes: false),
    );
    if (!mounted) return;
    if (choice case CreateSheetAction(
      action: WorkspaceAction(target: NewDocumentTarget(:final type)),
    )) {
      await pushPage<void>(context, AppRoutes.newDocument(type));
    }
  }

  /// Section highlighted by the last build.
  String? _highlighted;

  String? get _selectedCode => _highlighted ?? ref.read(lastSectionProvider);

  /// The section of the open document form (its address has only the id):
  /// the section the user came from when it places the document type, else
  /// the first visible section that does.
  static String? _sectionOfTopic(
    HelpTopic? topic,
    List<SectionInfo> sections, {
    String? from,
  }) {
    if (topic is! DocumentHelpTopic) return null;
    return sectionOfDocumentType(topic.type, sections, from: from);
  }

  /// The section to highlight on the current page. A page that the user returns
  /// to keeps its section; a new page is placed by the section that the user
  /// came from ([sectionOfLocation]); a page that does not imply one («Усі
  /// документи») keeps that section.
  String _sectionToHighlight(List<SectionInfo> sections, HelpTopic? topic) {
    final last = ref.read(lastSectionProvider);
    final entry = ref
        .read(sectionTrailProvider)
        .visit(_uri.toString(), current: last);
    final kept = entry.section;
    if (entry.returned && kept != null) return kept;
    final from = entry.from ?? last;
    final code =
        sectionOfLocation(_uri, sections, from: from) ??
        _sectionOfTopic(topic, sections, from: from) ??
        menuEntryOf(sections, from);
    entry.section = code;
    return code;
  }

  /// F1 / «?»: the help page of the current screen: the anchor of the document
  /// type for an open form or journal, the page of a special screen or report
  /// (declared by [HelpTopicScope]), otherwise the page of the current section.
  String helpLocation() {
    final sections = ref.read(navSectionsProvider);
    final code = _selectedCode;
    final section = sections.where((s) => s.code == code).firstOrNull;
    final index = ref.read(helpIndexProvider).value;
    final seg = _uri.pathSegments;
    HelpTopic? topic = ref.read(contextHelpProvider);
    if (seg.length == 3 && seg[0] == 'documents' && seg[1] == 'new') {
      topic = DocumentHelpTopic(seg[2]);
    } else if (seg.length == 1 && seg[0] == 'documents') {
      final type = _uri.queryParameters['type'];
      if (type != null) topic = DocumentHelpTopic(type);
    } else if (seg.length == 2 && seg[0] == 'reports') {
      final meta = ref
          .read(reportsMetaProvider)
          .value
          ?.where((r) => r.code == seg[1])
          .firstOrNull;
      topic = ReportHelpTopic(seg[1], module: meta?.module, label: meta?.label);
    } else if (seg.length >= 2 && seg[0] == 'catalogs') {
      final meta = ref
          .read(catalogTypesProvider)
          .value
          ?.where((c) => c.code == seg[1])
          .firstOrNull;
      topic = CatalogHelpTopic(
        seg[1],
        module: meta?.module,
        label: meta?.labelPlural.isNotEmpty ?? false
            ? meta!.labelPlural
            : meta?.label,
      );
    } else if (seg.firstOrNull == 'regforms') {
      // «Регламентована звітність» has its own page.
      topic = const PageHelpTopic('regforms');
    }
    if (topic != null) {
      return helpLocationFor(
        index,
        topic,
        section: section?.code,
        modules: ref.read(systemInfoProvider).value?.modules ?? const [],
      );
    }
    if (section == null) return AppRoutes.helpRoot;
    return AppRoutes.help(section.help ?? section.code, section: section.code);
  }

  /// F1 / «?» open the help over the current screen, like every «open over»:
  /// «←», Esc, Alt+← and the system «назад» in the help return to the journal,
  /// form or report where F1 was pressed (a form keeps what was typed, with no
  /// question about saving). F1 does nothing inside the help, so a second help
  /// never stacks on the first.
  void _openHelp() {
    if (_uri.pathSegments.firstOrNull == 'help') return;
    UiEvents.instance.command('shell:help');
    unawaited(pushPage<void>(context, helpLocation()));
  }

  Map<ShortcutActivator, VoidCallback> _shortcuts(
    List<SectionInfo> visible,
    ShellContributions modules,
  ) => {
    ShellKeys.palette: () => unawaited(_openPalette()),
    ShellKeys.paletteMeta: () => unawaited(_openPalette()),
    ShellKeys.help: _openHelp,
    for (var i = 0; i < visible.length && i < ShellKeys.sectionKeys; i++)
      ShellKeys.section(i): () => _goSection(visible[i]),
    // The keys of module docks and actions (shell_slots.dart): none of them may
    // be a key the program already uses, which is checked at startup.
    for (final dock in modules.docks)
      dock.activator: () {
        // On a phone a panel covers the window: the drawer closes and the panel
        // takes its place among the «назад» layers in the same frame. They keep
        // using the one browser history entry, so «назад» closes the panel and
        // the page is as it was.
        final drawer = _drawer.currentState;
        if (drawer?.isOpen ?? false) drawer!.close();
        _dockArea.currentState?.toggle(dock.id, byKey: true);
      },
    // The keys of the dock actions (such as a panel's voice question): the
    // panel opens and the action runs. When the focus is inside the panel, its
    // content gets the key first.
    for (final dock in modules.docks)
      for (final key in dock.keys)
        KeyByPlace(key.activator): () {
          final drawer = _drawer.currentState;
          if (drawer?.isOpen ?? false) drawer!.close();
          _dockArea.currentState?.runKey(dock.id, key);
        },
    for (final action in modules.actions)
      ?action.activator: () => action.onPressed?.call(
        ShellActionContext(
          context: context,
          ref: ref,
          toggleDock: (id) => _dockArea.currentState?.toggle(id),
        ),
      ),
  };

  /// The area with the docks of the modules (when a module adds one).
  final _dockArea = GlobalKey<ShellDockAreaState>();

  /// Applies the preferences stored in the database.
  void _applyPrefs(JsonMap prefs) {
    final r = JsonReader(prefs);
    final org = r.optString(UiPrefKeys.selectedOrg);
    if (org != null && org != ref.read(selectedOrganizationIdProvider)) {
      unawaited(ref.read(selectedOrganizationIdProvider.notifier).restore(org));
    }
    final period = Period.tryParse(r.optString(UiPrefKeys.workingPeriod));
    if (period != null && period != ref.read(workingPeriodProvider)) {
      unawaited(ref.read(workingPeriodProvider.notifier).restore(period));
    }
    ref.read(interfacePrefsProvider.notifier).restore(prefs);
    // Dividers, table sorts, panel tabs, journal filters.
    ref.read(layoutPrefsProvider.notifier).restore(prefs);
  }

  @override
  Widget build(BuildContext context) {
    // A new day re-reads the organizations, because a card shows the tax status
    // as of today.
    ref.watch(newDayProvider);
    // Keep cached data in sync with server pushes.
    ref.listen(changesProvider, (_, next) {
      final change = next.value;
      if (change == null) return;
      if (change.entity == '*') {
        // Drop every cache. If the database was reset or restored (another
        // generation), start from «Головне». If this window's cursor is merely
        // older than the cleanup of the feed (the poller's `action: RESET`,
        // after the window slept), the database is the same, so the accountant
        // stays where they are.
        reloadClientState(ref);
        if (change.action == 'RESET') return;
        ref.read(sectionTrailProvider).clear();
        // «Ця база» goes to Головна by itself after a restore or reset
        if (_uri.path != AppRoutes.baseAdmin) {
          context.go(AppRoutes.dashboard);
        }
        return;
      }
      if (change.isOrganization || change.isCatalog) {
        ref.invalidate(organizationsProvider);
      }
      // The menu and every list reload themselves (reloadOnChanges).
      if (change.isAccess) _accessChanged = true;
    });
    // Another `metaHash` (another build, other rights of this session): the
    // metadata is read again with `ifNoneMatch`.
    ref.listen(metaHashProvider, (_, next) => followMetaHash(ref, next.value));
    ref.listen(serverChangesProvider, (_, next) {
      // «Сервер міг змінитися»: a different build answers, or the server
      // answers again after being unreachable; it may have been restarted,
      // reset or updated in between. The metadata is reloaded only if its
      // `metaHash` changed.
      if (next.value == null) return;
      followMetaHash(ref, ref.read(changePollerProvider).metaHash);
      ref
        ..invalidate(organizationsProvider)
        ..invalidate(sectionsProvider)
        ..invalidate(menuAccessProvider)
        ..invalidate(serverPrefsProvider);
      // Repeats the requests that failed meanwhile.
      FailedRequests.instance.reload(
        ProviderScope.containerOf(context, listen: false),
      );
      // A new version of ledgerd serves a new client.
      unawaited(ref.read(clientUpdateProvider.notifier).check());
    });
    ref.listen(organizationsProvider, (_, next) {
      // No open database: the login screen shows the databases or «Перший
      // запуск».
      final first = _uri.pathSegments.firstOrNull;
      if (isNoBaseError(next.error) && first != 'help') {
        context.go(AppRoutes.login);
      }
    });
    ref.listen(sectionsProvider, (previous, next) {
      final sections = next.value;
      // The menu that placed the open page: the one before this response
      // (another organization, or «Показати всі розділи» turned off).
      final before = previous?.value;
      if (sections == null || before == null) return;
      final access = _accessChanged;
      _accessChanged = false;
      final code = sectionOfLocation(_uri, before);
      if (code == null || sections.any((s) => s.code == code)) return;
      final hidden = before.where((s) => s.code == code).firstOrNull;
      if (hidden != null && access) {
        // A role change removed the section («Зміна прав під час роботи»). Only
        // the section's own page is closed: an open form keeps what was typed
        // and shows «Немає доступу» itself, and a journal or a report shows it
        // when it reloads.
        showInfoSnack(
          context,
          'У вас більше немає доступу до розділу «${hidden.label}»',
        );
        if (_uri.pathSegments.firstOrNull == 'section') {
          context.go(AppRoutes.dashboard);
        }
      } else if (hidden != null) {
        // The organization does not use the section of the open page.
        context.go(AppRoutes.dashboard);
        showInfoSnack(
          context,
          'Розділ «${hidden.label}» не використовується вибраною організацією',
        );
      }
    });

    final sections = ref.watch(navSectionsProvider);
    final visible = ref.watch(visibleSectionsProvider);
    // No database is open yet («Перший запуск»), or the database has no
    // organization (before the wizard): the sections lead nowhere, so the panel
    // and Alt+1…9 are hidden.
    final orgs = ref.watch(organizationsProvider);
    final bare = isNoBaseError(orgs.error) || (orgs.value?.isEmpty ?? false);
    final topic = ref.watch(contextHelpProvider);
    final last = ref.watch(lastSectionProvider);
    final code = _sectionToHighlight(sections, topic);
    _highlighted = code;
    if (code != last) {
      // The section the user works in: «Усі документи» opened from here,
      // the next page and a reload (F5) keep it.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) ref.read(lastSectionProvider.notifier).set(code);
      });
    }
    // A phone: the side menu is the drawer of «☰».
    final compact = CompactWindow.of(context);
    final drawer = compact && !bare;
    // Held upright it has a bar under the page, unless the keyboard is there.
    final size = MediaQuery.sizeOf(context);
    final bar =
        drawer &&
        size.height >= DsBreakpoint.compactHeight &&
        MediaQuery.viewInsetsOf(context).bottom == 0;
    final collapsed = ref.watch(
      interfacePrefsProvider.select((p) => p.navCollapsed),
    );
    Widget nav({required bool wide, VoidCallback? onFold}) => SideNavigation(
      sections: sections,
      visible: visible,
      selected: code,
      onSelect: _goSection,
      wide: wide,
      onFold: onFold,
      keyTips: _altHold,
      // Without a menu (none came, none was saved): empty while it loads,
      // then the error with «Повторити».
      loadError: ref.watch(sectionsProvider).error,
      onRetry: () => ref.invalidate(sectionsProvider),
    );
    final open = sections.where((s) => s.code == code).firstOrNull;
    final kind = open == null ? DsSectionKind.desk : sectionKind(open);
    final modules = ShellContributions.of(ref.watch(activeModulesProvider));
    final creates = bar
        ? phoneCreateActions(open, visible)
        : const <WorkspaceAction>[];
    // The window is measured inside the area of the docks: a dock beside the page
    // leaves the shell less room.
    final body = Builder(
      builder: (context) {
        final beside = !bare && !compact;
        final roomy =
            beside &&
            MediaQuery.sizeOf(context).width >= SideNavigation.wideFrom;
        final wide = roomy && !collapsed;
        void fold(bool value) => unawaited(
          ref.read(interfacePrefsProvider.notifier).setNavCollapsed(value),
        );
        final page = Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const ClientUpdateBanner(),
            const NoRolesBanner(),
            const DemoFillBanner(),
            // The modules' banners (`shell.banner`), with what each says now.
            for (final b in modules.banners)
              KeyedSubtree(
                key: ValueKey('shell-banner-${b.id}'),
                child: Builder(builder: b.build),
              ),
            TopBar(
              onOpenPalette: () => unawaited(_openPalette()),
              onHelp: _openHelp,
              onOpenMenu: drawer && !bar
                  ? () => _drawer.currentState?.open()
                  : null,
              searches: !bar,
            ),
            Expanded(
              key: const ValueKey('shell-page'),
              child: Stack(
                fit: StackFit.expand,
                children: [
                  AppSearch(
                    onOpen: (typed) => unawaited(_openPalette(typed: typed)),
                    child: widget.child,
                  ),
                  // What the modules keep over the page (`shell.corner`).
                  if (!bare)
                    for (final c in modules.corners.where(
                      (c) => beside || c.onPhone,
                    ))
                      Positioned.fill(
                        key: ValueKey('shell-corner-${c.id}'),
                        child: FocusTraversalGroup(
                          child: Builder(builder: c.build),
                        ),
                      ),
                ],
              ),
            ),
          ],
        );
        final sheet = DsPageGround(
          section: kind,
          // A surface, not a coloured box: the entries of a page draw their hover
          // and focus on it.
          child: Builder(
            builder: (context) => Material(
              key: const Key('shell-sheet'),
              color: DsColors.of(context).page,
              borderRadius: beside
                  ? const BorderRadius.all(Radius.circular(DsRadius.page))
                  : null,
              clipBehavior: beside ? Clip.antiAlias : Clip.none,
              child: page,
            ),
          ),
        );
        final row = Row(
          children: [
            if (beside)
              nav(
                wide: wide,
                // A window with room for the names keeps the choice; a narrower
                // one shows them over the page.
                onFold: roomy
                    ? () => fold(wide)
                    : () => _drawer.currentState?.open(),
              ),
            Expanded(
              key: const ValueKey('shell-beside'),
              // The paper around the sheet: that of the menu.
              child: Material(
                color: DsColors.of(context).navBackground,
                child: Padding(
                  padding: !beside
                      ? EdgeInsets.zero
                      : DsBreakpoint.isLowWindow(size)
                      ? _sheetMarginLow
                      : _sheetMargin,
                  child: sheet,
                ),
              ),
            ),
          ],
        );
        // Built at every width, so the page keeps its place in the tree when
        // the window is resized.
        final pages = ShellDrawer(
          key: _drawer,
          width: bar ? size.width : SideNavigation.wideWidth,
          drawer: bar
              ? SectionTiles(
                  sections: sections,
                  selected: code,
                  onSelect: _goSection,
                  loadError: ref.watch(sectionsProvider).error,
                  onRetry: () => ref.invalidate(sectionsProvider),
                )
              : drawer
              ? nav(wide: true)
              : beside && !roomy
              ? nav(wide: true, onFold: () => _drawer.currentState?.close())
              : null,
          onChanged: bar ? () => setState(() {}) : null,
          child: row,
        );
        return Column(
          children: [
            Expanded(key: const ValueKey('shell-pages'), child: pages),
            if (bar)
              DsSectionScope(
                section: _sectionsOpen ? DsSectionKind.desk : kind,
                child: PhoneBar(
                  place: _sectionsOpen
                      ? PhonePlace.sections
                      : switch (_uri.pathSegments) {
                          [] => PhonePlace.desk,
                          ['documents'] => PhonePlace.journal,
                          ['section', _] => PhonePlace.sections,
                          _ => null,
                        },
                  onDesk: () => _goPhone(AppRoutes.dashboard),
                  onSections: () => _sectionsOpen
                      ? _drawer.currentState?.close()
                      : _drawer.currentState?.open(),
                  onJournal: () => _goPhone(AppRoutes.documents),
                  onSearch: () {
                    _drawer.currentState?.close();
                    unawaited(_openPalette());
                  },
                  onCreate: creates.isEmpty
                      ? null
                      : () => unawaited(_createOnPhone(creates)),
                ),
              ),
          ],
        );
      },
    );
    // Esc, Alt+← and the system «назад» of the pages: after the keys of
    // the page and of the shell.
    return PageBackKeys(
      child: CallbackShortcuts(
        bindings: _shortcuts(bare ? const [] : visible, modules),
        // Receives keys when nothing else has the focus. With semantics on (a
        // screen reader, Playwright), the shell must not be a single focusable
        // node: its Focus, the organization selector, the «База» tooltip and
        // the logo would merge into one node covering the whole window. Then a
        // click on a non-focusable element (an item of an open list under a
        // field) would give the DOM focus to the whole shell («База …
        // (Alt+0)»), and Ctrl+Enter of the card would go above the card's keys.
        // So this Focus adds no node, and each part of the shell forms a
        // separate one.
        child: Focus(
          autofocus: true,
          includeSemantics: false,
          child: Semantics(
            container: true,
            explicitChildNodes: true,
            child: Scaffold(
              // The module docks at the right edge, over the whole height;
              // without one, nothing is built for them. The phone drawer is
              // under them: a panel covers it.
              body: modules.docks.isEmpty
                  ? body
                  // A dock has the colour of the page it is about.
                  : DsSectionScope(
                      section: kind,
                      child: ShellDockArea(
                        key: _dockArea,
                        docks: modules.docks,
                        child: body,
                      ),
                    ),
            ),
          ),
        ),
      ),
    );
  }
}
