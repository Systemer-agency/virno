import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/api_docs.dart';
import '../../core/wire_enum.dart';
import '../../shell/routes.dart';
import 'api_docs_api.dart';
import 'api_guide_page/api_guide_page.dart';
import 'api_guides_page/api_guides_page.dart';
import 'api_method_page/api_method_page.dart';
import 'api_model_page/api_model_page.dart';
import 'api_module_page/api_module_page.dart';
import 'api_overview_page/api_overview_page.dart';
import 'api_schema_page/api_schema_page.dart';
import 'api_search_page/api_search_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// The addresses of «Опис API»: every page has one, so a method can be linked
/// to and «Назад» returns to where the user came from.
///
/// * `/api-docs`: the overview (`api.overview`);
/// * `/api-docs?effect=NONE`: the overview on «Модулі й простори», with modules
///   opening on the methods that only read (what a «Лише читання» token may
///   call);
/// * `/api-docs/module/:code`: a module, an area or a namespace (`api.module`;
///   a namespace alone is `ns.<code>`); `?effect=NONE` shows only the methods
///   that read;
/// * `/api-docs/method/:name`: a method (`api.method`);
/// * `/api-docs/model?kind=…`: the types of the model of every module;
/// * `/api-docs/schema/:ref?purpose=…`: a schema (`api.schema`): `doc:<type>`,
///   `catalog:<type>`, `report:<code>`, `regform:<form>`, `schema:<Name>`,
///   `error:<KEY>`, `calcRule:<code>`;
/// * `/api-docs/guides`, `/api-docs/guides/:topic`: the recipes (`api.guide`);
/// * `/api-docs/search?q=…`: the search (`api.search`).
abstract final class ApiDocsRoutes {
  static const root = AppRoutes.apiDocs;
  static const modelPath = '$root/model';
  static const guidesPath = '$root/guides';
  static const searchPath = '$root/search';

  /// The query of the pages that show only the methods that read.
  static final readOnlyQuery = {'effect': ApiEffect.none.wire};

  /// What a token «Лише читання» may call: the overview on its modules.
  static const readOnly = AppRoutes.apiDocsReadOnly;

  static String module(String code, {bool readOnly = false}) => _uri(
    '$root/module/${Uri.encodeComponent(code)}',
    readOnly ? readOnlyQuery : const {},
  );

  /// The namespace [code] alone (`doc` is a prefix of the engine and could also
  /// be a separate module).
  static String namespace(String code, {bool readOnly = false}) =>
      module('ns.$code', readOnly: readOnly);

  /// Whether the address asks for only the methods that read.
  static bool readOnlyOf(GoRouterState state) =>
      state.uri.queryParameters['effect'] == readOnlyQuery['effect'];

  static String method(String name) =>
      '$root/method/${Uri.encodeComponent(name)}';

  static String model({String? kind}) => _uri(modelPath, {'kind': ?kind});

  static String schema(String ref, {String? purpose}) =>
      _uri('$root/schema/${Uri.encodeComponent(ref)}', {'purpose': ?purpose});

  static String guide(String topic) =>
      '$guidesPath/${Uri.encodeComponent(topic)}';

  static String search(String query) => _uri(searchPath, {'q': query});

  /// Where a hit of `api.search` opens ([apiHitPageOf]); `null` for a kind this
  /// version does not know or a place in the interface: there is no page for it
  /// here.
  static String? ofHit(ApiSearchHit hit) =>
      switch (hit.kind == null ? null : apiHitPageOf(hit.kind!)) {
        ApiHitPage.method => method(hit.ref),
        ApiHitPage.guide => guide(hit.ref),
        ApiHitPage.schema => schema(hit.ref),
        null => null,
      };

  static String _uri(String path, Map<String, String> query) =>
      Uri(path: path, queryParameters: query.isEmpty ? null : query).toString();
}

Page<void> _page(GoRouterState state, Widget child) =>
    MenuPage(key: state.pageKey, child: child);

/// The routes of «Опис API» (flat: a page opened from another one is pushed
/// over it, so «Назад» returns to the same row).
final apiDocsRoutes = <RouteBase>[
  GoRoute(
    path: ApiDocsRoutes.root,
    pageBuilder: (context, state) {
      final readOnly = ApiDocsRoutes.readOnlyOf(state);
      return _page(
        state,
        ApiOverviewPage(
          key: ValueKey('api-overview:$readOnly'),
          readOnly: readOnly,
        ),
      );
    },
  ),
  GoRoute(
    path: '${ApiDocsRoutes.root}/module/:code',
    pageBuilder: (context, state) {
      final code = state.pathParameters['code']!;
      final readOnly = ApiDocsRoutes.readOnlyOf(state);
      return _page(
        state,
        ApiModulePage(
          key: ValueKey('api-module:$code:$readOnly'),
          code: code,
          readOnly: readOnly,
        ),
      );
    },
  ),
  GoRoute(
    path: '${ApiDocsRoutes.root}/method/:name',
    pageBuilder: (context, state) {
      final name = state.pathParameters['name']!;
      return _page(
        state,
        ApiMethodPage(key: ValueKey('api-method:$name'), name: name),
      );
    },
  ),
  GoRoute(
    path: ApiDocsRoutes.modelPath,
    pageBuilder: (context, state) {
      final kind = state.uri.queryParameters['kind'];
      return _page(
        state,
        ApiModelPage(key: ValueKey('api-model:$kind'), initialKind: kind),
      );
    },
  ),
  GoRoute(
    path: '${ApiDocsRoutes.root}/schema/:ref',
    pageBuilder: (context, state) {
      final ref = state.pathParameters['ref']!;
      final purpose = state.uri.queryParameters['purpose'];
      return _page(
        state,
        ApiSchemaPage(
          key: ValueKey('api-schema:$ref'),
          schemaRef: ref,
          initialPurpose: purpose,
        ),
      );
    },
  ),
  GoRoute(
    path: ApiDocsRoutes.guidesPath,
    pageBuilder: (context, state) => _page(state, const ApiGuidesPage()),
  ),
  GoRoute(
    path: '${ApiDocsRoutes.guidesPath}/:topic',
    pageBuilder: (context, state) {
      final topic = state.pathParameters['topic']!;
      return _page(
        state,
        ApiGuidePage(key: ValueKey('api-guide:$topic'), topic: topic),
      );
    },
  ),
  GoRoute(
    path: ApiDocsRoutes.searchPath,
    pageBuilder: (context, state) {
      final query = state.uri.queryParameters['q'] ?? '';
      return _page(
        state,
        ApiSearchPage(key: ValueKey('api-search:$query'), query: query),
      );
    },
  ),
];
