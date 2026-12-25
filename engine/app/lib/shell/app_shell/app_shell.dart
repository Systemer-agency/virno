import 'dart:async';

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
import '../../features/sections/sections_provider.dart';
import 'client_update_banner/client_update_banner.dart';
import 'demo_fill_banner/demo_fill_banner.dart';
import 'command_palette/command_palette.dart';
import 'no_roles_banner/no_roles_banner.dart';
import '../routes.dart';
import 'alt_hold.dart';
import 'shell_dock_area/shell_dock_area.dart';
import 'shell_drawer/shell_drawer.dart';
import 'shell_keys.dart';
import 'shell_slots.dart';
import 'top_bar/top_bar.dart';

/// The application frame: the 15 business sections of `meta.sections` on the
/// left, the top bar and the global shortcuts: Ctrl+K for the command palette,
/// Alt+1…9 for the first nine visible sections, F1 for «Можливості програми»
/// about the current place. Databases are chosen on the login screen: the
/// database button in the top bar offers «Вийти й обрати іншу базу».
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
/// The banners over the top bar appear and disappear smoothly ([DsAppear]:
/// «Оновити програму», no roles, the demo data).
///
/// The modules add docks at the right edge ([ShellDockArea], slot `shell.dock`)
/// and top bar actions (`shell.topBarAction`, shell_slots.dart); their keys are
/// bound here. Without such an addition the shell is exactly as it would be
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
  void dispose() {
    _altHold.dispose();
    super.dispose();
  }

  Future<void> _openPalette() async {
    if (_paletteOpen) return;
    _paletteOpen = true;
    // UI event: which shell command ran and what triggered it
    UiEvents.instance.command('shell:palette');
    // From the drawer of a phone: the palette instead of it.
    _drawer.currentState?.close();
    try {
      final command = await showCommandPalette(context);
      if (command != null && mounted) {
        UiEvents.instance.command('shell:palette-go');
        context.go(command.location);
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
        from;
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
    Widget nav({bool? wide}) => SideNavigation(
      sections: sections,
      visible: visible,
      selected: code,
      onSelect: _goSection,
      wide: wide,
      keyTips: _altHold,
      // Without a menu (none came, none was saved): empty while it loads,
      // then the error with «Повторити».
      loadError: ref.watch(sectionsProvider).error,
      onRetry: () => ref.invalidate(sectionsProvider),
    );
    final modules = ShellContributions.of(ref.watch(activeModulesProvider));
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
          onOpenMenu: drawer ? () => _drawer.currentState?.open() : null,
        ),
        // The accent of the page's section (`PageFrame` draws it under the
        // title) in «virno»: the area of the menu section; none for a
        // section missing from the menu (not loaded yet, or hidden).
        Expanded(
          child: Theme(
            data: DsColors.withPageAccent(
              Theme.of(context),
              bare ? null : sections.where((s) => s.code == code).firstOrNull,
            ),
            child: widget.child,
          ),
        ),
      ],
    );
    final body = Row(
      children: [
        if (!bare && !compact) ...[
          nav(),
          VerticalDivider(width: 1, color: DsColors.of(context).navDivider),
        ],
        Expanded(child: page),
      ],
    );
    // Built at every width, so the page keeps its place in the tree when the
    // window is resized.
    final withDrawer = ShellDrawer(
      key: _drawer,
      width: SideNavigation.wideWidth,
      drawer: drawer ? nav(wide: true) : null,
      child: body,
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
                  ? withDrawer
                  : ShellDockArea(
                      key: _dockArea,
                      docks: modules.docks,
                      child: withDrawer,
                    ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The panel of business sections; collapses to icons below 1100 px unless
/// [wide] says otherwise (a phone's drawer). An entry is `section:<code>` in
/// the semantics tree.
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
    this.keyTips,
    this.loadError,
    this.onRetry,
  });

  final List<SectionInfo> sections;
  final List<SectionInfo> visible;
  final String? selected;
  final ValueChanged<SectionInfo> onSelect;

  /// Icons with labels (`true`) or icons only (`false`); `null` decides by the
  /// window width: labels from [wideFrom].
  final bool? wide;

  /// Whether Alt alone is held ([AltHold]): entries with a key (Alt+1…9) then
  /// show its digit in a small badge over the entry without moving anything; a
  /// touch user sees none. Otherwise the key is only in the entry's tooltip
  /// («Продаж · Alt+2»).
  final ValueListenable<bool>? keyTips;

  /// The window width from which the panel shows the labels.
  static const double wideFrom = 1100;

  /// The width of the panel with labels (and of a phone's drawer).
  static const double wideWidth = 200;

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
          // The program's mark: the logo «virno» in the menu's brand colours;
          // in the panel of icons its check mark alone.
          SizedBox(
            key: const Key('nav-brand'),
            height: 48,
            child: Row(
              mainAxisAlignment: wide
                  ? MainAxisAlignment.start
                  : MainAxisAlignment.center,
              children: [
                if (wide) ...[
                  const SizedBox(width: 20),
                  BrandLogo(
                    color: colors.navBrand,
                    tickColor: colors.navBrandTick,
                  ),
                ] else
                  BrandLogo.mark(
                    color: colors.navBrand,
                    tickColor: colors.navBrandTick,
                  ),
              ],
            ),
          ),
          Divider(color: colors.navDivider),
          const SizedBox(height: 4),
          Expanded(
            child: sections.isEmpty
                ? _NavStatus(wide: wide, error: loadError, onRetry: onRetry)
                : ListView(
                    children: [
                      for (final s in sections)
                        _NavItem(
                          section: s,
                          selected: s.code == selected,
                          wide: wide,
                          keyTips: keyTips,
                          shortcut: switch (visible.indexOf(s)) {
                            final i when i >= 0 && i < ShellKeys.sectionKeys =>
                              ShellKeys.section(i),
                            _ => null,
                          },
                          onTap: () => onSelect(s),
                        ),
                    ],
                  ),
          ),
        ],
      ),
    );
  }
}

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
          ? TextButton.icon(
              key: const Key('sections-retry'),
              onPressed: onRetry,
              icon: const Icon(Icons.refresh),
              label: const Text('Повторити'),
            )
          : ToolbarIconButton(
              key: const Key('sections-retry'),
              tooltip: '$message. Повторити',
              onPressed: onRetry,
              icon: Icons.refresh,
            ),
    );
    return withSemanticsId(
      'status:sections-error',
      Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Icon(Icons.cloud_off_outlined, color: colors.navMuted),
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

/// The width of the selected bar at the left edge of an entry.
const double _barWidth = 3;

/// The margin between an entry of the panel of icons and the panel edges: the
/// fill is the panel width minus 4 px on each side.
const double _railMargin = DsSpace.xs;

/// The space above the icon of an entry of the panel of icons.
const double _railIconTop = 4;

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
  static const double minScale = 0.7;

  /// The height of a line of a label, in its font size: two lines and the
  /// icon fit the entry.
  static const double lineHeight = 1.05;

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

/// The fill of an entry of the side menu: it fades in at the entry that becomes
/// [selected] and out at the previous one ([DsDuration.navSelect]), so the eye
/// follows the choice. The content does not move.
class _NavFill extends StatelessWidget {
  const _NavFill({
    required this.color,
    required this.selected,
    required this.radius,
    required this.child,
  });

  final Color color;
  final bool selected;
  final BorderRadius radius;
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(end: selected ? 1 : 0),
    duration: DsMotion.of(context, DsDuration.navSelect),
    curve: DsMotion.standard,
    builder: (context, shown, child) => Material(
      color: shown == 0
          ? Colors.transparent
          : color.withValues(alpha: color.a * shown),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide.none,
      ),
      clipBehavior: Clip.antiAlias,
      child: child,
    ),
    child: child,
  );
}

class _NavItem extends StatelessWidget {
  const _NavItem({
    required this.section,
    required this.selected,
    required this.wide,
    required this.onTap,
    this.keyTips,
    this.shortcut,
  });

  final SectionInfo section;
  final bool selected;
  final bool wide;

  /// Alt alone held: the digit of [shortcut] in a badge over the entry
  /// (not under a finger).
  final ValueListenable<bool>? keyTips;
  final SingleActivator? shortcut;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final (icon, selectedIcon) = sectionIcon(section);
    final fg = !section.visible
        ? colors.navMuted
        : selected
        ? colors.navSelectedForeground
        : colors.navForeground;
    // The icon takes the accent of the accounting area; the selected entry is
    // filled (with the theme's fill or a tint of the accent) and marked with a
    // bar (the theme's or the accent).
    final iconColor = section.visible
        ? colors.navIcon(section, selected: selected)
        : fg;
    final bar = colors.navSelectedBarOf(section);
    final shape = DsShape.of(context);
    final touch = InputModeScope.of(context) == InputMode.touch;
    // The selection bar at the left edge of the fill. In the panel with labels
    // every entry reserves its 3 px, so the selected one does not shift. In the
    // panel of icons it is painted over the fill and takes no width, so the
    // icon and the label stay centred in the panel (laid out, the bar would
    // push them 1.5 px off centre).
    final barEdge = bar == null
        ? null
        : BoxDecoration(
            border: Border(
              left: BorderSide(
                color: selected ? bar : Colors.transparent,
                width: _barWidth,
              ),
            ),
          );
    // The item is always as wide as the panel, whatever the parents give. The
    // tooltip around the entry lays it out loosely, so an icon entry would be
    // only as wide as its label: the fill of the selected «Склад» or «ПДВ»
    // would be narrower than the others and left-aligned, and the icons would
    // be out of line.
    final item = SizedBox(
      width: double.infinity,
      child: Padding(
        padding: EdgeInsets.symmetric(
          horizontal: wide ? 8 : _railMargin,
          vertical: 1,
        ),
        child: _NavFill(
          color: colors.navSelectedFill(section),
          selected: selected,
          radius: BorderRadius.circular(shape.radiusNavItem),
          child: InkWell(
            key: Key('nav-${section.code}'),
            borderRadius: BorderRadius.circular(shape.radiusNavItem),
            // A finger's long press is not a tap, even when a busy page
            // delivers its press and release late and together
            // (InputModeScope.heldLong): it shows the entry's tooltip and opens
            // no section.
            onTap: () {
              if (InputModeScope.heldLong(context)) return;
              onTap();
            },
            // On hover, a barely visible fill appears immediately, in the
            // panel's own text colour whatever the panel's fill; none on the
            // selected entry or during a press (DsHover). Keyboard focus uses
            // the theme's style.
            overlayColor: DsHover.navItem(
              colors.navForeground,
              selected: selected,
            ),
            hoverDuration: DsHover.fade,
            child: Container(
              decoration: wide ? barEdge : null,
              foregroundDecoration: wide ? null : barEdge,
              // The panel of icons: two lines of a label under the icon fit
              // its 48 px; a larger text of the system makes it taller.
              height: wide ? 34 : null,
              constraints: wide ? null : const BoxConstraints(minHeight: 48),
              child: wide
                  ? Row(
                      children: [
                        const SizedBox(width: 10),
                        Icon(
                          selected ? selectedIcon : icon,
                          size: 20,
                          color: iconColor,
                        ),
                        const SizedBox(width: 12),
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
                  // label takes one line or two.
                  : Column(
                      children: [
                        const SizedBox(height: _railIconTop),
                        Icon(
                          selected ? selectedIcon : icon,
                          size: 20,
                          color: iconColor,
                        ),
                        Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 1),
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
    final tip = [
      if (shortcut case final key? when !touch)
        '${section.label} · ${AppCommands.hint(key)}'
      else
        section.label,
      if (!section.visible)
        '— ${section.hiddenReason ?? 'не використовується'}',
    ].join(' ');
    final tips = keyTips;
    final digit = shortcut?.trigger.keyLabel;
    return withSemanticsId(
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
  }
}

/// The Alt+1…9 digit over a side menu entry while Alt alone is held (like
/// Office KeyTips): on the right of an entry with a label, at the top right
/// corner of the icon in the panel of icons. It overlays the entry, so nothing
/// moves, and it appears and disappears without animation. A screen reader
/// hears the key once, from the entry's tooltip.
class _NavKeyTip extends StatelessWidget {
  const _NavKeyTip({super.key, required this.digit, required this.wide});

  final String digit;
  final bool wide;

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
            end: DsSpace.md + DsSpace.sm,
            top: 0,
            bottom: 0,
            child: Center(child: badge),
          )
        // The digit is positioned from the top right corner of the icon (20 px,
        // centred in the panel), so the panel width does not matter.
        : PositionedDirectional(
            start: SideNavigation.railWidth / 2 + 10 + DsSpace.xxs,
            top: DsSpace.sm,
            child: badge,
          );
  }
}
