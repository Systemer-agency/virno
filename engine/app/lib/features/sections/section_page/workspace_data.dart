import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session_epoch.dart';
import '../sections_provider.dart';

/// What the counters of a workplace are counted for: the organization,
/// the section, the working period (`YYYY-MM`) and the codes of the heavy
/// signals of the section, joined with `,` ([workspaceKey]).
typedef WorkspaceKey = ({
  String org,
  String section,
  String period,
  String heavy,
});

/// The [WorkspaceKey] of [section] for [org] and [period].
WorkspaceKey workspaceKey({
  required String org,
  required SectionInfo section,
  required String period,
}) => (
  org: org,
  section: section.code,
  period: period,
  heavy: [
    for (final s in workspaceSignals(section))
      if (s.cost == SignalCost.heavy) s.code,
  ].join(','),
);

/// The «Потребує уваги» signals of [section], in the order the menu declares
/// them (`workspace.signals` of `meta.sections`): the core's «Непроведені
/// документи» in every section with journals, plus those of its modules. A
/// hidden section («Показати всі розділи») has none.
List<SignalInfo> workspaceSignals(SectionInfo section) =>
    section.visible ? section.workspace?.signals ?? const [] : const [];

/// A workplace's counted signals ([WorkspaceKey]). The light ones come first
/// (`review.signal.list {cost: LIGHT}`), so their tiles get the numbers
/// immediately; then the heavy ones come in a separate call (`signals`), their
/// tiles each waiting for its number ([SectionSignals.counting]). A failed
/// signal goes into [SectionSignals.failed] and the others are still counted.
/// Kept for the session: back in a section, the page shows the last numbers
/// immediately and asks the server again in the background. It follows role
/// changes; documents changed elsewhere are followed by the page that shows
/// them ([refreshLight]): a page under an open document does not ask.
final sectionSignalsProvider = AsyncNotifierProvider.autoDispose
    .family<SectionSignalsNotifier, SectionSignals, WorkspaceKey>(
      SectionSignalsNotifier.new,
    );

class SectionSignalsNotifier extends AsyncNotifier<SectionSignals> {
  SectionSignalsNotifier(this._key);

  final WorkspaceKey _key;

  /// The run of the heavy signals that may lay its numbers over the state:
  /// a later build starts a new one.
  int _heavyRun = 0;

  List<String> get _heavy =>
      _key.heavy.isEmpty ? const [] : _key.heavy.split(',');

  @override
  Future<SectionSignals> build() async {
    // Kept for the session only, so the next user never sees these counters.
    keepForSession(ref);
    // Reloads when the roles change, because the server counts only what the
    // user may see.
    reloadOnChanges(ref, (_) => false);
    final run = ++_heavyRun;
    // The previously shown heavy numbers stay on their tiles while they are
    // recounted (Ctrl+Shift+F5).
    final before = state.value?.only(_heavy) ?? const SectionSignals();
    final light = await _fetch(lightOnly: true);
    final heavy = _heavy;
    if (heavy.isEmpty) return light;
    unawaited(_countHeavy(run, heavy));
    return before.merge(light).countingAlso(heavy);
  }

  /// Counts the heavy signals after the light ones are on screen, in one call
  /// for all of them, merged into the numbers; if the call fails, each of their
  /// tiles fails, with «Повторити».
  Future<void> _countHeavy(int run, List<String> codes) async {
    try {
      await future;
    } on Object catch (_) {
      // The light call failed: the block shows its error itself.
      return;
    }
    if (!ref.mounted || run != _heavyRun) return;
    SectionSignals next;
    try {
      next = await _fetch(only: codes);
    } on Object catch (_) {
      if (!ref.mounted || run != _heavyRun) return;
      final now = state.value ?? const SectionSignals();
      state = AsyncData(now.failing(codes, heavyFailed));
      return;
    }
    if (!ref.mounted || run != _heavyRun) return;
    state = AsyncData(
      (state.value ?? const SectionSignals()).answered(codes, next),
    );
  }

  /// Recounts the light signals and merges them into the numbers shown, after a
  /// section document was written (the heavy ones are counted only when the
  /// page opens and by «Оновити»).
  Future<void> refreshLight() => _update(() => _fetch(lightOnly: true));

  /// Counts [code] alone again («Повторити» of a failed tile).
  Future<void> retry(String code) => _update(() => _fetch(only: [code]));

  /// Recounts all signals, including the heavy ones (Ctrl+Shift+F5); the
  /// numbers stay on screen while they are counted.
  void refreshAll() => ref.invalidateSelf();

  Future<void> _update(Future<SectionSignals> Function() load) async {
    final before = state.value;
    try {
      final next = await load();
      if (!ref.mounted) return;
      // Merged into the numbers shown now, not those from the start, because
      // the heavy ones may have arrived meanwhile.
      state = AsyncData((state.value ?? const SectionSignals()).merge(next));
    } on Object catch (e, s) {
      if (!ref.mounted) return;
      // The numbers shown stay; if there are none, the failure belongs to the
      // block.
      if (before == null) state = AsyncError(e, s);
    }
  }

  Future<SectionSignals> _fetch({
    List<String>? only,
    bool lightOnly = false,
  }) async {
    final answer = await ref.read(rpcProvider).call('review.signal.list', {
      'org': _key.org,
      'section': _key.section,
      'period': _key.period,
      'signals': ?only,
      if (lightOnly) 'cost': SignalCostAsked.light.wire,
    });
    return SectionSignals.fromJson(asJsonMap(answer, 'review.signal.list'));
  }
}

/// The reason on the tile of a heavy signal whose call failed.
const heavyFailed = 'Не вдалося порахувати: сервер не відповів. Повторіть';

/// What the search of a section looks for among the documents: the
/// organization, the types of the section (joined with `,`) and the text.
typedef SectionDocSearch = ({String org, String types, String query});

/// How many documents the search of a section shows.
const sectionSearchDocLimit = 5;

/// Up to [sectionSearchDocLimit] documents of the section whose number or
/// counterparty matches the text (`doc.list {types, search}`; the server
/// searches), newest first, excluding those marked for deletion.
final sectionDocSearchProvider = FutureProvider.autoDispose
    .family<List<DocListItem>, SectionDocSearch>((ref, key) async {
      if (key.query.trim().isEmpty || key.types.isEmpty) return const [];
      final types = await viewableDocumentTypes(ref, key.types.split(','));
      if (types.isEmpty) return const [];
      final page = await ref
          .watch(apiProvider)
          .docList(
            org: key.org,
            types: types,
            search: key.query.trim(),
            includeDeleted: false,
            limit: sectionSearchDocLimit,
            ascending: false,
          );
      return page.items;
    });

/// A pause before the light counters are requested again after a change: the
/// changes from one save (a document, its postings, its registers) arrive
/// together and are counted once.
const signalsRefreshPause = Duration(seconds: 1);

/// Whether the workplace counters follow a server change: any change that may
/// alter the books ([ChangeNotification.mayChangeBooks]), such as a document, a
/// month closing, a period lock, or anything else a closing or a check reads.
/// For example, a rate entered for a date in a closed month makes «Потребує
/// перезакриття» count it.
bool signalsFollow(ChangeNotification c) => c.mayChangeBooks;

int _changes = 0;

/// Yields a new number on every server change that the counters follow
/// ([signalsFollow]) and on a role change. A section page listens to it and
/// requests its light counters again ([SectionSignalsNotifier.refreshLight]),
/// after a pause and only while it is shown.
final workspaceChangesProvider = Provider.autoDispose<int>((ref) {
  reloadOnChanges(ref, signalsFollow);
  return ++_changes;
});
