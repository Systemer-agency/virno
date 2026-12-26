// The fake server of the «Опис API» tests: real `api.*` responses stored in
// `fixtures/` (written by `integration_api/api_docs_test.dart` with
// `API_DOCS_FIXTURES_UPDATE=1`), served by a `FakeRpc` the way the server does:
// `ifNoneMatch` is answered by the `etag` (`FakeRpc`), and 1004 is returned for
// what is not there.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/api_docs/api_docs_api.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/support_dir.dart';
import '../../support/test_app.dart';

/// The response stored in `fixtures/<name>.json` (next to the test support
/// code, so a module's package reads the same files).
JsonMap apiFixture(String name) => asJsonMap(
  jsonDecode(
    File('$supportDir/../features/api_docs/fixtures/$name.json')
        .readAsStringSync(),
  ),
  name,
);

/// A small OpenRPC document for «Зберегти openrpc.json».
const openRpcDocument = <String, Object?>{
  'openrpc': '1.4.1',
  'info': {'title': 'virno — JSON-RPC API', 'version': '0.10.0'},
  'methods': [
    {'name': 'doc.post', 'summary': 'Проведення (перепроведення) документа'},
  ],
};

RpcException _notFound(String what, String id) => RpcException(
  code: RpcErrorCode.notFound,
  message: '$what «$id» не знайдено. Перелік — api.overview або api.search',
  data: {'kind': 'NOT_FOUND', 'id': id},
);

/// The response fixture of each method, keyed by the method that the params
/// name.
const _methods = {
  'doc.post': 'api.method.doc.post',
  'closing.month.close': 'api.method.closing.month.close',
  'vat.erpnStatus.list': 'api.method.vat.erpnStatus.list',
  'trade.basis.fill': 'api.method.trade.basis.fill',
  // Its description does not hold even one example: the usual answer has
  // none and `examplesOmitted`; `exampleFrom: 0, 1, 2` give them
  // (`api.method.policy.set.from<n>`).
  'policy.set': 'api.method.policy.set',
};

const _schemas = {
  'doc:trade.sales_invoice': 'api.schema.doc.sales_invoice',
  'doc:trade.sales_invoice POST': 'api.schema.doc.sales_invoice.post',
  'catalog:counterparty': 'api.schema.catalog.counterparty',
  'report:trial_balance': 'api.schema.report.trial_balance',
  'regform:J0200126': 'api.schema.regform.J0200126',
  'error:VALIDATION': 'api.schema.error.VALIDATION',
  'schema:Document': 'api.schema.schema.Document',
};

/// `standardRpc()` with the responses of progressive discovery. A call that
/// sends the response's `etag` as `ifNoneMatch` gets
/// `{notModified: true, etag}`, as on the server (`FakeRpc`: the protocol of
/// the artifacts).
///
/// [schemas] adds more `api.schema` responses by `ref`: the schemas of a
/// module's own kinds (a calculation rule of another edition).
FakeRpc apiDocsRpc({Map<String, JsonMap> schemas = const {}}) {
  final overview = apiFixture('api.overview');
  final hash = overview['apiHash'];
  final summaries = apiFixture('api.module.summaries');
  // `FakeRpc` handles the conditional read, as for every artifact.
  Object? answer(JsonMap params, JsonMap Function() fresh) => fresh();
  return standardRpc()
    ..on('api.overview', (p) => answer(p, () => overview))
    ..on('api.module', (p) {
      final code = p['code'].toString();
      // The full answers kept: `vat` (with the Method Objects) and `engine`
      // (too big for them). Any other module answers in one line per
      // method, as a server without `detail: FULL` would.
      final full = switch (code) {
        'vat' when p['detail'] == 'FULL' => 'api.module.vat.full',
        'engine' when p['detail'] == 'FULL' => 'api.module.engine.full',
        _ => null,
      };
      if (full != null) return answer(p, () => apiFixture(full));
      return answer(
        p,
        () => switch (summaries[code]) {
          final Map<String, Object?> m => m,
          _ => throw _notFound('Модуль', code),
        },
      );
    })
    ..on(
      'api.method',
      (p) => answer(
        p,
        () => switch ((_methods[p['name']], p['exampleFrom'])) {
          (final file?, null) => apiFixture(file),
          (final file?, final from) => apiFixture('$file.from$from'),
          (null, _) => throw _notFound('Метод', p['name'].toString()),
        },
      ),
    )
    ..on('api.schema', (p) {
      final ref = p['ref'].toString();
      final purpose = p['purpose'];
      final file = purpose == 'POST' ? _schemas['$ref POST'] : _schemas[ref];
      return answer(
        p,
        () => switch ((file, schemas[ref])) {
          (final file?, _) => apiFixture(file),
          (null, final schema?) => schema,
          (null, null) => throw _notFound('Схему', ref),
        },
      );
    })
    ..on(
      'api.guide',
      (p) => answer(
        p,
        () => switch (p['topic']) {
          null => apiFixture('api.guide'),
          'close_month' => apiFixture('api.guide.close_month'),
          final topic => throw _notFound('Рецепт', topic.toString()),
        },
      ),
    )
    ..on('api.search', (p) {
      final query = p['query'].toString().toLowerCase();
      // A query with `накладн…` returns documents, forms, reports, methods and
      // recipes; one with `пдфо` returns results that include calculation rules
      // and the params of the reports.
      if (query.contains('накладн')) return apiFixture('api.search');
      if (query.contains('пдфо')) return apiFixture('api.search.pdfo');
      return {
        'apiHash': hash,
        'words': [query],
        'items': const <Object?>[],
        'total': 0,
        'hint': apiFixture('api.search.pdfo')['hint'],
      };
    })
    ..onValue('rpc.discover', openRpcDocument);
}

/// The `accessHash` of the user of [callerRpc].
const callerAccessHash = 'acc:0123456789abcdef';

/// Why the user of [callerRpc] may not write VAT data.
const callerReason =
    'Немає права «Податкові накладні: Записати». Ваші ролі: Казначей (банк '
    'і каса). Право дають ролі «Адміністратор». Зверніться до '
    'адміністратора бази.';

/// [apiDocsRpc] as a user of the database reads it: the overview says who is
/// asking and which sections the user does not see; in `vat` two methods are
/// rejected (`refusals`); `payroll` is not shown at all; `doc.post`, the recipe
/// `close_month`, the action «Провести» of the sales invoice and the first
/// search hit are not available. Every response carries [callerAccessHash], so
/// its bytes differ from the responses to a user without a session, and so does
/// its `etag`.
FakeRpc callerRpc() {
  final rpc = apiDocsRpc();
  final hash = apiFixture('api.overview')['apiHash'];
  const access = callerAccessHash;
  void wrap(String method, JsonMap Function(JsonMap params, JsonMap answer) f) {
    final base = rpc.handlerOf(method)!;
    rpc.on(method, (p) async {
      final answer = asJsonMap(await base(p), method);
      return {...f(p, answer), 'accessHash': access};
    });
  }

  const refused = {'vat.dataTable.set', 'vat.taxInvoice.generate'};
  wrap(
    'api.overview',
    (_, o) => {
      ...o,
      'access': {
        'user': {'id': 'u-1', 'name': 'Jane Doe'},
        'roles': [
          {'code': 'treasurer', 'label': 'Казначей (банк і каса)'},
        ],
        'token': null,
        'accessHash': access,
        'hiddenSections': ['Кадри', 'ПДВ'],
      },
    },
  );
  wrap('api.module', (p, m) {
    if (p['code'] == 'payroll') {
      return {
        'apiHash': hash,
        'code': 'payroll',
        'kind': 'MODULE',
        'label': 'Зарплата і кадри',
        'summary': m['summary'],
        'available': false,
        'reason':
            '«Зарплата і кадри» вам недоступний: ваші ролі не дають жодного '
            'права на його документи, довідники, звіти чи обробки.',
      };
    }
    if (p['code'] != 'vat') return m;
    bool kept(Object? x) => !refused.contains((x! as Map)['name']);
    final openrpc = asJsonMap(m['openrpc'], 'openrpc');
    return {
      ...m,
      'methods': (m['methods']! as List).where(kept).toList(),
      'openrpc': {
        ...openrpc,
        'methods': (openrpc['methods']! as List).where(kept).toList(),
      },
      'refusals': {
        'document:vat.tax_invoice:WRITE': {
          'reason': callerReason,
          'need': {
            'permission': 'document:vat.tax_invoice:WRITE',
            'grantedBy': [
              {'code': 'admin', 'label': 'Адміністратор'},
            ],
          },
          'methods': refused.toList(),
        },
      },
    };
  });
  wrap(
    'api.method',
    (p, m) => p['name'] == 'doc.post'
        ? {...m, 'available': false, 'reason': callerReason}
        : {...m, 'available': true},
  );
  wrap(
    'api.schema',
    (p, d) => p['ref'] == 'doc:trade.sales_invoice'
        ? {
            ...d,
            'actions': [
              {'id': 'READ', 'label': 'Переглянути', 'available': true},
              {
                'id': 'POST',
                'label': 'Провести',
                'available': false,
                'reason': callerReason,
              },
            ],
          }
        : d,
  );
  wrap('api.guide', (p, g) {
    if (p['topic'] == 'close_month') {
      return {
        ...g,
        'available': false,
        'reason': 'Крок «Закрити місяць» (closing.month.close): $callerReason',
      };
    }
    if (p['topic'] != null) return g;
    final items = [
      for (final i in g['items']! as List) {...(i! as Map<String, Object?>)},
    ];
    items.first['available'] = false;
    return {...g, 'items': items};
  });
  final search = rpc.handlerOf('api.search')!;
  rpc.on('api.search', (p) async {
    final r = asJsonMap(await search(p), 'api.search');
    final items = [
      for (final i in r['items']! as List) {...(i! as Map<String, Object?>)},
    ];
    if (items.isNotEmpty) items.first['available'] = false;
    return {...r, 'items': items, 'accessHash': access};
  });
  return rpc;
}

/// A file «Зберегти openrpc.json» gave to the saver of the test.
typedef SavedFile = ({String name, List<int> bytes, String mimeType});

/// The app at [location] of «Опис API» over [rpc] (default
/// [apiDocsRpc]). The files it saves go to [saved], not to the disk.
Future<TestApp> pumpApiDocs(
  WidgetTester tester, {
  String location = '/api-docs',
  FakeRpc? rpc,
  List<SavedFile>? saved,
  List<Override> overrides = const [],
  Map<String, String> store = const {'session.period': '2026-03'},
  List<ClientModule>? modules,
  bool pinnedMenu = false,
}) => pumpApp(
  tester,
  rpc ?? apiDocsRpc(),
  location: location,
  store: store,
  modules: modules,
  pinnedMenu: pinnedMenu,
  overrides: [
    ...overrides,
    apiDocsFileSaverProvider.overrideWithValue((
      name,
      bytes, {
      mimeType = 'application/octet-stream',
    }) async {
      saved?.add((name: name, bytes: bytes, mimeType: mimeType));
      return 'Файл збережено: $name';
    }),
  ],
);

/// The window sizes at which every screen is checked («UX»).
const windowSizes = [
  Size(1280, 700),
  Size(1440, 900),
  Size(1920, 1080),
  Size(2560, 1440),
];

/// Resizes the window of the test, as a user drags its corner.
Future<void> resizeWindow(WidgetTester tester, Size size) async {
  tester.view.physicalSize = size;
  await tester.pumpAndSettle();
}

/// What the screen copies to the clipboard during the test.
List<String> captureClipboard(WidgetTester tester) {
  final copied = <String>[];
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    },
  );
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    ),
  );
  return copied;
}
