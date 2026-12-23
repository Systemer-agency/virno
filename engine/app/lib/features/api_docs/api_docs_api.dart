import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api/artifacts.dart';
import '../../core/json.dart';
import '../../core/models/api_docs.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/session_epoch.dart';
import '../../core/ui/file_saver.dart';

/// One progressive discovery call: the method and its params, as the screen
/// sends them (without `ifNoneMatch`). A page and its tab «Специфікація (JSON)»
/// share it, so the tab shows the exact response the page is built from.
@immutable
class ApiCall {
  const ApiCall(this.method, [this.params = const {}]);

  /// `api.overview`.
  static const overview = ApiCall('api.overview');

  /// `api.module {code, detail: FULL}`.
  factory ApiCall.module(String code) => ApiCall('api.module', {
    'code': code,
    'detail': ApiModuleDetail.full.wire,
  });

  /// `api.method {name}`; with [exampleFrom], its examples from that number on
  /// (successful ones first, then failed; `examplesOmitted.next`).
  factory ApiCall.method(String name, {int? exampleFrom}) =>
      ApiCall('api.method', {'name': name, 'exampleFrom': ?exampleFrom});

  /// `api.schema {ref, purpose}`.
  factory ApiCall.schema(String ref, {String? purpose}) =>
      ApiCall('api.schema', {'ref': ref, 'purpose': ?purpose});

  /// `api.guide {topic}`.
  factory ApiCall.guide(String topic) => ApiCall('api.guide', {'topic': topic});

  final String method;

  /// Flat params: strings, numbers, booleans.
  final JsonMap params;

  /// The call written out for a human to read and copy:
  /// `api.method {"name": "doc.post"}`.
  String get text =>
      '$method {${[for (final e in params.entries) '${jsonEncode(e.key)}: ${jsonEncode(e.value)}'].join(', ')}}';

  @override
  bool operator ==(Object other) => other is ApiCall && other.text == text;

  @override
  int get hashCode => text.hashCode;

  @override
  String toString() => text;
}

/// The page of «Опис API» a hit of `api.search` opens.
enum ApiHitPage {
  /// `api.method {name: ref}`.
  method,

  /// `api.schema {ref}`.
  schema,

  /// `api.guide {topic: ref}`.
  guide,
}

/// The page of «Опис API» for a hit of [kind]. `null` for a place in the
/// interface (a section of the menu, a processor, a setting, a page of the
/// help): the API description has no page for it, and its `target` opens it
/// (the route `/open`).
///
/// This is the only place that decides it: the search of the screen asks only
/// for the kinds it has a page for ([ApiDocsApi.searchKinds]), and
/// `ApiDocsRoutes.ofHit` opens a hit by it.
ApiHitPage? apiHitPageOf(SearchItemKind kind) => switch (kind) {
  SearchItemKind.method => ApiHitPage.method,
  SearchItemKind.guide => ApiHitPage.guide,
  SearchItemKind.documentType ||
  SearchItemKind.catalogType ||
  SearchItemKind.report ||
  SearchItemKind.regform ||
  SearchItemKind.calcRule => ApiHitPage.schema,
  SearchItemKind.section ||
  SearchItemKind.processor ||
  SearchItemKind.setting ||
  SearchItemKind.helpPage => null,
};

/// Progressive discovery of the API (`api.*`): the screen «Опис API» walks the
/// same levels as an LLM agent (the overview, a module, a method, a schema, a
/// recipe) and never reads the whole OpenRPC document to show a page.
///
/// The responses depend on the build and, for a logged-in user, on what the
/// user may do (methods, modules and recipes the user may not use are marked or
/// left out). The responses are artifacts: each is kept with its `etag`, and
/// the next call of the same method and params sends it as `ifNoneMatch`; the
/// server then returns `{notModified: true, etag}` and the page is built from
/// memory. Another build or other rights give different bytes and so another
/// `etag`, and the new response replaces the kept one.
class ApiDocsApi {
  ApiDocsApi(this.rpc);

  final Rpc rpc;

  /// The kept answers with their `etag`s, by call (the method and its
  /// params).
  final _kept = <String, (String, JsonMap)>{};

  static String _keyOf(String method, JsonMap params) =>
      '$method ${jsonEncode(params)}';

  /// [params] with the `ifNoneMatch` of the response kept for the same call.
  JsonMap _conditional(String method, JsonMap params) => {
    ...params,
    'ifNoneMatch': _kept[_keyOf(method, params)]?.$1 ?? noEtag,
  };

  /// The result of the call [method] with [params]: the kept response if the
  /// server says it is current, otherwise the new one, which is kept for the
  /// next call. `null` means the server says «current» about a response that is
  /// no longer kept: ask again.
  JsonMap? _accept(String method, JsonMap params, Object? json) {
    final key = _keyOf(method, params);
    final answer = ArtifactAnswer.fromJson(json, method);
    if (answer.notModified) {
      final kept = _kept[key];
      return kept != null && kept.$1 == answer.etag ? kept.$2 : null;
    }
    final value = asJsonMap(answer.value, method);
    if (answer.etag.isEmpty) {
      _kept.remove(key);
    } else {
      _kept[key] = (answer.etag, value);
    }
    return value;
  }

  /// Calls [method] with [params]; a response kept for the same call is offered
  /// as `ifNoneMatch` and reused if the server says it is current.
  Future<JsonMap> _call(String method, [JsonMap params = const {}]) async {
    final kept = _accept(
      method,
      params,
      await rpc.call(method, _conditional(method, params)),
    );
    if (kept != null) return kept;
    _kept.remove(_keyOf(method, params));
    return _call(method, params);
  }

  /// [_call] of [method] for each of [paramsList], in one request.
  Future<List<JsonMap>> _callAll(
    String method,
    List<JsonMap> paramsList,
  ) async {
    final outcomes = await rpc.batch([
      for (final p in paramsList) RpcRequest(method, _conditional(method, p)),
    ]);
    return [
      for (final (i, o) in outcomes.indexed)
        _accept(method, paramsList[i], o.valueOrThrow) ??
            await _call(method, paramsList[i]),
    ];
  }

  /// The response to [call] as the server gave it (including `apiHash`): the
  /// one kept for the same call if the server says it is current.
  Future<JsonMap> answer(ApiCall call) => _call(call.method, call.params);

  /// The response kept for [call], without making a request; `null` if it has
  /// not been requested yet.
  JsonMap? kept(ApiCall call) => _kept[_keyOf(call.method, call.params)]?.$2;

  /// `api.overview`.
  Future<ApiOverview> overview() async =>
      ApiOverview.fromJson(await answer(ApiCall.overview));

  /// `api.module {code, detail: FULL}`: [code] is a module (`vat`), an area
  /// (`hr`) or a namespace (`ns.doc`). With Method Objects, the list shows the
  /// marks of each method; a module too big for them (the engine) returns
  /// one-line descriptions and its namespaces.
  Future<ApiModule> module(String code) async =>
      ApiModule.fromJson(await answer(ApiCall.module(code)));

  /// The model of the whole build (its document types, catalogs, reports,
  /// registers and regulated forms): `api.module {code}` for every module of
  /// [overview] in one batch.
  Future<ApiModel> model(ApiOverview overview) async {
    final modules = await _callAll('api.module', [
      for (final m in overview.modules) {'code': m.code},
    ]);
    return ApiModel.merged([
      for (final m in modules) ApiModule.fromJson(m).model,
    ]);
  }

  /// `api.method {name}`.
  Future<ApiMethodDoc> method(String name) async =>
      ApiMethodDoc.fromJson(await answer(ApiCall.method(name)));

  /// All examples of the method of [doc]: those in its response and those the
  /// response left out to stay within its budget, requested with
  /// `api.method {name, exampleFrom}` along `examplesOmitted.next`. Successful
  /// calls come first, then failed ones, as in the full document.
  Future<List<ApiExample>> examples(ApiMethodDoc doc) async {
    final ok = [
      for (final e in doc.examples)
        if (!e.isError) e,
    ];
    final failed = [
      for (final e in doc.examples)
        if (e.isError) e,
    ];
    var from = doc.examplesOmitted?.nextFrom;
    // Each response adds at least one example, so the chain ends; the bound
    // guards against a server that does not advance.
    for (var asked = 0; from != null && asked < 100; asked++) {
      final more = ApiMethodDoc.fromJson(
        await answer(ApiCall.method(doc.name, exampleFrom: from)),
      );
      for (final e in more.examples) {
        (e.isError ? failed : ok).add(e);
      }
      final next = more.examplesOmitted?.nextFrom;
      from = next != null && next > from ? next : null;
    }
    return [...ok, ...failed];
  }

  /// `api.schema {ref, purpose}`: `doc:<type>` (`SAVE` | `POST`),
  /// `catalog:<type>` (`ITEM` | `GROUP`), `report:<code>`, `regform:<form>`,
  /// `schema:<Name>`, `error:<KEY>`.
  Future<ApiSchemaDoc> schema(String ref, {String? purpose}) async =>
      ApiSchemaDoc.fromJson(
        await answer(ApiCall.schema(ref, purpose: purpose)),
      );

  /// `api.guide` without a topic: a one-line entry for every recipe.
  Future<ApiGuideList> guides() async =>
      ApiGuideList.fromJson(await _call('api.guide'));

  /// `api.guide {topic}`.
  Future<ApiGuide> guide(String topic) async =>
      ApiGuide.fromJson(await answer(ApiCall.guide(topic)));

  /// The kinds the search of the screen asks for: those it has a page for
  /// ([apiHitPageOf]), in the client's order ([_searchRank]).
  static final searchKinds = List<SearchItemKind>.unmodifiable(
    <SearchItemKind>[
      for (final k in SearchItemKind.values)
        if (apiHitPageOf(k) != null) k,
    ]..sort((a, b) => _searchRank(a).compareTo(_searchRank(b))),
  );

  /// The position of a kind in [searchKinds]: the client's fixed request order
  /// (a guide before a calculation rule), not that of the server.
  static int _searchRank(SearchItemKind kind) => switch (kind) {
    SearchItemKind.method => 0,
    SearchItemKind.documentType => 1,
    SearchItemKind.catalogType => 2,
    SearchItemKind.report => 3,
    SearchItemKind.regform => 4,
    SearchItemKind.guide => 5,
    SearchItemKind.calcRule => 6,
    SearchItemKind.section => 7,
    SearchItemKind.processor => 8,
    SearchItemKind.setting => 9,
    SearchItemKind.helpPage => 10,
  };

  /// `api.search {query, limit, kinds}`: the best [limit] hits (the server
  /// returns at most 50) of the kinds the screen can open ([searchKinds]); the
  /// places in the interface that the search also finds have no page here.
  /// Results are not kept: each search is its own query, made once.
  Future<ApiSearchResult> search(String query, {int limit = 50}) async =>
      ApiSearchResult.fromJson(
        asJsonMap(
          await rpc.call('api.search', {
            'query': query,
            'limit': limit,
            'kinds': [for (final k in searchKinds) k.wire],
          }),
          'api.search',
        ),
      );

  /// `rpc.discover`: the whole OpenRPC document, for «Зберегти
  /// openrpc.json» only.
  Future<JsonMap> openRpcDocument() async =>
      asJsonMap(await rpc.call('rpc.discover'), 'rpc.discover');
}

/// One per window session ([sessionEpochProvider]): the responses it keeps
/// belong to the user and database they were requested in, so another user
/// signing in on the same tab, or another database, starts with none.
final apiDocsApiProvider = Provider<ApiDocsApi>((ref) {
  ref.watch(sessionEpochProvider);
  return ApiDocsApi(ref.watch(rpcProvider));
});

/// The raw response to a call, for «Специфікація (JSON)»: the one the page was
/// built from if it is kept, otherwise it is requested (and kept).
final apiAnswerProvider = FutureProvider.autoDispose.family<JsonMap, ApiCall>((
  ref,
  call,
) async {
  final api = ref.watch(apiDocsApiProvider);
  return api.kept(call) ?? await api.answer(call);
});

final apiOverviewProvider = FutureProvider.autoDispose<ApiOverview>(
  (ref) => ref.watch(apiDocsApiProvider).overview(),
);

final apiModuleProvider = FutureProvider.autoDispose.family<ApiModule, String>(
  (ref, code) => ref.watch(apiDocsApiProvider).module(code),
);

/// The model of every module of the build.
final apiModelProvider = FutureProvider.autoDispose<ApiModel>((ref) async {
  final overview = await ref.watch(apiOverviewProvider.future);
  return ref.watch(apiDocsApiProvider).model(overview);
});

final apiMethodProvider = FutureProvider.autoDispose
    .family<ApiMethodDoc, String>(
      (ref, name) => ref.watch(apiDocsApiProvider).method(name),
    );

/// All examples of a method, including those its response left out
/// ([ApiDocsApi.examples]).
final apiMethodExamplesProvider = FutureProvider.autoDispose
    .family<List<ApiExample>, String>((ref, name) async {
      final doc = await ref.watch(apiMethodProvider(name).future);
      return ref.watch(apiDocsApiProvider).examples(doc);
    });

/// A schema by `(ref, purpose)`.
final apiSchemaProvider = FutureProvider.autoDispose
    .family<ApiSchemaDoc, (String, String?)>(
      (ref, key) =>
          ref.watch(apiDocsApiProvider).schema(key.$1, purpose: key.$2),
    );

final apiGuidesProvider = FutureProvider.autoDispose<ApiGuideList>(
  (ref) => ref.watch(apiDocsApiProvider).guides(),
);

final apiGuideProvider = FutureProvider.autoDispose.family<ApiGuide, String>(
  (ref, topic) => ref.watch(apiDocsApiProvider).guide(topic),
);

final apiSearchProvider = FutureProvider.autoDispose
    .family<ApiSearchResult, String>(
      (ref, query) => ref.watch(apiDocsApiProvider).search(query),
    );

/// Saves a file with [bytes] and returns where it was saved.
typedef ApiDocsFileSaver = Future<String> Function(
  String fileName,
  List<int> bytes, {
  String mimeType,
});

/// How «Зберегти openrpc.json» saves the file: the browser downloads it, a
/// desktop build writes it to the downloads folder. Tests override it.
final apiDocsFileSaverProvider = Provider<ApiDocsFileSaver>(
  (ref) => saveBytesFile,
);

/// The contents of `openrpc.json`: the document as the server returned it,
/// indented (UTF-8 without a byte order mark, which a JSON file must not have).
List<int> openRpcFileBytes(JsonMap document) =>
    utf8.encode('${const JsonEncoder.withIndent('  ').convert(document)}\n');
