import 'dart:async';

import 'package:flutter/foundation.dart' show immutable;
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api/artifacts.dart';
import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../shell/routes.dart';
import '../sections/sections_provider.dart';
import '../../core/session_epoch.dart';

/// Key of the dashboard providers: organization and working period.
typedef DashboardKey = ({String org, Period period});

/// A change that the dashboard figures follow: a document, a month closing or a
/// period lock.
bool dashboardChanged(ChangeNotification c) =>
    c.isDocument ||
    c.kind == AuditEntity.closing ||
    c.kind == AuditEntity.period;

// --- unposted documents ----------------------------------------------------

/// How many unposted documents the dashboard lists (the total is shown,
/// «Усі (N) →» opens the journal).
const unpostedPreviewLimit = 8;

/// The document types whose drafts await posting: the postable, non-system
/// types among those the user may view. The server rejects a filter by a type
/// the user cannot view, so the dashboard asks only for viewable ones
/// ([viewableDocumentTypes]). A type that is never posted (`postable: false`,
/// like «Рахунок покупцю», as in BAS) stays a draft for good and does not count
/// as an unposted document. `null` means every type is postable and viewable,
/// or the metadata is unavailable: no filter is applied (the server lists only
/// the types the user may view). An empty list means the user may view none of
/// them, so there is nothing to request.
Future<List<String>?> postableDocTypes(Ref ref) async {
  final List<DocumentTypeMeta> all;
  try {
    all = await ref.watch(documentTypesProvider.future);
  } on Object {
    return null;
  }
  final postable = [
    for (final t in all)
      if (t.postable && !t.system) t.code,
  ];
  if (postable.isEmpty) return null;
  final viewable = await viewableDocumentTypes(ref, postable);
  return viewable.length == all.length ? null : viewable;
}

/// No document to ask for: the user views none of the postable types.
const _noDocs = Paged<DocListItem>(items: [], total: 0);

/// Draft documents dated within the working period (of the types that are
/// posted: [postableDocTypes]).
final unpostedDocsProvider = FutureProvider.autoDispose
    .family<Paged<DocListItem>, DashboardKey>((ref, key) async {
      keepForSession(ref);
      reloadOnChanges(ref, dashboardChanged);
      final types = await postableDocTypes(ref);
      if (types != null && types.isEmpty) return _noDocs;
      return ref
          .watch(apiProvider)
          .docList(
            org: key.org,
            types: types,
            from: key.period.fromIso,
            to: key.period.toIso,
            status: DocStatus.draft,
            limit: unpostedPreviewLimit,
          );
    });

/// Drafts dated outside the working period: [before] of them earlier than
/// the period (the earliest dated [earliest]) and [after] later than it (the
/// latest dated [latest]).
class OutsideDrafts {
  const OutsideDrafts({
    required this.period,
    this.before = 0,
    this.after = 0,
    this.earliest,
    this.latest,
  });

  final Period period;
  final int before;
  final int after;
  final String? earliest;
  final String? latest;

  int get count => before + after;

  /// Exactly the drafts counted in [before]: from the earliest one to the
  /// day before the period. `null` when there are none.
  ({String from, String to})? get beforeRange => before > 0
      ? (
          from: earliest ?? shiftIsoDate(period.fromIso, -1),
          to: shiftIsoDate(period.fromIso, -1),
        )
      : null;

  /// Exactly the drafts counted in [after]: from the day after the period
  /// to the latest one. `null` when there are none.
  ({String from, String to})? get afterRange => after > 0
      ? (
          from: shiftIsoDate(period.toIso, 1),
          to: latest ?? shiftIsoDate(period.toIso, 1),
        )
      : null;
}

/// `YYYY-MM-DD` shifted by [days].
String shiftIsoDate(String iso, int days) {
  final d = Fmt.parseIso(iso)!;
  return Fmt.iso(DateTime(d.year, d.month, d.day + days));
}

/// Drafts before and after the working period («Поза робочим періодом: N
/// чернеток»), e.g. today's documents in a demo database whose working period
/// is the closed demo year. Uses two `doc.list` calls with one row each: the
/// earliest draft before the period and the latest after it. The journal links
/// use the same bounds, because a single range from the earliest draft to the
/// period's end would also list the period's drafts.
final draftsOutsidePeriodProvider = FutureProvider.autoDispose
    .family<OutsideDrafts, DashboardKey>((ref, key) async {
      keepForSession(ref);
      reloadOnChanges(ref, dashboardChanged);
      final types = await postableDocTypes(ref);
      if (types != null && types.isEmpty) {
        return OutsideDrafts(period: key.period);
      }
      final api = ref.watch(apiProvider);
      final (before, after) = await (
        api.docList(
          org: key.org,
          types: types,
          to: shiftIsoDate(key.period.fromIso, -1),
          status: DocStatus.draft,
          limit: 1,
          ascending: true,
        ),
        api.docList(
          org: key.org,
          types: types,
          from: shiftIsoDate(key.period.toIso, 1),
          status: DocStatus.draft,
          limit: 1,
          ascending: false,
        ),
      ).wait;
      return OutsideDrafts(
        period: key.period,
        before: before.total,
        after: after.total,
        earliest: before.items.firstOrNull?.date,
        latest: after.items.firstOrNull?.date,
      );
    });

/// `чернетка` / `чернетки` / `чернеток` for [n].
String draftsWord(int n) {
  final mod100 = n % 100;
  final mod10 = n % 10;
  if (mod100 >= 11 && mod100 <= 14) return 'чернеток';
  if (mod10 == 1) return 'чернетка';
  if (mod10 >= 2 && mod10 <= 4) return 'чернетки';
  return 'чернеток';
}

/// Journal location with a one-off filter (`?status=…&from=…&to=…`).
String journalLocation({DocStatus? status, String? from, String? to}) => Uri(
  path: AppRoutes.documents,
  queryParameters: {
    if (status != null) 'status': status.name,
    'from': ?from,
    'to': ?to,
  },
).toString();

// --- period lock -----------------------------------------------------------

/// `period.lock.get`: date up to which the organization's data is locked,
/// `null` when no lock is set.
final periodLockProvider = FutureProvider.autoDispose.family<String?, String>((
  ref,
  org,
) async {
  keepForSession(ref);
  reloadOnChanges(ref, dashboardChanged);
  final r = JsonReader(
    asJsonMap(
      await ref.watch(rpcProvider).call('period.lock.get', {'org': org}),
      'period.lock.get',
    ),
  );
  final lock = r.optString('lockDate');
  return lock == null || lock.isEmpty ? null : lock;
});

// --- key balances ----------------------------------------------------------

/// The accounts of «Ключові залишки»: their codes name the tiles and the
/// drill-down into the trial balance. The balances themselves (expanded by
/// analytics, the money on 30 + 31, the balance of 00) come from the server
/// (`report.keyBalance.list`); the client only shows them.
///
/// Advances are kept on separate accounts (Інструкція до Плану рахунків, наказ
/// Мінфіну № 291): received advances on the credit of 681 «Розрахунки за
/// авансами одержаними», issued ones on the debit of 371 «Розрахунки за
/// виданими авансами».
abstract final class KeyAccounts {
  static const cash = '30';
  static const bank = '31';
  static const customers = '36';
  static const suppliers = '63';
  static const advancesReceived = '681';
  static const advancesIssued = '371';

  /// «Допоміжний рахунок (введення залишків)»: its balance is
  /// [KeyBalances.opening]; the warning links its trial balance.
  static const opening = '00';
}

/// A key account's balance at the date, as the server returns it: the expanded
/// debit and credit balances (each a decimal string).
@immutable
class KeyBalance {
  const KeyBalance({
    required this.account,
    required this.debit,
    required this.credit,
  });

  factory KeyBalance.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return KeyBalance(
      account: r.stringOr('account', ''),
      debit: r.stringOr('debit', '0'),
      credit: r.stringOr('credit', '0'),
    );
  }

  final String account;

  /// Expanded debit balance (e.g. receivables on 36).
  final String debit;

  /// Expanded credit balance (e.g. advances received on 681).
  final String credit;
}

/// `report.keyBalance.list {org, date}`: the key accounts at [date], the money
/// (30 + 31) and the balance of 00 (debit positive), all computed by the
/// server.
@immutable
class KeyBalances {
  const KeyBalances({
    required this.date,
    required this.accounts,
    required this.money,
    required this.opening,
    this.openingNote,
  });

  factory KeyBalances.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return KeyBalances(
      date: r.stringOr('date', ''),
      accounts: {
        for (final a in r.mapList('accounts'))
          if (KeyBalance.fromJson(a) case final b) b.account: b,
      },
      money: r.stringOr('money', '0'),
      opening: r.stringOr('opening', '0'),
      openingNote: r.optString('openingNote'),
    );
  }

  final String date;
  final Map<String, KeyBalance> accounts;

  /// Money: the balance of the cash desk and the bank accounts (30 + 31).
  final String money;

  /// The balance of 00 «Допоміжний рахунок (введення залишків)», debit
  /// positive: opening balances created unbalanced («Створити все одно» of
  /// the setup wizard) leave it non-zero.
  final String opening;

  /// The warning about unbalanced opening balances, worded for the
  /// organization's kind (a legal entity is told about 00 and about capital);
  /// `null` if they are balanced.
  final String? openingNote;

  KeyBalance? operator [](String account) => accounts[account];
}

/// The method of «Ключові залишки».
const keyBalanceMethod = 'report.keyBalance.list';

/// «Ключові залишки» of the organization at the end of the working period: one
/// `report.keyBalance.list` (a per-database artifact). After the figures change
/// ([dashboardChanged]), it asks again immediately, and the changes within
/// [followDelay] after that make one more request when the delay ends
/// ([followChanges]), with `ifNoneMatch` of the previous response:
/// `notModified` keeps the value as is, and nothing is redrawn.
final keyBalancesProvider = AsyncNotifierProvider.autoDispose
    .family<KeyBalancesNotifier, KeyBalances, DashboardKey>(
      KeyBalancesNotifier.new,
    );

class KeyBalancesNotifier extends AsyncNotifier<KeyBalances> {
  KeyBalancesNotifier(this.key);

  /// The window after a change: the balances are requested at once, and the
  /// changes within the window make one more request when it ends.
  static const followDelay = Duration(seconds: 1);

  final DashboardKey key;

  /// The answer shown and its `etag`.
  (String, KeyBalances)? _kept;

  @override
  Future<KeyBalances> build() {
    keepForSession(ref);
    followChanges(
      ref,
      dashboardChanged,
      () => unawaited(_follow()),
      delay: followDelay,
    );
    return _read();
  }

  Future<KeyBalances> _read() async {
    final kept = _kept;
    final answer = await readArtifact(
      ref.read(rpcProvider),
      keyBalanceMethod,
      params: {'org': key.org, 'date': key.period.toIso},
      etag: kept?.$1,
    );
    if (answer.notModified && kept != null && kept.$1 == answer.etag) {
      return kept.$2;
    }
    if (answer.notModified) {
      _kept = null;
      return _read();
    }
    final value = KeyBalances.fromJson(
      asJsonMap(answer.value, keyBalanceMethod),
    );
    _kept = (answer.etag, value);
    return value;
  }

  /// Called when «Робочий стіл» is opened again with the figures it kept: one
  /// conditional read, so what the user posted elsewhere in the meantime shows
  /// immediately, not at the next poll (`notModified`: nothing is redrawn).
  Future<void> refresh() => _follow();

  Future<void> _follow() async {
    if (!ref.mounted) return;
    try {
      final next = await _read();
      if (!ref.mounted || identical(next, state.value)) return;
      state = AsyncData(next);
    } on Object catch (e, st) {
      // The figures shown may be out of date, so the card shows why and offers
      // «Повторити».
      if (ref.mounted) state = AsyncError<KeyBalances>(e, st);
    }
  }
}
