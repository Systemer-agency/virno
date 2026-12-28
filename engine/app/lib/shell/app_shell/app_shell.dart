import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/client_update.dart';
import '../../core/diagnostics/ui_events.dart';
import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/sections.dart';
import '../../core/modules/active_modules.dart';
import '../../core/providers.dart';
import '../../core/session.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/input_mode/input_mode.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/actions/page_back_keys/page_back_keys.dart';
import '../../core/ui/actions/push_page.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/page_frame/compact_window.dart';
import '../../core/ui_prefs.dart';
import '../../features/bases/base_session.dart';
import '../../features/bases/bases_api.dart';
import '../../features/help/help_link.dart';
import '../../features/help/help_source.dart';
import '../../features/sections/menu_layout.dart';
import '../../features/sections/sections_provider.dart';
import 'client_update_banner/client_update_banner.dart';
import 'demo_fill_banner/demo_fill_banner.dart';
import 'nav_highlight/nav_highlight.dart';
import 'nav_ink/nav_ink.dart';
import 'page_tools/page_tools.dart';
import 'side_panel/side_panel.dart';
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

/// The application frame: the business sections of `meta.sections` on the left
/// and the global shortcuts: Ctrl+K for the command palette, Alt+1…9 for the
/// first nine visible sections, F1 for «Можливості програми» about the current
/// place. Databases are chosen on the login screen: the database button offers
/// «Вийти й обрати іншу базу».
///
/// A wide window ([SideNavigation.wideFrom]) has no bar over the page. What the
/// whole program works with (the organization, its database, the working period,
/// the search) heads the side panel ([SidePanelHead]), who works and the link
/// with the server are at its bottom ([SidePanelFoot]), and the few buttons of
/// the shell lie on the line of the page's title ([PageTools]). In a narrower one
/// the panel holds the sections alone, under their icons, and the rest is on the
/// [TopBar].
///
/// In a phone-sized window ([CompactWindow]) the side menu is a drawer opened
/// by «☰» in the top bar ([ShellDrawer], using the motion tokens): the same
/// [SideNavigation] with the same sections, over the page. Choosing a section
/// closes it, as do Esc, the scrim, a swipe and the system «назад». The
/// shortcuts still work.
///
/// The side menu changes its width smoothly between the panel of icons and the
/// panel with labels ([DsDuration.navResize]).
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
    final collapsed = ref.watch(
      interfacePrefsProvider.select((p) => p.navCollapsed),
    );
    Widget nav({
      bool? wide,
      bool whole = false,
      bool pinned = false,
      VoidCallback? onPin,
    }) => SideNavigation(
      pinned: pinned,
      onPin: onPin,
      sections: sections,
      visible: visible,
      selected: code,
      onSelect: _goSection,
      wide: wide,
      head: whole
          ? SidePanelHead(onOpenPalette: () => unawaited(_openPalette()))
          : null,
      foot: whole
          ? const SidePanelFoot()
          : (wide ?? true)
          ? null
          : const SidePanelExit(),
      keyTips: _altHold,
      // Without a menu (none came, none was saved): empty while it loads,
      // then the error with «Повторити».
      loadError: ref.watch(sectionsProvider).error,
      onRetry: () => ref.invalidate(sectionsProvider),
    );
    final modules = ShellContributions.of(ref.watch(activeModulesProvider));
    // The window is measured inside the area of the docks: a dock beside the page
    // leaves the shell less room.
    final body = Builder(
      builder: (context) {
        final beside = !bare && !compact;
        final roomy =
            beside &&
            MediaQuery.sizeOf(context).width >= SideNavigation.wideFrom;
        // The panel with labels stands beside the page; otherwise the strip of
        // icons does, and the bar over the page has the button that slides the
        // whole menu out.
        final whole = roomy && !collapsed;
        void pin(bool value) => unawaited(
          ref.read(interfacePrefsProvider.notifier).setNavCollapsed(!value),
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
            if (!whole)
              TopBar(
                onOpenPalette: () => unawaited(_openPalette()),
                onHelp: _openHelp,
                onOpenMenu: drawer || beside
                    ? () => _drawer.currentState?.open()
                    : null,
                menuBeside: beside,
              ),
            Expanded(
              key: const ValueKey('shell-page'),
              // The page is a sheet lying in that frame: its corners are eased
              // where it meets the panel. A surface, not a coloured box: the
              // entries of a page draw their hover and focus on it.
              child: Material(
                key: const Key('shell-sheet'),
                color: DsColors.of(context).page,
                borderRadius: beside
                    ? const BorderRadius.horizontal(
                        left: Radius.circular(DsRadius.page),
                      )
                    : null,
                clipBehavior: beside ? Clip.antiAlias : Clip.none,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    PageTools(
                      shown: whole,
                      onHelp: _openHelp,
                      child: AppSearch(
                        onOpen: (typed) =>
                            unawaited(_openPalette(typed: typed)),
                        child: widget.child,
                      ),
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
            ),
          ],
        );
        final row = Row(
          children: [
            if (beside)
              nav(
                wide: whole,
                whole: whole,
                pinned: true,
                onPin: whole ? () => pin(false) : null,
              ),
            Expanded(
              key: const ValueKey('shell-beside'),
              // The frame of the page: the ground of the side panel and the bar.
              child: Material(
                color: beside
                    ? DsColors.of(context).navBackground
                    : DsColors.of(context).page,
                child: page,
              ),
            ),
          ],
        );
        // Built at every width, so the page keeps its place in the tree when
        // the window is resized.
        return ShellDrawer(
          key: _drawer,
          width: SideNavigation.wideWidth,
          drawer: drawer
              ? nav(wide: true)
              : beside && !whole
              // Only a window wide enough for the panel offers to pin it.
              ? nav(
                  wide: true,
                  whole: true,
                  onPin: roomy ? () => pin(true) : null,
                )
              : null,
          child: row,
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
                  : ShellDockArea(
                      key: _dockArea,
                      docks: modules.docks,
                      child: body,
                    ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The panel of business sections; collapses to icons below 1100 px unless
/// [wide] says otherwise (a phone's drawer, the panel the user has unpinned).
/// An entry is `section:<code>` in the semantics tree. The logo over them is the
/// entry of «Головне» ([homeCode]): where the work starts has no line of its own.
///
/// The sections come from the server (`meta.sections`). Without any (the menu
/// has not arrived yet and none was saved), the panel waits empty; it shows
/// [loadError] with «Повторити» (`status:sections-error`,
/// `action:sections-retry`) rather than an empty column.
class SideNavigation extends StatelessWidget {
  const SideNavigation({
    super.key,
    required this.sections,
    required this.visible,
    required this.selected,
    required this.onSelect,
    this.wide,
    this.head,
    this.foot,
    this.keyTips,
    this.loadError,
    this.onRetry,
    this.pinned = false,
    this.onPin,
  });

  /// The section the logo opens.
  static const homeCode = 'main';

  /// Whether the panel is pinned beside the page: what [onPin] changes.
  final bool pinned;

  /// The pin button beside the logo of the panel with labels: it shrinks the
  /// pinned panel to icons (`action:nav-pin`), or pins the slid-out one; `null`
  /// where there is no choice.
  final VoidCallback? onPin;

  final List<SectionInfo> sections;
  final List<SectionInfo> visible;
  final String? selected;
  final ValueChanged<SectionInfo> onSelect;

  /// Icons with labels (`true`) or icons only (`false`); `null` decides by the
  /// window width: labels from [wideFrom].
  final bool? wide;

  /// What stands between the logo and the sections, and under the sections
  /// ([SidePanelHead], [SidePanelFoot]; under the icons, [SidePanelExit]).
  final Widget? head;
  final Widget? foot;

  /// Whether Alt alone is held ([AltHold]): entries with a key (Alt+1…9) then
  /// show its digit in a small badge over the entry without moving anything; a
  /// touch user sees none. Otherwise the key is only in the entry's tooltip
  /// («Продаж · Alt+2»).
  final ValueListenable<bool>? keyTips;

  /// The window width from which the panel shows the labels.
  static const double wideFrom = 1100;

  /// The width of the panel with labels (and of a phone's drawer).
  static const double wideWidth = 224;

  /// The width of the panel of icons.
  static const double railWidth = 76;

  /// Why the menu could not be loaded (shown only without [sections]).
  final Object? loadError;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final wide = this.wide ?? MediaQuery.sizeOf(context).width >= wideFrom;
    final width = wide ? wideWidth : railWidth;
    // The width animates between the panel of icons and the panel with labels:
    // the menu is laid out at its new width immediately and revealed by the
    // moving edge, so no entry is squeezed frame by frame. The labels come out
    // from under the edge, or the icons stay still while it moves in. On the
    // first build, or with system animations off, the new width applies
    // immediately.
    return TweenAnimationBuilder<double>(
      tween: Tween(end: width),
      duration: DsMotion.of(context, DsDuration.navResize),
      curve: DsMotion.standard,
      builder: (context, shown, menu) => Container(
        width: shown,
        color: colors.navBackground,
        child: ClipRect(
          child: OverflowBox(
            alignment: AlignmentDirectional.centerStart,
            minWidth: width,
            maxWidth: width,
            child: menu,
          ),
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _NavBrand(
            home: sections.where((s) => s.code == homeCode).firstOrNull,
            selected: selected == homeCode,
            wide: wide,
            keyTips: keyTips,
            shortcut: _keyOf(homeCode),
            onHome: onSelect,
            pinned: pinned,
            onPin: onPin,
          ),
          ?head,
          Expanded(
            child: sections.isEmpty
                ? _NavStatus(wide: wide, error: loadError, onRetry: onRetry)
                : LayoutBuilder(
                    builder: (context, box) => ListView(
                      padding: const EdgeInsets.symmetric(
                        vertical: _listMargin,
                      ),
                      children: [
                        _entries(
                          context,
                          wide: wide,
                          height: _entryHeight(
                            context,
                            box.maxHeight,
                            wide: wide,
                          ),
                        ),
                      ],
                    ),
                  ),
          ),
          ?foot,
        ],
      ),
    );
  }

  /// The entries under the logo: every section but the one the logo opens.
  List<SectionInfo> get _listed => [
    for (final s in sections)
      if (s.code != homeCode) s,
  ];

  /// Alt+1…9 of the section [code]: its place among the visible ones.
  SingleActivator? _keyOf(String code) => switch (visible.indexWhere(
    (s) => s.code == code,
  )) {
    final i when i >= 0 && i < ShellKeys.sectionKeys => ShellKeys.section(i),
    _ => null,
  };

  /// The height of an entry in a panel whose list is [room] high: in a low window
  /// (1280×700) the entries draw together, so that the whole menu is in sight
  /// without scrolling. A finger keeps its full target, and enlarged text its
  /// line. Under an icon, a label of two lines keeps the room they need, and the
  /// other entries share the rest.
  double _entryHeight(BuildContext context, double room, {required bool wide}) {
    final full = wide ? _NavItem.height : _NavItem.railHeight;
    if (InputModeScope.of(context) == InputMode.touch) return full;
    final listed = _listed;
    final lines = [
      for (final i in Iterable<int>.generate(listed.length))
        if (_startsGroup(listed, i)) i,
    ];
    final free = room - 2 * _listMargin - lines.length * _groupGap;
    final scaler = MediaQuery.textScalerOf(context);
    final even = (free / listed.length - _NavItem.gap).floorToDouble();
    if (wide) {
      final least = scaler.scale(_NavItem.leastHeight);
      return even.clamp(math.min(least, full), full);
    }
    if (even >= full) return full;
    final line = scaler.scale(DsFontSize.small) * _RailLabel.lineHeight;
    final least = _railIconTopLeast + _railContent(context);
    final double two = _railIconTop + _railIcon + (2 * line).ceilToDouble();
    final wrapped = listed
        .where((s) => _RailLabel.wraps(context, s.label))
        .length;
    if (wrapped == listed.length) return full;
    final rest = free - wrapped * (two + _NavItem.gap);
    return (rest / (listed.length - wrapped) - _NavItem.gap)
        .floorToDouble()
        .clamp(math.min(least, full), full);
  }

  /// Whether the entry [i] of [listed] starts a part of the menu, with a line
  /// over it.
  static bool _startsGroup(List<SectionInfo> listed, int i) =>
      i > 0 && _groupOf(listed[i]) != _groupOf(listed[i - 1]);

  /// The entries over the mark of the selected one, which slides to the entry of
  /// the section that opens.
  Widget _entries(
    BuildContext context, {
    required bool wide,
    required double height,
  }) {
    final colors = DsColors.of(context);
    final listed = _listed;
    final at = listed.indexWhere((s) => s.code == selected);
    final current = at < 0 ? null : listed[at];
    return NavHighlight(
      selected: current == null ? null : at,
      mark: current == null
          ? null
          : NavMark(
              fill: colors.navSelectedBackground,
              radius: DsShape.of(context).radiusControl,
            ),
      inset: _NavItem.insetOf(wide: wide),
      leads: [
        for (final i in Iterable<int>.generate(listed.length))
          _startsGroup(listed, i) ? _groupGap : 0,
      ],
      children: [
        for (final (i, s) in listed.indexed)
          _NavItem(
            section: s,
            startsGroup: _startsGroup(listed, i),
            selected: s.code == selected,
            wide: wide,
            entryHeight: height,
            keyTips: keyTips,
            shortcut: _keyOf(s.code),
            onTap: () => onSelect(s),
          ),
      ],
    );
  }
}

/// The tooltip of a section: its name, its [key] and why it is not in use.
String _tipOf(SectionInfo section, SingleActivator? key) => [
  if (key != null)
    '${section.label} · ${AppCommands.hint(key)}'
  else
    section.label,
  if (!section.visible) '— ${section.hiddenReason ?? 'не використовується'}',
].join(' ');

/// The top of the menu: the logo (in the panel of icons its check mark alone),
/// which opens «Головне» as an entry opens its section (`section:main`), and the
/// pin at its end. On «Головне» the logo stands on the tab of the open section.
/// Without that section (the menu has not come yet) the logo is only a picture.
class _NavBrand extends StatelessWidget {
  const _NavBrand({
    required this.home,
    required this.selected,
    required this.wide,
    required this.onHome,
    required this.pinned,
    this.onPin,
    this.keyTips,
    this.shortcut,
  });

  final SectionInfo? home;
  final bool selected;
  final bool wide;
  final ValueChanged<SectionInfo> onHome;
  final bool pinned;
  final VoidCallback? onPin;
  final ValueListenable<bool>? keyTips;
  final SingleActivator? shortcut;

  /// The room over and under the tab of the panel with labels.
  static const double _wideMargin = DsSpace.md;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final open = selected && home != null;
    final radius = BorderRadius.circular(DsShape.of(context).radiusControl);
    final side = _NavItem.insetOf(wide: wide);
    return SizedBox(
      key: const Key('nav-brand'),
      height: wide ? 60 : DsSize.topBar,
      child: Padding(
        padding: wide
            ? side.copyWith(top: _wideMargin, bottom: _wideMargin)
            : side,
        child: Material(
          key: const Key('nav-brand-tab'),
          color: open ? colors.navSelectedBackground : Colors.transparent,
          borderRadius: radius,
          clipBehavior: Clip.antiAlias,
          child: Stack(
            fit: StackFit.expand,
            children: [
              _home(context, open: open, radius: radius),
              if (onPin case final onPin?)
                PositionedDirectional(
                  end: DsSpace.md,
                  top: 0,
                  bottom: 0,
                  child: Center(
                    child: ToolbarIconButton(
                      key: const Key('nav-pin'),
                      tooltip: pinned ? 'Згорнути меню' : 'Закріпити меню',
                      icon: pinned ? DsIcons.pinned : DsIcons.pin,
                      color: open
                          ? colors.navSelectedForeground
                          : colors.navForeground,
                      dense: true,
                      onPressed: onPin,
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _home(
    BuildContext context, {
    required bool open,
    required BorderRadius radius,
  }) {
    final logo = wide
        ? Align(
            alignment: AlignmentDirectional.centerStart,
            child: Padding(
              padding: const EdgeInsetsDirectional.only(start: DsSpace.md),
              child: BrandLogo(onPanel: true, onTab: open, writes: true),
            ),
          )
        : Center(child: BrandLogo.mark(onPanel: true, onTab: open));
    final home = this.home;
    if (home == null) return logo;
    final touch = InputModeScope.of(context) == InputMode.touch;
    final digit = shortcut?.trigger.keyLabel;
    final tips = keyTips;
    return withSemanticsId(
      'section:${home.code}',
      Tooltip(
        message: _tipOf(home, touch ? null : shortcut),
        child: Stack(
          fit: StackFit.expand,
          children: [
            NavInk(
              inkKey: Key('nav-${home.code}'),
              borderRadius: radius,
              selected: open,
              onTap: () => onHome(home),
              child: logo,
            ),
            if (tips != null && digit != null && !touch)
              ValueListenableBuilder<bool>(
                valueListenable: tips,
                builder: (context, held, _) => held
                    ? Stack(
                        children: [
                          _NavKeyTip(
                            key: Key('nav-key-${home.code}'),
                            digit: digit,
                            wide: wide,
                            // After the word of the logo; the pin has the end.
                            start: wide
                                ? DsSpace.lg +
                                      BrandLogo.widthOf(BrandLogo.panelHeight)
                                : null,
                          ),
                        ],
                      )
                    : const SizedBox.shrink(),
              ),
          ],
        ),
      ),
    );
  }
}

/// The part of the menu a section belongs to: the start, the daily work, the
/// taxes and reports, the service part. A line parts one from another.
int _groupOf(SectionInfo s) => switch (s.accent) {
  AccountingArea.general => 0,
  AccountingArea.money ||
  AccountingArea.sales ||
  AccountingArea.purchases ||
  AccountingArea.stock ||
  AccountingArea.people => 1,
  AccountingArea.taxes || AccountingArea.reporting => 2,
  AccountingArea.service => 3,
  null => 1,
};

/// The panel without sections: the menu loads (empty), or it could not be
/// loaded (the message and «Повторити»).
class _NavStatus extends StatelessWidget {
  const _NavStatus({required this.wide, this.error, this.onRetry});

  final bool wide;
  final Object? error;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    // While loading, the panel waits empty: this takes a moment on a live
    // server, and no spinner keeps producing frames while a page waits for its
    // own data.
    if (error == null) return const SizedBox.shrink();
    const message = 'Не вдалося завантажити розділи';
    final retry = withSemanticsId(
      'action:sections-retry',
      wide
          ? DsButtonStyle.onNav(
              child: TextButton.icon(
                key: const Key('sections-retry'),
                onPressed: onRetry,
                icon: const Icon(DsIcons.refresh),
                label: const Text('Повторити'),
              ),
            )
          : ToolbarIconButton(
              key: const Key('sections-retry'),
              tooltip: '$message. Повторити',
              onPressed: onRetry,
              icon: DsIcons.refresh,
              color: colors.navForeground,
            ),
    );
    return withSemanticsId(
      'status:sections-error',
      Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Icon(DsIcons.offline, color: colors.navMuted),
            if (wide) ...[
              const SizedBox(height: 8),
              Text(
                message,
                textAlign: TextAlign.center,
                style: TextStyle(color: colors.navForeground),
              ),
            ],
            const SizedBox(height: 4),
            retry,
          ],
        ),
      ),
    );
  }
}

/// The margin between an entry of the panel of icons and the panel edges: the
/// fill is the panel width minus 4 px on each side.
const double _railMargin = DsSpace.xs;

/// The room over an entry that starts a part of the menu, with a line in it.
const double _groupGap = 9;

/// The room over the first entry and under the last one.
const double _listMargin = DsSpace.xs;

/// The space above the icon of an entry of the panel of icons, and the least one
/// a low window leaves.
const double _railIconTop = 4;
const double _railIconTopLeast = 2;

/// The icon of an entry of the panel of icons.
const double _railIcon = 22;

/// The icon with one line of a label under it, in the text size of the system.
double _railContent(BuildContext context) =>
    _railIcon +
    (MediaQuery.textScalerOf(context).scale(DsFontSize.small) *
            _RailLabel.lineHeight)
        .ceilToDouble();

/// The label of an entry of the panel of icons, centred under the icon, in the
/// same size as every other label. A label of several words that is too wide
/// wraps onto two lines («Місцеві / податки»); a single word wider than the
/// line is shrunk to fit, down to [minScale] of its size («Адміністрування»),
/// and below that ends in «…» (this avoids «Банк і к…», «Місцеві …»,
/// «Адмініст…» at 76 px). The entry's tooltip shows the whole label.
class _RailLabel extends StatelessWidget {
  const _RailLabel(this.label, {required this.style});

  final String label;
  final TextStyle style;

  /// The smallest share of its size a word too long for the line is drawn
  /// at.
  static const double minScale = 0.65;

  /// The height of a line of a label, in its font size: two lines and the
  /// icon fit the entry.
  static const double lineHeight = 1;

  /// The margin between a label and the sides of its entry.
  static const double margin = 1;

  /// Whether [label] takes two lines in the panel of icons: several words, wider
  /// together than the line.
  static bool wraps(BuildContext context, String label) {
    if (!label.contains(' ')) return false;
    final painter = TextPainter(
      text: TextSpan(
        text: label,
        style: Theme.of(context).textTheme.bodyMedium!.merge(
          const TextStyle(fontSize: DsFontSize.small, height: lineHeight),
        ),
      ),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
      maxLines: 1,
    )..layout();
    final width = painter.width;
    painter.dispose();
    return width > SideNavigation.railWidth - 2 * (_railMargin + margin);
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final lines = style.copyWith(height: lineHeight);
      final painter = TextPainter(
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: 1,
      );
      var widest = 0.0;
      for (final word in label.split(' ')) {
        painter
          ..text = TextSpan(
            text: word,
            style: DefaultTextStyle.of(context).style.merge(lines),
          )
          ..layout();
        if (painter.width > widest) widest = painter.width;
      }
      painter.dispose();
      final room = constraints.maxWidth;
      if (widest > room && widest * minScale <= room) {
        return FittedBox(
          fit: BoxFit.scaleDown,
          child: Text(label, style: lines, maxLines: 1),
        );
      }
      return Text(
        label,
        textAlign: TextAlign.center,
        style: lines,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      );
    },
  );
}

class _NavItem extends StatelessWidget {
  const _NavItem({
    required this.section,
    required this.selected,
    required this.wide,
    required this.onTap,
    required this.entryHeight,
    this.startsGroup = false,
    this.keyTips,
    this.shortcut,
  });

  final SectionInfo section;
  final bool selected;
  final bool wide;

  /// The height of an entry with a label, and the least one a low window gives
  /// it ([SideNavigation._entryHeight]): its icon and its line of text still fit.
  static const double height = 32;
  static const double leastHeight = 26;

  /// The height of an entry of the panel of icons, where two lines of a label fit
  /// under the icon. A low window gives an entry with one line less.
  static const double railHeight = 50;

  /// The room between two entries.
  static const double gap = 2;

  final double entryHeight;

  /// Whether a line stands over the entry ([_groupOf]).
  final bool startsGroup;

  /// Alt alone held: the digit of [shortcut] in a badge over the entry
  /// (not under a finger).
  final ValueListenable<bool>? keyTips;
  final SingleActivator? shortcut;
  final VoidCallback onTap;

  /// The margin between an entry and the panel, which is also the margin of the
  /// mark under it: the mark of the open section is a tile of its own.
  static EdgeInsets insetOf({required bool wide}) => EdgeInsets.symmetric(
    horizontal: wide ? DsSpace.md : _railMargin,
    vertical: gap / 2,
  );

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final icon = sectionIcon(section);
    final fg = !section.visible
        ? colors.navMuted
        : selected
        ? colors.navSelectedForeground
        : colors.navForeground;
    final touch = InputModeScope.of(context) == InputMode.touch;
    // The item is always as wide as the panel, whatever the parents give. The
    // tooltip around the entry lays it out loosely, so an icon entry would be
    // only as wide as its label: the fill of the selected «Склад» or «ПДВ»
    // would be narrower than the others and left-aligned, and the icons would
    // be out of line.
    final light = !section.visible
        ? colors.navField
        : selected
        ? colors.navSelectedIconLight
        : colors.navIconLight;
    final radius = BorderRadius.circular(DsShape.of(context).radiusControl);
    final item = SizedBox(
      width: double.infinity,
      child: Padding(
        padding: insetOf(wide: wide),
        child: Material(
          type: MaterialType.transparency,
          borderRadius: radius,
          clipBehavior: Clip.antiAlias,
          child: NavInk(
            inkKey: Key('nav-${section.code}'),
            borderRadius: radius,
            selected: selected,
            onTap: onTap,
            child: Container(
              // The panel of icons: two lines of a label or a larger text of the
              // system make the entry taller than [entryHeight].
              height: wide ? entryHeight : null,
              constraints: wide ? null : BoxConstraints(minHeight: entryHeight),
              child: wide
                  ? Row(
                      children: [
                        const SizedBox(width: DsSpace.md),
                        DuoIcon(icon, size: _railIcon, color: fg, light: light),
                        const SizedBox(width: DsSpace.lg),
                        Expanded(
                          child: Text(
                            section.label,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: fg,
                              fontWeight: selected ? DsFontWeight.strong : null,
                              fontStyle: section.visible
                                  ? null
                                  : FontStyle.italic,
                            ),
                          ),
                        ),
                      ],
                    )
                  // The icon at the same height in every entry, whether its
                  // label takes one line or two, and on the middle of the panel,
                  // under the check mark of the logo.
                  : Column(
                      children: [
                        SizedBox(
                          height: (entryHeight - _railContent(context)).clamp(
                            _railIconTopLeast,
                            _railIconTop,
                          ),
                        ),
                        DuoIcon(icon, size: _railIcon, color: fg, light: light),
                        Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: _RailLabel.margin,
                          ),
                          child: _RailLabel(
                            section.label,
                            style: TextStyle(
                              color: fg,
                              fontSize: DsFontSize.small,
                              fontStyle: section.visible
                                  ? null
                                  : FontStyle.italic,
                            ),
                          ),
                        ),
                      ],
                    ),
            ),
          ),
        ),
      ),
    );
    // The key in the tooltip after a dot, «Продаж · Alt+2» (on a Mac
    // «Продаж · ⌥2»); a finger has no Alt.
    final tip = _tipOf(section, touch ? null : shortcut);
    final tips = keyTips;
    final digit = shortcut?.trigger.keyLabel;
    final entry = withSemanticsId(
      'section:${section.code}',
      Tooltip(
        message: tip,
        child: tips == null || digit == null || touch
            ? item
            : Stack(
                children: [
                  item,
                  ValueListenableBuilder<bool>(
                    valueListenable: tips,
                    builder: (context, held, _) => held
                        ? _NavKeyTip(
                            key: Key('nav-key-${section.code}'),
                            digit: digit,
                            wide: wide,
                          )
                        : const SizedBox.shrink(),
                  ),
                ],
              ),
      ),
    );
    if (!startsGroup) return entry;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SizedBox(
          height: _groupGap,
          child: Center(
            child: Container(
              height: DsLine.rule,
              margin: const EdgeInsets.symmetric(horizontal: DsSpace.xl),
              color: colors.navDivider,
            ),
          ),
        ),
        entry,
      ],
    );
  }
}

/// The Alt+1…9 digit over a side menu entry while Alt alone is held (like
/// Office KeyTips): on the right of an entry with a label, at the top right
/// corner of the icon in the panel of icons. It overlays the entry, so nothing
/// moves, and it appears and disappears without animation. A screen reader
/// hears the key once, from the entry's tooltip.
class _NavKeyTip extends StatelessWidget {
  const _NavKeyTip({
    super.key,
    required this.digit,
    required this.wide,
    this.start,
  });

  final String digit;
  final bool wide;

  /// Where the badge starts in the panel with labels; at its end without it.
  final double? start;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final badge = ExcludeSemantics(
      child: IgnorePointer(
        child: Container(
          constraints: const BoxConstraints(minWidth: 16, minHeight: 16),
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xs),
          decoration: BoxDecoration(
            color: colors.tooltip,
            borderRadius: BorderRadius.circular(
              DsShape.of(context).radiusControl,
            ),
          ),
          // The box as small as its digit: not stretched to the height of
          // the entry it is centred in.
          child: Center(
            widthFactor: 1,
            heightFactor: 1,
            child: Text(
              digit,
              maxLines: 1,
              style: TextStyle(
                color: colors.onTooltip,
                fontSize: DsFontSize.small,
                fontWeight: DsFontWeight.strong,
                height: 1,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ),
      ),
    );
    return wide
        ? PositionedDirectional(
            start: start,
            end: start == null ? DsSpace.md + DsSpace.sm : null,
            top: 0,
            bottom: 0,
            child: Center(child: badge),
          )
        // The digit is positioned from the top right corner of the icon, centred
        // in the panel, so the panel width does not matter.
        : PositionedDirectional(
            start: SideNavigation.railWidth / 2 + _railIcon / 2 + DsSpace.xxs,
            top: DsSpace.sm,
            child: badge,
          );
  }
}
