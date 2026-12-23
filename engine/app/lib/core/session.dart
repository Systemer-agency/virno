import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'format/formatters.dart';
import 'format/period.dart';
import 'models/models.dart';
import 'providers.dart';
import 'session_epoch.dart';
import 'storage/key_value_store.dart';
import 'ui_prefs.dart';

/// Catalog type code of organizations.
const organizationCatalog = 'organization';

/// The organizations of the session's database; switching databases reads them
/// anew.
final organizationsProvider = FutureProvider<List<CatalogItem>>((ref) async {
  ref.watch(sessionBaseProvider);
  final page = await ref
      .watch(apiProvider)
      .catalogList(type: organizationCatalog, limit: 500);
  return [
    for (final o in page.items)
      if (!o.deletionMark && !o.isGroup) o,
  ];
});

/// The organization id chosen in the top bar (persisted). It may be stale; use
/// [activeOrganizationProvider] for the resolved organization. Switching
/// databases forgets it until the new database restores its own (`ui.prefs`).
final selectedOrganizationIdProvider =
    NotifierProvider<SelectedOrganizationNotifier, String?>(
      SelectedOrganizationNotifier.new,
    );

class SelectedOrganizationNotifier extends Notifier<String?> {
  @override
  String? build() {
    ref.listen(sessionBaseProvider, (previous, next) {
      if (previous != null && previous.isNotEmpty && previous != next) {
        state = null;
      }
    });
    return ref.watch(keyValueStoreProvider).getString(StoreKeys.organization);
  }

  Future<void> select(String id) async {
    await restore(id);
    unawaited(ref.read(uiPrefsApiProvider).set(UiPrefKeys.selectedOrg, id));
  }

  /// Applies an id stored in the database (`ui.prefs`) without writing it back.
  Future<void> restore(String id) async {
    state = id;
    await ref.read(keyValueStoreProvider).setString(StoreKeys.organization, id);
  }
}

/// The selected organization of the session's database, or the first one if
/// nothing (or an organization that no longer exists) is stored. `null` if the
/// database has no organizations.
///
/// Keyed by database ([activeOrganizationOfProvider]): a rebuild of Riverpod
/// keeps the previous value while it loads (`AsyncValue.value`), so the pages
/// would read the previous database's organization from it, and the first calls
/// after «Відкрити» another database would use it and get «Організацію не
/// знайдено». The organization of another database is another provider, which
/// loads with no value.
final activeOrganizationProvider = Provider<AsyncValue<CatalogItem?>>(
  (ref) =>
      ref.watch(activeOrganizationOfProvider(ref.watch(sessionBaseProvider))),
);

/// [activeOrganizationProvider] once known: what an action awaits.
final activeOrganizationFutureProvider = Provider<Future<CatalogItem?>>(
  (ref) => ref.watch(
    activeOrganizationOfProvider(ref.watch(sessionBaseProvider)).future,
  ),
);

/// The active organization of database [base] ([activeOrganizationProvider]).
final activeOrganizationOfProvider = FutureProvider.autoDispose
    .family<CatalogItem?, String>((ref, base) async {
      final orgs = await ref.watch(organizationsProvider.future);
      final id = ref.watch(selectedOrganizationIdProvider);
      for (final o in orgs) {
        if (o.id == id) return o;
      }
      return orgs.isEmpty ? null : orgs.first;
    });

/// Synchronous convenience: active organization id or `null` while loading.
final activeOrgIdProvider = Provider<String?>(
  (ref) => ref.watch(activeOrganizationProvider).value?.id,
);

/// Working period shown in the top bar (persisted).
final workingPeriodProvider = NotifierProvider<WorkingPeriodNotifier, Period>(
  WorkingPeriodNotifier.new,
);

class WorkingPeriodNotifier extends Notifier<Period> {
  /// Clock used for the default period; overridable in tests.
  static DateTime Function() now = DateTime.now;

  @override
  Period build() {
    final saved = Period.tryParse(
      ref.watch(keyValueStoreProvider).getString(StoreKeys.period),
    );
    return saved ?? Period.ofDate(now());
  }

  /// The session ([sessionEpochProvider]) in which a period was chosen ([set]);
  /// `null` if none was.
  int? _chosenIn;

  /// A period chosen in the top bar, by the month in the address of a page
  /// (`shell/month_of_address.dart`) or by a step of a page: it is applied,
  /// written to the browser and the database, and for the rest of the session
  /// it wins over the period stored in the database ([restore]).
  Future<void> set(Period period) async {
    _chosenIn = ref.read(sessionEpochProvider);
    await _apply(period);
    unawaited(
      ref
          .read(uiPrefsApiProvider)
          .set(UiPrefKeys.workingPeriod, period.toString()),
    );
  }

  /// Applies a period stored in the database without writing it back, unless a
  /// period was already chosen in this session ([set]). The stored one was read
  /// before that choice reached the database (the preferences of the database
  /// arrive after the first frame, after a login), so it is older, and the
  /// month from the address of a page the accountant opened stays. Another
  /// session (a login, another database, a reset) starts from the stored one
  /// again.
  Future<void> restore(Period period) async {
    if (_chosenIn == ref.read(sessionEpochProvider)) return;
    await _apply(period);
  }

  Future<void> _apply(Period period) async {
    state = period;
    await ref
        .read(keyValueStoreProvider)
        .setString(StoreKeys.period, period.toString());
  }

  Future<void> next() => set(state.next());
  Future<void> previous() => set(state.previous());
}

/// The server's business date (`system.info.today`, `YYYY-MM-DD`), which dates
/// new documents. Until `system.info.get` answers (or with an older server), it
/// is the local date.
final businessTodayProvider = Provider<String>(
  (ref) =>
      ref.watch(systemInfoProvider).value?.today ??
      Fmt.iso(WorkingPeriodNotifier.now()),
);

/// How often the client looks at the clock for a new day ([newDayProvider]).
Duration dayCheckInterval = const Duration(minutes: 1);

/// Reads the organizations and the business date again when the day changes
/// while the client is open, and the organizations when the server's business
/// date changes. The card of an organization shows today's tax status, so a
/// «Податковий статус» document dated tomorrow switches the card, the sections
/// and the list of reports at midnight without any action. The shell keeps it
/// alive.
final newDayProvider = Provider<void>((ref) {
  var day = Fmt.iso(WorkingPeriodNotifier.now());
  final timer = Timer.periodic(dayCheckInterval, (_) {
    final now = Fmt.iso(WorkingPeriodNotifier.now());
    if (now == day) return;
    day = now;
    ref
      ..invalidate(systemInfoProvider)
      ..invalidate(organizationsProvider);
  });
  ref.onDispose(timer.cancel);
  ref.listen(systemInfoProvider.select((info) => info.value?.today), (
    previous,
    next,
  ) {
    if (previous != null && next != null && previous != next) {
      ref.invalidate(organizationsProvider);
    }
  });
});

/// The document a form was closed with: the form reports it right before
/// `context.pop(doc)`, and the journal that opened the form takes it and puts
/// the cursor on it (or explains that it is outside the filter).
///
/// The `push` future alone is not enough: after the first save, a new
/// document's form replaces its route (`context.replace`, so that the URL names
/// the saved document), and go_router then never completes the future of the
/// original `push`.
final closedDocumentProvider =
    NotifierProvider<ClosedDocumentNotifier, Document?>(
      ClosedDocumentNotifier.new,
    );

class ClosedDocumentNotifier extends Notifier<Document?> {
  @override
  Document? build() => null;

  /// Called by the form when it closes; `null` for a new document that was
  /// never saved.
  void report(Document? doc) => state = doc;

  /// Returns the reported document and forgets it.
  Document? take() {
    final doc = state;
    if (doc != null) state = null;
    return doc;
  }
}
