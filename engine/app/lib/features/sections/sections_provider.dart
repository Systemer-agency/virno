import 'dart:async';
import 'dart:convert';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/catalog.dart';
import '../../core/models/org_profile.dart';
import '../../core/models/sections.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/session.dart';
import '../../core/ui_prefs.dart';
import '../../shell/routes.dart';
import '../auth/auth_controller.dart';
import 'menu_layout.dart';

/// Profile of the active organization (decides the visible sections).
final orgProfileProvider = Provider<OrgProfile>(
  (ref) => OrgProfile.of(ref.watch(activeOrganizationProvider).value),
);

/// The active organization's business sections (`meta.sections {org, all?}`),
/// sorted by `order`. The server owns the layout: every section, group and
/// item, including module processors, is declared by its owner. The menu
/// received last is kept in the [KeyValueStore] ([savedSectionsProvider]).
final sectionsProvider = FutureProvider<List<SectionInfo>>((ref) async {
  // The roles changed (a row `access` of `changes.since`): the server
  // filters the menu by them («Зміна прав під час роботи»).
  reloadOnChanges(ref, (c) => c.isAccess);
  CatalogItem? org;
  try {
    org = await ref.watch(activeOrganizationFutureProvider);
  } on Object {
    // If the organizations cannot be read (the server is unreachable, or the
    // roles do not allow reading them), the database menu is requested without
    // an organization profile: what the user may open is still decided by the
    // server, and the top bar reports the organization error.
    org = null;
  }
  final showAll = ref.watch(
    interfacePrefsProvider.select((p) => p.showAllSections),
  );
  final base = ref.watch(sessionBaseProvider);
  // The menu is the user's own: the server omits what their roles do not allow
  // them to see.
  final user = ref.watch(currentUserProvider)?.id;
  final rpc = ref.watch(rpcProvider);
  final result = await rpc.call('meta.sections', {
    if (org?.id != null) 'org': org!.id,
    if (showAll) 'all': true,
  });
  final list = parseSections(result);
  unawaited(
    ref
        .read(keyValueStoreProvider)
        .setString(
          SavedSections.storeKey,
          SavedSections(
            base: base,
            user: user,
            org: org?.id,
            all: showAll,
            sections: result,
          ).encode(),
        ),
  );
  return list;
});

/// The sections of a `meta.sections` answer, sorted by `order`, in virno's
/// layout of the menu ([arrangeMenu]).
List<SectionInfo> parseSections(Object? result) => arrangeMenu(
  [
    for (final s in asJsonList(result, 'meta.sections'))
      SectionInfo.fromJson(asJsonMap(s)),
  ]..sort((a, b) => a.order.compareTo(b.order)),
);

/// The last received menu (`meta.sections` as the server sent it) with what it
/// was requested for: the database, the user, the organization and «Показати
/// всі розділи». Stored per viewer in the [KeyValueStore] (one menu, the last).
/// One user's menu is never drawn for another, because the server omits what
/// each one's roles do not allow them to see.
class SavedSections {
  const SavedSections({
    required this.base,
    this.user,
    required this.org,
    required this.all,
    required this.sections,
  });

  /// Key of the [KeyValueStore].
  static const storeKey = 'sections.menu';

  /// The saved menu, `null` when there is none or it cannot be read.
  static SavedSections? decode(String? raw) {
    if (raw == null) return null;
    try {
      final r = JsonReader(asJsonMap(jsonDecode(raw), storeKey));
      return SavedSections(
        base: r.stringOr('base', ''),
        user: r.optString('user'),
        org: r.optString('org'),
        all: r.boolOr('all', false),
        sections: r.list('sections'),
      );
    } on Object {
      // A menu from an older client, or a damaged value, counts as none.
      return null;
    }
  }

  final String base;

  /// The signed-in user the menu belongs to (`null` if nobody is signed in).
  final String? user;
  final String? org;
  final bool all;
  final Object? sections;

  String encode() => jsonEncode({
    'base': base,
    'user': user,
    'org': org,
    'all': all,
    'sections': sections,
  });
}

/// The menu saved for the open database, the active organization and the
/// «Показати всі розділи» mode: drawn while [sectionsProvider] loads or when
/// the server cannot be reached, so the navigation keeps its sections (the
/// pages show the error). Empty if nothing matching was saved.
final savedSectionsProvider = Provider<List<SectionInfo>>((ref) {
  final saved = SavedSections.decode(
    ref.watch(keyValueStoreProvider).getString(SavedSections.storeKey),
  );
  final org = ref.watch(activeOrganizationProvider).value?.id;
  final showAll = ref.watch(
    interfacePrefsProvider.select((p) => p.showAllSections),
  );
  if (saved == null ||
      saved.base != ref.watch(sessionBaseProvider) ||
      saved.user != ref.watch(currentUserProvider)?.id ||
      saved.org != org ||
      saved.all != showAll) {
    return const [];
  }
  try {
    return parseSections(saved.sections);
  } on Object {
    return const [];
  }
});

/// What the navigation shows now: the server's menu, otherwise the last saved
/// one, otherwise nothing (the panel, `SideNavigation`, shows loading or the
/// error).
final navSectionsProvider = Provider<List<SectionInfo>>(
  (ref) =>
      ref.watch(sectionsProvider).value ?? ref.watch(savedSectionsProvider),
);

/// Sections the organization uses, in navigation order (Alt+1…9 follow
/// it).
final visibleSectionsProvider = Provider<List<SectionInfo>>(
  (ref) => [
    for (final s in ref.watch(navSectionsProvider))
      if (s.visible) s,
  ],
);

/// What the signed-in user may view ([MenuAccess]): the menu of every section
/// of the active organization (`meta.sections {org, all: true}`; with «Показати
/// всі розділи» it is the menu itself), so a section the organization does not
/// use still tells what the user may open. It follows role changes
/// (`reloadOnChanges`: a row `access`). `null` means the menu could not be
/// read: then nothing is hidden by it, and the server still rejects what the
/// user may not do.
final menuAccessProvider = FutureProvider<MenuAccess?>((ref) async {
  reloadOnChanges(ref, (c) => c.isAccess);
  ref.watch(sessionBaseProvider);
  final showAll = ref.watch(
    interfacePrefsProvider.select((p) => p.showAllSections),
  );
  try {
    if (showAll) return MenuAccess(await ref.watch(sectionsProvider.future));
    ref.watch(currentUserProvider);
    CatalogItem? org;
    try {
      org = await ref.watch(activeOrganizationFutureProvider);
    } on Object {
      // If the organizations cannot be read, the menu of every section,
      // requested without an organization profile, still says what the user may
      // view.
      org = null;
    }
    final result = await ref.watch(rpcProvider).call('meta.sections', {
      if (org?.id != null) 'org': org!.id,
      'all': true,
    });
    return MenuAccess(parseSections(result));
  } on Object {
    return null;
  }
});

/// Whether [object] is currently shown according to [menuAccessProvider]: not
/// while the user's menu is loading (so a panel the user has no right to does
/// not flash), and always if the menu could not be read.
bool menuShows(WidgetRef ref, MenuObject object) =>
    menuShowsOf(ref.watch(menuAccessProvider))(object);

/// [menuShows] for a response of [menuAccessProvider] that is already watched
/// (a layout callback must not watch).
///
/// While the menu is being re-read for another user, database or organization
/// (a reload: something it watches changed, or `reloadClientState` ran after a
/// login), the old menu is not this user's, so nothing is shown by it until the
/// new one arrives (otherwise the dashboard of a user without the right would
/// request the key balances going by the previous user's menu). A refresh of
/// the same menu (a row `access` of `changes.since`) keeps it shown.
bool Function(MenuObject object) menuShowsOf(AsyncValue<MenuAccess?> access) {
  if (access.isReloading) return (_) => false;
  if (!access.hasValue) return (_) => access.hasError;
  final value = access.value;
  return (object) => value?.shows(object) ?? true;
}

/// The [types] the user may view, for an explicit `doc.list` filter (the server
/// rejects the whole call if it names a type the user cannot view). All of them
/// if the menu could not be read.
Future<List<String>> viewableDocumentTypes(
  Ref ref,
  Iterable<String> types,
) async {
  final access = await ref.watch(menuAccessProvider.future);
  return access?.viewableDocuments(types) ?? types.toList();
}

/// The section highlighted in the navigation, set by section pages and by the
/// shell after each page. It survives a page reload (F5), so a page that does
/// not identify its section («Усі документи») keeps the section the user was
/// working in.
final lastSectionProvider = NotifierProvider<LastSectionNotifier, String>(
  LastSectionNotifier.new,
);

class LastSectionNotifier extends Notifier<String> {
  /// Key in the [KeyValueStore] (per viewer, not per database).
  static const storeKey = 'sections.lastSection';

  @override
  String build() =>
      ref.read(keyValueStoreProvider).getString(storeKey) ?? 'main';

  void set(String code) {
    if (code == state) return;
    state = code;
    unawaited(ref.read(keyValueStoreProvider).setString(storeKey, code));
  }
}

/// One page of [SectionTrail].
class SectionTrailEntry {
  SectionTrailEntry(this.location, this.from);

  /// Full location with the query.
  final String location;

  /// Section highlighted when the user came to the page.
  final String? from;

  /// Section highlighted on the page.
  String? section;

  /// Whether the user has come back to the page (from a page opened on top of
  /// it). Its section then stays as it was, regardless of the closed page's
  /// stale topic.
  bool returned = false;
}

/// The pages the user went through, newest last. A page opened from another one
/// is highlighted by the section the user came from, and going back to a page
/// (closing the page opened on top of it) restores that page's section. Without
/// this, closing a «Реєстрація вхідної ПН» opened from a «Надходження товарів»
/// would leave «ПДВ» highlighted.
class SectionTrail {
  SectionTrail() {
    observer = _TrailObserver(this);
  }

  static const _max = 64;

  final _entries = <SectionTrailEntry>[];

  /// Whether a page was closed since the last new location. If so, the next
  /// location is a return to one of the pages below.
  bool _closed = false;

  /// Observes the page navigator ([createRouter]) to tell closing a page (back,
  /// Esc, «Закрити») from opening one.
  late final NavigatorObserver observer;

  /// Returns the entry of [location]; called on every build of the shell. A new
  /// page starts an entry that remembers the section of the page before it
  /// ([current] after a reload). After a page is closed, going back to the page
  /// it was opened from counts as a return, and that page gets its own entry
  /// back.
  SectionTrailEntry visit(String location, {String? current}) {
    final top = _entries.lastOrNull;
    if (top != null && top.location == location) return top;
    final closed = _closed;
    _closed = false;
    if (closed &&
        _entries.length >= 2 &&
        _entries[_entries.length - 2].location == location) {
      _entries.removeLast();
      return _entries.last..returned = true;
    }
    final entry = SectionTrailEntry(location, top?.section ?? current);
    _entries.add(entry);
    if (_entries.length > _max) _entries.removeAt(0);
    return entry;
  }

  /// A page (not a dialog) was closed.
  void closed() => _closed = true;

  /// Forgets every page (another database was opened).
  void clear() {
    _entries.clear();
    _closed = false;
  }
}

class _TrailObserver extends NavigatorObserver {
  _TrailObserver(this.trail);

  final SectionTrail trail;

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    // Dialogs and menus are routes too, but not pages of the router.
    if (route.settings is! Page) return;
    // A page the user closes (back, Esc, «Закрити») pops before the shell sees
    // the new location. Pages dropped by a `go` to another address pop while
    // the navigator rebuilds, after the shell has already seen the address, so
    // that is not a return.
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      return;
    }
    trail.closed();
  }
}

/// The [SectionTrail] of this session.
final sectionTrailProvider = Provider<SectionTrail>((ref) => SectionTrail());

/// The section a location belongs to, or `null` if the location does not tell
/// (the last visited section then stays highlighted).
///
/// [from] is the section the user came from: a document journal, catalog or
/// report that this section lists stays in it («Регістри обліку» opened from
/// «Звітність» highlights «Звітність», not «Продаж», which lists the preset
/// «Відомість 3.1»). Otherwise a document goes to the first section that lists
/// its type and a catalog to «Довідники». A report goes to the section whose
/// preset its parameters match, then to [from] if it lists the report, then to
/// the section that lists it without a preset, then to «Звітність».
///
/// A section shown on the page of another one is highlighted by the entry of
/// that one ([menuEntryOf]: «Довідники» by «Адміністрування»).
String? sectionOfLocation(Uri uri, List<SectionInfo> sections, {String? from}) {
  final code = _sectionOf(
    uri,
    sections,
    from: from == null ? null : menuEntryOf(sections, from),
  );
  return code == null ? null : menuEntryOf(sections, code);
}

String? _sectionOf(Uri uri, List<SectionInfo> sections, {String? from}) {
  final segments = uri.pathSegments.where((s) => s.isNotEmpty).toList();
  if (segments.isEmpty) return 'main';
  final first = segments.first;
  final origin = sections.where((s) => s.visible && s.code == from).firstOrNull;

  switch (first) {
    case 'section':
      return segments.length > 1 ? segments[1] : null;
    case 'closing':
      return 'closing';
    case 'settings':
      // A tab of «Налаштування» that a section item opens belongs to that
      // section: «Норми законодавства» to «Довідники», «Курси валют» to «Банк і
      // каса». A norm card (`/settings/norms/<код>`) counts as the list of
      // norms. Any other tab belongs to «Адміністрування».
      final tab = segments.length > 1 && segments[1] == 'norms'
          ? Uri.parse(AppRoutes.norms)
          : uri;
      return _sectionOfScreen(tab, sections, origin, exact: true) ?? 'admin';
    case 'admin':
    case 'api-docs':
      return 'admin';
    case 'setup':
      return 'main';
    case 'help':
      // The help lies over the screen it was opened from (F1, «?», a link of
      // «Можливості програми»), so it belongs to no section and the section the
      // user came from stays highlighted. «Можливості програми» of
      // «Адміністрування» opens `/help` too, which without this rule would
      // highlight «Адміністрування» for `/help?q=281`, though not for
      // `/help/sales`.
      return null;
    case 'accounts':
      // The chart of accounts is a catalog.
      return 'catalogs';
    case 'documents':
      if (segments.length == 1) {
        final type = uri.queryParameters['type'];
        // «Усі документи»: keep the section the user came from.
        if (type == null) return null;
        return sectionOfDocumentType(type, sections, from: from);
      }
      if (segments.length == 3 && segments[1] == 'new') {
        return sectionOfDocumentType(segments[2], sections, from: from);
      }
      return null;
    case 'catalogs':
      // A catalog list or item: the section the user came from when it
      // places the catalog, else «Довідники».
      if (segments.length == 1) return 'catalogs';
      if (origin != null && origin.containsCatalog(segments[1])) {
        return origin.code;
      }
      return 'catalogs';
    case 'reports':
      if (segments.length == 1) return 'reporting';
      return _sectionOfReport(
        segments[1],
        uri.queryParameters,
        sections,
        origin,
      );
    default:
      return _sectionOfScreen(uri, sections, origin);
  }
}

/// The section of a special screen (`/hr/staffing`, `/statements`, `/vat`,
/// `/regforms?module=vat`): the one whose processor opens it
/// (`SectionItem.route`), preferring the section the user came from. Without it
/// the menu would keep the section of the previous page («Кадри» not
/// highlighted on the personnel screens).
///
/// A processor opens the screen if its route has the location's path and every
/// parameter of the route's query has the same value in the location
/// (`/vat?tab=sea` opens `/vat?tab=sea&period=…`). A processor with more such
/// parameters is a closer match (`/regforms?module=vat` over `/regforms`). A
/// location that no processor opens this way (`/vat` itself) goes to the
/// sections whose processors have its path, unless [exact] is set. Then only a
/// shown item that opens it counts (the tabs of `/settings`, whose path many
/// items share).
String? _sectionOfScreen(
  Uri uri,
  List<SectionInfo> sections,
  SectionInfo? origin, {
  bool exact = false,
}) {
  final candidates = [
    ?origin,
    for (final s in sections)
      if (s.visible) s,
  ];
  // How closely the processors of [s] that open the location match: the largest
  // number of matched parameters, or `null` if none opens it.
  int? closeness(SectionInfo s) {
    int? best;
    for (final i in s.items) {
      if (exact && !i.visible) continue;
      final route = i.kind == MenuItemKind.processor ? i.route : null;
      final target = route == null ? null : Uri.tryParse(route);
      if (target == null || target.path != uri.path) continue;
      final query = target.queryParameters;
      if (query.entries.any((e) => uri.queryParameters[e.key] != e.value)) {
        continue;
      }
      if (best == null || query.length > best) best = query.length;
    }
    return best;
  }

  int? closest;
  for (final s in candidates) {
    final c = closeness(s);
    if (c != null && (closest == null || c > closest)) closest = c;
  }
  if (closest != null) {
    return candidates.firstWhere((s) => closeness(s) == closest).code;
  }
  if (exact) return null;
  bool hasPath(SectionInfo s) => s.items.any(
    (i) =>
        i.kind == MenuItemKind.processor &&
        i.route != null &&
        Uri.tryParse(i.route!)?.path == uri.path,
  );
  return candidates.where(hasPath).firstOrNull?.code;
}

/// Section of a document form or journal of [type]: the section the user
/// came from when it places the type, else the first one that does.
String? sectionOfDocumentType(
  String type,
  List<SectionInfo> sections, {
  String? from,
}) {
  String? fallback;
  for (final s in sections) {
    if (!s.visible || !s.containsDocument(type)) continue;
    if (s.code == from) return s.code;
    fallback ??= s.code;
  }
  return fallback;
}

String _sectionOfReport(
  String code,
  Map<String, String> query,
  List<SectionInfo> sections,
  SectionInfo? origin,
) {
  bool presetMatches(SectionItem i) =>
      i.params.isNotEmpty &&
      i.params.entries.every((e) => query[e.key] == e.value?.toString());
  bool places(SectionInfo s, bool Function(SectionItem i) test) => s.items.any(
    (i) => i.kind == MenuItemKind.report && i.code == code && test(i),
  );
  // A preset opened from a section page («Відомість 3.1» of «Продаж»).
  if (origin != null && places(origin, presetMatches)) return origin.code;
  final preset = sections
      .where((s) => s.visible && places(s, presetMatches))
      .firstOrNull;
  if (preset != null) return preset.code;
  if (origin != null && origin.containsReport(code)) return origin.code;
  final plain = sections
      .where((s) => s.visible && places(s, (i) => i.params.isEmpty))
      .firstOrNull;
  return plain?.code ?? 'reporting';
}
