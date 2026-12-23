import 'format/currency.dart';

import 'dart:async';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart' show ProviderBase;
import 'package:http/http.dart' as http;

import 'api/artifacts.dart';
import 'api/ledger_api.dart';
import 'json.dart';
import 'reload_on_changes.dart';
import 'config/server_config.dart';
import 'diagnostics/client_diagnostics.dart';
import 'local_backend/local_backend.dart';
import 'models/models.dart';
import 'rpc/change_poller.dart';
import 'rpc/page_exit.dart';
import 'rpc/local_token.dart';
import 'rpc/rpc_client.dart';
import 'rpc/session_token.dart';
import 'rpc/user_input.dart';
import 'storage/artifact_store.dart';
import 'storage/key_value_store.dart';

/// Persistent preferences. Overridden in `main()` with a
/// [SharedPreferencesStore]; tests use the in-memory default.
final keyValueStoreProvider = Provider<KeyValueStore>(
  (ref) => MemoryKeyValueStore(),
);

/// Base URL of `ledgerd` (settable in «Налаштування»).
final serverUrlProvider = NotifierProvider<ServerUrlNotifier, Uri>(
  ServerUrlNotifier.new,
);

class ServerUrlNotifier extends Notifier<Uri> {
  @override
  Uri build() {
    // The embedded client always talks to the server that served it.
    final origin = ServerConfig.embeddedOrigin;
    if (origin != null) return origin;
    final saved = ref
        .watch(keyValueStoreProvider)
        .getString(StoreKeys.serverUrl);
    if (saved != null) {
      final parsed = ServerConfig.tryParse(saved);
      if (parsed != null) return parsed;
    }
    final local = ref.watch(localBackendProvider)?.running;
    if (local != null) return local.url;
    return ServerConfig.initial;
  }

  /// Validates, persists and applies a new URL. Returns an error message or
  /// `null` on success.
  Future<String?> set(String input) async {
    final error = ServerConfig.validate(input);
    if (error != null) return error;
    final uri = ServerConfig.tryParse(input)!;
    await ref
        .read(keyValueStoreProvider)
        .setString(StoreKeys.serverUrl, uri.toString());
    state = uri;
    return null;
  }

  /// Forgets the saved URL and returns to the local server of a desktop build
  /// (starting it now if it is not running), or to the `--dart-define` or
  /// default URL. Returns an error message if the local server did not start.
  Future<String?> reset() async {
    await ref.read(keyValueStoreProvider).remove(StoreKeys.serverUrl);
    final local = ref.read(localBackendProvider);
    if (local != null) {
      switch (await local.ensureStarted()) {
        case LocalBackendRunning(:final url):
          state = url;
          return null;
        case LocalBackendFailed(:final reason):
          state = ServerConfig.initial;
          return reason;
      }
    }
    state = ServerConfig.initial;
    return null;
  }
}

final httpClientProvider = Provider<http.Client>((ref) {
  final client = http.Client();
  ref.onDispose(client.close);
  return client;
});

/// The session token sent with every call, for the server the client talks to.
/// A different address starts without one, so a token never goes to a server
/// that did not issue it.
final sessionTokenProvider = Provider<SessionToken>((ref) {
  ref.watch(serverUrlProvider);
  return SessionToken();
});

/// The database of this window's session ([SessionToken.baseOf]). It changes at
/// the same moment as the token, before the first call of the new session, so
/// what belongs to one database is keyed by it (`core/session.dart`: the active
/// organization).
final sessionBaseProvider = NotifierProvider<SessionBase, String>(
  SessionBase.new,
);

class SessionBase extends Notifier<String> {
  @override
  String build() {
    final token = ref.watch(sessionTokenProvider);
    void changed() {
      if (ref.mounted) state = SessionToken.baseOf(token.value);
    }

    token.addListener(changed);
    ref.onDispose(() => token.removeListener(changed));
    return SessionToken.baseOf(token.value);
  }
}

/// What the client remembers for bug reports (calls, errors, the open
/// page). Tests override it with their own instance.
final clientDiagnosticsProvider = Provider<ClientDiagnostics>(
  (ref) => ClientDiagnostics.instance,
);

/// The user's calls that succeeded, as their responses arrive
/// ([ClientDiagnostics.succeeded]): how a module follows what the user does,
/// without the rest of the diagnostics.
final succeededCallsProvider = Provider<Stream<RpcCallDone>>(
  (ref) => ref.watch(clientDiagnosticsProvider).succeeded,
);

/// When the user last used the keyboard or the mouse: calls made without them
/// are background calls, which do not keep the session alive. `main` installs
/// it; tests override it with their own.
final userInputClockProvider = Provider<UserInputClock>(
  (ref) => UserInputClock.instance,
);

/// Signals that the web client's page is going away (`page_exit.dart`). Tests
/// override it with their own.
final pageExitProvider = Provider<PageExitSource>(
  (ref) => const BrowserPageExit(),
);

/// The local client access token this client sends
/// (`core/rpc/local_token.dart`). The desktop window sends the token of the
/// local `ledgerd` it started, while it talks to that server (never to a remote
/// one). The embedded web client sends the one of the address the program
/// opened it with, kept in the storage of the origin. Otherwise there is none.
final localTokenProvider = Provider<String?>((ref) {
  final server = ref.watch(serverUrlProvider);
  final local = ref.watch(localBackendProvider)?.running;
  if (local != null) return local.url == server ? local.localToken : null;
  if (!ServerConfig.embedded) return null;
  return pageLocalToken ??
      validLocalToken(
        ref.watch(keyValueStoreProvider).getString(StoreKeys.localToken),
      );
});

/// JSON-RPC transport. Tests override it with `FakeRpc`.
final rpcProvider = Provider<Rpc>((ref) {
  final token = ref.watch(sessionTokenProvider);
  final input = ref.watch(userInputClockProvider);
  final local = ref.watch(localTokenProvider);
  return HttpRpcClient(
    endpoint: ServerConfig.rpcUri(ref.watch(serverUrlProvider)),
    client: ref.watch(httpClientProvider),
    tokenOf: () => token.value,
    localToken: local,
    diagnostics: ref.watch(clientDiagnosticsProvider),
    backgroundOf: () => input.isBackground,
  );
});

final apiProvider = Provider<LedgerApi>(
  (ref) => LedgerApi(ref.watch(rpcProvider)),
);

/// Whether the poller stops when the OS hides the app (a native client);
/// the web slows down instead. Tests override it.
final pollStopsWhenHiddenProvider = Provider<bool>((ref) => !kIsWeb);

/// Polls `changes.since` every 3 s in front and every 30 s in the background;
/// also calls `presence.set`.
final changePollerProvider = Provider<ChangePoller>((ref) {
  final token = ref.watch(sessionTokenProvider);
  final poller = ChangePoller(
    rpc: ref.watch(rpcProvider),
    tokenOf: () => token.value,
  );
  final web = !ref.watch(pollStopsWhenHiddenProvider);
  final binding = WidgetsBinding.instance;
  poller.pace = pollPaceOf(binding.lifecycleState, web: web);
  final lifecycle = _PaceObserver((s) => poller.pace = pollPaceOf(s, web: web));
  binding.addObserver(lifecycle);
  // A new session (login, another database, logout) makes it poll with that
  // session immediately.
  void sessionChanged() => poller.sessionChanged();
  token.addListener(sessionChanged);
  // A closed tab or browser is not «Також відкрито» for the others.
  final stopWatching = ref
      .watch(pageExitProvider)
      .watch(onExit: poller.pageExit, onReturn: poller.pageReturned);
  poller.start();
  ref.onDispose(() {
    stopWatching();
    binding.removeObserver(lifecycle);
    token.removeListener(sessionChanged);
    unawaited(poller.dispose());
  });
  return poller;
});

class _PaceObserver with WidgetsBindingObserver {
  _PaceObserver(this._onState);

  final void Function(AppLifecycleState state) _onState;

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) => _onState(state);
}

/// The database's changes; `"*"` means all of it (a reset, a restore, a cursor
/// the feed no longer has).
final changesProvider = StreamProvider<ChangeNotification>(
  (ref) => ref.watch(changePollerProvider).changes,
);

/// Who else has an object open this window watches.
final presenceProvider = StreamProvider<PresenceNotice>(
  (ref) => ref.watch(changePollerProvider).presence,
);

final liveStatusProvider = StreamProvider<LiveStatus>((ref) async* {
  final poller = ref.watch(changePollerProvider);
  yield poller.status;
  yield* poller.statusChanges;
});

/// «Сервер міг змінитися»: another build, or the first answer after
/// the server could not be reached.
final serverChangesProvider = StreamProvider<ServerChange>(
  (ref) => ref.watch(changePollerProvider).serverChanges,
);

/// The server's `metaHash` from the poll (it reflects the build and the rights
/// of this session): the first one known and then every new one.
final metaHashProvider = StreamProvider<String>((ref) async* {
  final poller = ref.watch(changePollerProvider);
  if (poller.metaHash case final h?) yield h;
  yield* poller.metaHashes;
});

/// The server build from the poll (`version build`).
final serverBuildProvider = StreamProvider<String>((ref) async* {
  final poller = ref.watch(changePollerProvider);
  if (poller.build case final b?) yield b;
  yield* poller.builds;
});

/// The call retries that the transport reports (`st-client-rid`).
final rpcRetriesProvider = StreamProvider<RpcRetryState>((ref) {
  final rpc = ref.watch(rpcProvider);
  return rpc is RetryTransport
      ? (rpc as RetryTransport).retries
      : const Stream<RpcRetryState>.empty();
});

/// «Чекаємо на завершення операції іншого користувача…»: a call of this window
/// has waited over 2 s for the database, which is busy with another operation
/// (1009), and the client is retrying it. The retry states carry no start time
/// of the call, so the 2 s count from its first 1009, which a call gets only
/// after the server's write queue has held it for its whole limit. The poll
/// itself does not count.
final waitingForOthersProvider = NotifierProvider<WaitingForOthers, bool>(
  WaitingForOthers.new,
);

class WaitingForOthers extends Notifier<bool> {
  /// A wait shorter than this is not worth a word.
  static const shownAfter = Duration(seconds: 2);

  /// The poller's calls, which the user is not waiting for.
  static const _quiet = {'changes.since', 'presence.set'};

  /// The calls repeated after 1009 (by `requestId`), and whether each has
  /// waited long enough.
  final _waiting = <String, bool>{};
  final _timers = <String, Timer>{};

  @override
  bool build() {
    ref.listen(rpcRetriesProvider, (_, next) {
      if (next.value case final r?) _on(r);
    });
    ref.onDispose(() {
      for (final t in _timers.values) {
        t.cancel();
      }
    });
    return false;
  }

  void _on(RpcRetryState r) {
    if (_quiet.contains(r.method)) return;
    final id = r.requestId;
    if (r.done || !r.busy) {
      _timers.remove(id)?.cancel();
      _waiting.remove(id);
    } else if (!_waiting.containsKey(id)) {
      _waiting[id] = false;
      _timers[id] = Timer(shownAfter, () {
        _timers.remove(id);
        if (_waiting.containsKey(id)) _waiting[id] = true;
        _update();
      });
    }
    _update();
  }

  void _update() {
    if (!ref.mounted) return;
    state = _waiting.values.any((due) => due);
  }
}

/// «База оновлюється після оновлення програми…»: a call of this window is being
/// retried because its database is being upgraded after a program update (1009
/// `UPGRADING`; the server upgrades the databases in the background after it
/// starts). It is shown immediately, because the wait is minutes, not seconds.
/// The poll itself does not count.
final waitingForUpgradeProvider = NotifierProvider<WaitingForUpgrade, bool>(
  WaitingForUpgrade.new,
);

class WaitingForUpgrade extends Notifier<bool> {
  /// The calls repeated after 1009 `UPGRADING` (by `requestId`).
  final _waiting = <String>{};

  @override
  bool build() {
    ref.listen(rpcRetriesProvider, (_, next) {
      if (next.value case final r?) _on(r);
    });
    return false;
  }

  void _on(RpcRetryState r) {
    if (WaitingForOthers._quiet.contains(r.method)) return;
    if (r.done || !r.upgrading) {
      _waiting.remove(r.requestId);
    } else {
      _waiting.add(r.requestId);
    }
    if (ref.mounted) state = _waiting.isNotEmpty;
  }
}

/// Remembers the providers whose last load failed and reloads them on «сервер
/// міг змінитися» (`AppShell`): a failed request shows its error with
/// «Повторити» and is not retried silently, but it is asked again once the
/// server answers again (or another build answers).
final class FailedRequests extends ProviderObserver {
  FailedRequests();

  /// The app-wide instance (`runOblik`, `pumpApp`).
  static final instance = FailedRequests();

  final _failed = <ProviderContainer, Set<ProviderBase<Object?>>>{};

  @override
  void providerDidFail(
    ProviderObserverContext context,
    Object error,
    StackTrace stackTrace,
  ) => (_failed[context.container] ??= {}).add(context.provider);

  @override
  void didUpdateProvider(
    ProviderObserverContext context,
    Object? previousValue,
    Object? newValue,
  ) {
    if (newValue is AsyncError) return;
    _failed[context.container]?.remove(context.provider);
  }

  @override
  void didDisposeProvider(ProviderObserverContext context) =>
      _failed[context.container]?.remove(context.provider);

  @override
  void didDisposeProviderContainer(ProviderContainer container) =>
      _failed.remove(container);

  /// The providers of [container] whose last load failed.
  Set<ProviderBase<Object?>> failedIn(ProviderContainer container) =>
      Set.unmodifiable(_failed[container] ?? const {});

  /// Reloads every failed provider of [container].
  void reload(ProviderContainer container) {
    final failed = _failed.remove(container);
    for (final p in failed ?? const <ProviderBase<Object?>>{}) {
      container.invalidate(p);
    }
  }
}

// --- metadata: artifacts of the server ----------------------------------

/// The artifacts of the server kept between sessions (the metadata of the
/// build): `runOblik` overrides it with the store of the platform (IndexedDB, a
/// file); tests use memory.
final artifactStoreProvider = Provider<ArtifactStore>(
  (ref) => MemoryArtifactStore(),
);

/// The artifacts read in this window with their `etag`s (`meta.accounts`,
/// `report.keyBalance.list` …), so that the next read asks with `ifNoneMatch`.
final sessionArtifactsProvider = Provider<SessionArtifacts>(
  (ref) => SessionArtifacts(),
);

/// The `metaHash` under which the metadata of this window is read, and the
/// model last read with its `etag` (the same `etag` returns the same object, so
/// what watches it is not rebuilt).
class MetadataState {
  /// The server's `metaHash` under which the metadata is read (`null` if none
  /// is known).
  String? metaHash;

  String? _etag;
  MetaModel? _model;

  /// Records the [hash] the server reported (`changes.since`, the response to a
  /// login). Returns `true` if the metadata must be read again (with
  /// `ifNoneMatch`) because it was read under another one. The first one known
  /// is only recorded: the model waits for it before its first read.
  bool follow(String? hash) {
    if (hash == null || hash.isEmpty || hash == metaHash) return false;
    final known = metaHash != null;
    metaHash = hash;
    return known;
  }

  /// The model for [etag], parsed from [json]; if the `etag` is the same, the
  /// one parsed before.
  MetaModel modelOf(String etag, Object? json) {
    final kept = _model;
    if (kept != null && etag.isNotEmpty && etag == _etag) return kept;
    _etag = etag;
    final model = MetaModel.fromJson(asJsonMap(json, metaModelMethod));
    installNationalCurrency(model.nationalCurrency);
    return _model = model;
  }
}

final metadataStateProvider = Provider<MetadataState>((ref) => MetadataState());

/// The method that reads the build metadata artifact.
const metaModelMethod = 'meta.model';

/// The whole model of the build (`meta.model`), the only source of the build
/// metadata: document and catalog types, reports, subconto kinds, policy
/// options, closing steps, registers. It is kept between sessions
/// ([artifactStoreProvider]) by the server's `metaHash` (`changes.since`):
///
/// - if the store was read under the same `metaHash`, there is no call at all;
/// - with another one (or none known), `meta.model` is called with
///   `ifNoneMatch` = the kept `etag`: `notModified` keeps the model (the store
///   now has the new `metaHash`), and a new model is kept with its `etag`.
///
/// When the poller runs, this waits for its first answer (the shell starts the
/// poller before any page reads the metadata).
final metaModelProvider = FutureProvider<MetaModel>((ref) async {
  final store = ref.watch(artifactStoreProvider);
  final api = ref.watch(apiProvider);
  final state = ref.watch(metadataStateProvider);
  if (state.metaHash == null && ref.read(changePollerProvider.exists)) {
    state.metaHash = await ref.read(changePollerProvider).metaHashKnown();
  }
  final hash = state.metaHash;
  final kept = await store.read(metaModelMethod, '');
  final keptHash = await store.metaHash();
  if (kept != null && hash != null && keptHash == hash) {
    return state.modelOf(kept.etag, kept.json);
  }
  final answer = await api.metaModel(etag: kept?.etag);
  if (answer.notModified && kept != null && kept.etag == answer.etag) {
    if (keptHash != hash) {
      await store.write(
        metaModelMethod,
        '',
        etag: kept.etag,
        json: kept.json,
        metaHash: hash,
      );
    }
    return state.modelOf(kept.etag, kept.json);
  }
  if (answer.notModified) {
    // The kept one is gone meanwhile: ask for the value.
    final full = await api.metaModel();
    return _keep(store, state, full, hash);
  }
  return _keep(store, state, answer, hash);
});

/// The model for a provider built from it ([catalogTypesProvider] …): a model
/// that failed to load is requested again when such a provider reloads (its
/// «Повторити», a reload), not only when the model itself does.
Future<MetaModel> metaModelOf(Ref ref) {
  if (ref.read(metaModelProvider).hasError) ref.invalidate(metaModelProvider);
  return ref.watch(metaModelProvider.future);
}

Future<MetaModel> _keep(
  ArtifactStore store,
  MetadataState state,
  ArtifactAnswer answer,
  String? hash,
) async {
  final model = state.modelOf(answer.etag, answer.value);
  if (answer.etag.isNotEmpty) {
    await store.write(
      metaModelMethod,
      '',
      etag: answer.etag,
      json: answer.value,
      metaHash: hash,
    );
  }
  return model;
}

final systemInfoProvider = FutureProvider<SystemInfo>(
  (ref) => ref.watch(apiProvider).systemInfo(),
);

final catalogTypesProvider = FutureProvider<List<CatalogTypeMeta>>(
  (ref) async => (await metaModelOf(ref)).catalogTypes,
);

final documentTypesProvider = FutureProvider<List<DocumentTypeMeta>>(
  (ref) async => (await metaModelOf(ref)).documentTypes,
);

final reportsMetaProvider = FutureProvider<List<ReportMeta>>(
  (ref) async => (await metaModelOf(ref)).reports,
);

/// The whole chart of accounts keyed by code (for resolving subconto). It is an
/// artifact of the database, re-read with this window's `ifNoneMatch`.
final accountsProvider = FutureProvider<Map<String, AccountMeta>>(
  (ref) => ref
      .watch(sessionArtifactsProvider)
      .read(
        ref.watch(rpcProvider),
        'meta.accounts',
        (json) => {
          for (final e in asJsonList(json, 'meta.accounts'))
            if (AccountMeta.fromJson(asJsonMap(e, 'meta.accounts'))
                case final a)
              a.code: a,
        },
      ),
);

/// Analytics kinds of accounts by code (`subcontoKinds` of the model): maps
/// a subconto kind to the catalog its values come from.
final subcontoKindsProvider = FutureProvider<Map<String, SubcontoKind>>((
  ref,
) async {
  final list = (await metaModelOf(ref)).subcontoKinds;
  return {for (final k in list) k.code: k};
});

final catalogTypeProvider = FutureProvider.family<CatalogTypeMeta?, String>((
  ref,
  code,
) async {
  final all = await ref.watch(catalogTypesProvider.future);
  for (final t in all) {
    if (t.code == code) return t;
  }
  return null;
});

/// The text a reference to item [id] of catalog [type] shows according to the
/// catalog's presentation («{code} {name}»: «31.09 Виробництво інших меблів»,
/// «UAH Гривня», «2650 ГУ ДПС у Київській області»). `null` for a catalog shown
/// by name, where the server's `field$` is the text. The server's `field$` is
/// always the name, so a field of a catalog with a code in its presentation
/// reads the item once (`catalog.get`).
final refPresentationProvider = FutureProvider.autoDispose
    .family<String?, ({String type, String id})>((ref, key) async {
      final meta = await ref.watch(catalogTypeProvider(key.type).future);
      final template = meta?.presentation;
      if (!presentsMoreThanName(template)) return null;
      try {
        final item = await ref.watch(apiProvider).catalogGet(key.type, key.id);
        return item.presentedBy(template);
      } on Object {
        // If the item is gone or not accessible, the server's name stays.
        return null;
      }
    });

/// The item codes of catalog [type] with their names (`code` → the value,
/// `name` → the label), for a field that stores the code of an item
/// (`FieldMeta.codeOf`: the letter code of the timesheet). A matrix cell checks
/// a typed code against them and offers them while it is typed. Groups and
/// items marked for deletion cannot be chosen.
final catalogCodesProvider = FutureProvider.autoDispose
    .family<List<EnumValue>, String>((ref, type) async {
      final page = await ref
          .watch(apiProvider)
          .catalogList(type: type, limit: 500);
      return [
        for (final i in page.items)
          if (!i.deletionMark && !i.isGroup && i.code.isNotEmpty)
            EnumValue(value: i.code, label: i.name),
      ];
    });

final documentTypeProvider = FutureProvider.family<DocumentTypeMeta?, String>((
  ref,
  code,
) async {
  final all = await ref.watch(documentTypesProvider.future);
  for (final t in all) {
    if (t.code == code) return t;
  }
  return null;
});

final reportMetaProvider = FutureProvider.family<ReportMeta?, String>((
  ref,
  code,
) async {
  final all = await ref.watch(reportsMetaProvider.future);
  for (final t in all) {
    if (t.code == code) return t;
  }
  return null;
});

/// Reads the metadata again («сервер міг змінитися» with another
/// `metaHash`, another server): the model with `ifNoneMatch` of the kept
/// one ([metaModelProvider]), the chart of accounts and the information of
/// the server.
void invalidateMetadata(WidgetRef ref) {
  ref
    ..invalidate(systemInfoProvider)
    ..invalidate(metaModelProvider)
    ..invalidate(accountsProvider);
}

/// Re-reads only the database metadata (the chart of accounts and the server
/// information) after a login, a switch to another database or a database
/// reset. The model of the build stays, since the build is the same whoever
/// reads it; a different `metaHash` in the new session is handled by
/// [followMetaHash].
void invalidateBaseMetadata(WidgetRef ref) {
  ref
    ..invalidate(systemInfoProvider)
    ..invalidate(accountsProvider);
}

/// Handles the [metaHash] the server reported (`changes.since`): the metadata
/// is read again only if it differs from the one it was read under, with
/// `ifNoneMatch` so that unchanged artifacts are not sent. The first one known
/// is only recorded: the model waits for it before its first read.
void followMetaHash(WidgetRef ref, String? metaHash) {
  if (ref.read(metadataStateProvider).follow(metaHash)) invalidateMetadata(ref);
}

/// The key for an organization's rules on a date (ISO).
typedef AnalyticsFieldsKey = ({String org, String date});

/// Key of [analyticsFieldsProvider]: an organization, a date (ISO) and the type
/// of the document whose blocks show the fields (`null` for any).
typedef AnalyticsBlockKey = ({String org, String date, String? docType});

/// The fields of an organization's «Аналітика» block on a date, the first
/// client metadata keyed by organization and date. A document asks for those of
/// its organization on its own date, so a change of either reads them anew
/// (another key). They are read again when the organization's rules change
/// (`SET_ANALYTICS_RULES` of the organization) or a catalog does (a type
/// renamed or closed in «Види аналітики»). With no type switched on the list is
/// empty: no block and no columns.
final analyticsFieldsProvider = FutureProvider.autoDispose
    .family<List<AnalyticsField>, AnalyticsBlockKey>((ref, key) {
      reloadOnChanges(
        ref,
        (c) => c.isCatalog || (c.isOrganization && c.id == key.org),
      );
      return ref
          .watch(apiProvider)
          .analyticsFields(key.org, key.date, docType: key.docType);
    });

/// The name of item [id] of catalog [type] (`catalog.get`): what a field of an
/// «Аналітика» block shows for a value the form did not choose itself (the
/// server names a block as a whole, `<field>$`). `null` if the item is gone or
/// not accessible: the field then shows nothing where the id would be.
final catalogItemNameProvider = FutureProvider.autoDispose
    .family<String?, ({String type, String id})>((ref, key) async {
      try {
        return (await ref.watch(apiProvider).catalogGet(key.type, key.id))
            .display;
      } on Object {
        return null;
      }
    });
