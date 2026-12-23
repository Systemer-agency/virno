// «Опис API» against a live server: everything that the full OpenRPC document
// (`rpc.discover`) has can be reached by walking it as the screen does, and as
// an LLM agent does (`api.overview` → `api.module` → `api.method` /
// `api.schema`, `api.guide`, `api.search`), and every page is built from its
// response without a parsing error.
//
// What progressive discovery does not give, or gives differently from the full
// document, is printed at the end of each test: these are findings about the
// API.
//
// `API_DOCS_FIXTURES_UPDATE=1` rewrites the fixtures of the widget tests
// (`test/features/api_docs/fixtures/`) with the responses of this server.
@Tags(['integration'])
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/artifacts.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/api_docs.dart';
import 'package:oblik/features/api_docs/api_docs_api.dart';
import 'package:oblik/features/api_docs/api_docs_frame/api_docs_frame.dart';
import 'package:oblik/features/api_docs/api_docs_view.dart';
import 'package:oblik/features/api_docs/api_model_list.dart';

import 'support/key_audit.dart';
import 'support/openrpc_shared.dart';
import 'support/live_server.dart';

/// The kinds that the search of the screen requests, in their wire form.
final _screenKinds = [for (final k in ApiDocsApi.searchKinds) k.wire];

/// The fixtures of the widget tests: the file, the method and its params (the
/// search is made as the screen makes it, with its kinds).
final fixtures = <(String, String, JsonMap)>[
  ('api.overview', 'api.overview', {}),
  ('api.module.vat.full', 'api.module', {'code': 'vat', 'detail': 'FULL'}),
  (
    'api.module.engine.full',
    'api.module',
    {'code': 'engine', 'detail': 'FULL'},
  ),
  ('api.method.doc.post', 'api.method', {'name': 'doc.post'}),
  (
    'api.method.closing.month.close',
    'api.method',
    {'name': 'closing.month.close'},
  ),
  (
    'api.method.vat.erpnStatus.list',
    'api.method',
    {'name': 'vat.erpnStatus.list'},
  ),
  // The usual answer without examples and the chain of `exampleFrom`.
  ('api.method.policy.set', 'api.method', {'name': 'policy.set'}),
  (
    'api.method.policy.set.from0',
    'api.method',
    {'name': 'policy.set', 'exampleFrom': 0},
  ),
  (
    'api.method.policy.set.from1',
    'api.method',
    {'name': 'policy.set', 'exampleFrom': 1},
  ),
  (
    'api.method.policy.set.from2',
    'api.method',
    {'name': 'policy.set', 'exampleFrom': 2},
  ),
  (
    'api.schema.doc.sales_invoice',
    'api.schema',
    {'ref': 'doc:trade.sales_invoice'},
  ),
  (
    'api.schema.doc.sales_invoice.post',
    'api.schema',
    {'ref': 'doc:trade.sales_invoice', 'purpose': 'POST'},
  ),
  (
    'api.schema.catalog.counterparty',
    'api.schema',
    {'ref': 'catalog:counterparty', 'purpose': 'ITEM'},
  ),
  (
    'api.schema.report.trial_balance',
    'api.schema',
    {'ref': 'report:trial_balance'},
  ),
  ('api.schema.regform.J0200126', 'api.schema', {'ref': 'regform:J0200126'}),
  ('api.schema.error.VALIDATION', 'api.schema', {'ref': 'error:VALIDATION'}),
  ('api.schema.schema.Document', 'api.schema', {'ref': 'schema:Document'}),
  ('api.guide', 'api.guide', {}),
  ('api.guide.close_month', 'api.guide', {'topic': 'close_month'}),
  (
    'api.search',
    'api.search',
    {'query': 'накладна', 'limit': 50, 'kinds': _screenKinds},
  ),
  // Calculation rules and reports with their params among the hits.
  (
    'api.search.pdfo',
    'api.search',
    {'query': 'ПДФО', 'limit': 50, 'kinds': _screenKinds},
  ),
];

const _fixturesDir = 'test/features/api_docs/fixtures';

/// Prints the findings of a test under a heading.
void _report(String title, Map<String, Object?> findings) {
  final lines = [
    for (final e in findings.entries)
      if (e.value case final Iterable<Object?> items)
        '  ${e.key}: ${items.length}'
            '${items.isEmpty ? '' : ' — ${items.take(12).join(', ')}'}'
            '${items.length > 12 ? ', …' : ''}'
      else
        '  ${e.key}: ${e.value}',
  ];
  // ignore: avoid_print
  print('=== Опис API · $title\n${lines.join('\n')}');
}

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  late ApiDocsApi api;
  late JsonMap discover;
  late ApiOverview overview;

  /// The pages of the modules and namespaces that the screen reaches from the
  /// overview: the modules, the namespaces of the overview and those that a
  /// module lists itself (the server level).
  final modules = <String, ApiModule>{};

  setUpAll(() async {
    if (server == null) return;
    api = ApiDocsApi(server.rpc);
    // Rebuilds the full document, because rpc.discover gives each repeating
    // schema only once.
    discover = expandSharedSchemas(await server.callMap('rpc.discover'));
    overview = await api.overview();
    Future<void> visit(String code) async {
      if (modules.containsKey(code)) return;
      final module = modules[code] = await api.module(code);
      for (final ns in module.namespaces) {
        await visit('ns.${ns.code}');
      }
    }

    for (final m in overview.modules) {
      await visit(m.code);
    }
    for (final n in overview.namespaces) {
      await visit('ns.${n.code}');
    }
  });

  List<JsonMap> discovered(String key) => JsonReader(discover).mapList(key);

  test('the contents list every module and namespace of the overview', () {
    final nav = apiDocsNav(overview);
    expect(
      nav.length,
      3 + overview.modules.length + overview.namespaces.length,
    );
    expect({for (final e in nav) e.location}.length, nav.length);
    // A module page never has fewer methods than the overview promises; it has
    // more when its code is also a namespace of another module (`closing`: the
    // module of the profit tax and the engine's `closing.*`).
    final more = <String>[];
    for (final m in overview.modules) {
      final shown = modules[m.code]!.methods.length;
      expect(shown, greaterThanOrEqualTo(m.methods), reason: m.code);
      if (shown != m.methods) more.add('${m.code}: ${m.methods} → $shown');
    }
    _report('зміст', {
      'модулів': overview.modules.length,
      'просторів в огляді': overview.namespaces.length,
      'сторінок модулів, областей і просторів': modules.length,
      'простори, яких немає в огляді (їх називає сторінка модуля)': [
        for (final code in modules.keys)
          if (code.startsWith('ns.') &&
              !overview.namespaces.any((n) => 'ns.${n.code}' == code))
            code.substring(3),
      ],
      'модулі, чия сторінка має більше методів, ніж каже огляд': more,
      'модулі без назви в огляді (є лише code і summary)':
          overview.modules.length,
    });
  }, skip: skip);

  test(
    'every method of rpc.discover is reached overview → module → method '
    'and its page is built',
    () async {
      final all = {
        for (final m in discovered('methods'))
          JsonReader(m).requireString('name'): m,
      };
      final reached = <String, String>{};
      final clientOnly = <String>{};
      for (final MapEntry(key: code, value: module) in modules.entries) {
        for (final m in module.methods) {
          reached.putIfAbsent(m.name, () => code);
        }
        for (final name in module.clientMethods) {
          reached.putIfAbsent(name, () => code);
          clientOnly.add(name);
        }
      }
      expect(
        all.keys.toSet().difference(reached.keys.toSet()),
        isEmpty,
        reason: 'методи rpc.discover, яких немає на жодній сторінці модуля',
      );
      expect(
        reached.keys.toSet().difference(all.keys.toSet()),
        isEmpty,
        reason: 'методи сторінок модулів, яких немає в rpc.discover',
      );

      final guides = {for (final g in (await api.guides()).items) g.topic};
      final documentTypes = {
        for (final m in modules.values)
          for (final d in m.model.documentTypes) d.code,
      };
      final deferred = <String>{};
      final fewerExamples = <String>[];
      final emptyAnswer = <String>[];
      final differs = <String>[];
      var nodes = 0;
      for (final name in all.keys) {
        final doc = await api.method(name);
        expect(doc.name, name);
        final view = ApiMethodView(doc);
        nodes +=
            view.params.fold(0, (n, p) => n + p.all.length) +
            view.result.fold(0, (n, p) => n + p.all.length);
        deferred.addAll(view.unresolved);
        // What the page links to exists.
        for (final r in view.relations) {
          final known = switch (r.kind) {
            ApiRelationKind.guide => guides.contains(r.target),
            ApiRelationKind.documentCommand => documentTypes.contains(r.target),
            _ => all.containsKey(r.target),
          };
          expect(known, isTrue, reason: '$name → ${r.kind.name} ${r.target}');
        }
        // The Method Object is the same as in the full document; only the
        // examples may be fewer (the budget of the response).
        final full = {...all[name]!};
        final got = {...doc.method};
        final fullExamples =
            JsonReader(full).list('examples').length +
            JsonReader(full).list('x-errorExamples').length;
        for (final key in const [
          'examples',
          'x-errorExamples',
          'x-examplesFile',
        ]) {
          full.remove(key);
          got.remove(key);
        }
        if (jsonEncode(full) != jsonEncode(got)) differs.add(name);
        if (doc.examples.length < fullExamples) {
          fewerExamples.add(name);
          // The response says what it left out (`examplesOmitted`), and the
          // page gets every example by following `next` (`exampleFrom`).
          expect(
            doc.examplesOmitted?.total,
            fullExamples - doc.examples.length,
            reason: '$name: examplesOmitted',
          );
          final examples = await api.examples(doc);
          expect(examples.length, fullExamples, reason: '$name: exampleFrom');
          expect(
            [for (final e in examples) e.name],
            [
              for (final key in const ['examples', 'x-errorExamples'])
                for (final e in JsonReader(all[name]!).mapList(key)) e['name'],
            ],
            reason: '$name: the order of the full document',
          );
          if (doc.examples.isEmpty) emptyAnswer.add(name);
        }
      }
      expect(differs, isEmpty, reason: 'api.method ≠ rpc.discover');

      // Every schema that a tree links to opens, along with everything it links
      // to.
      final opened = <String>{};
      final queue = [...deferred];
      while (queue.isNotEmpty) {
        final ref = queue.removeLast();
        if (!opened.add(ref)) continue;
        final view = ApiSchemaView(await api.schema(ref));
        expect(view.nodes, isNotEmpty, reason: ref);
        queue.addAll(view.unresolved);
      }

      _report('методи', {
        'методів у rpc.discover': all.length,
        'сторінок модулів і просторів': modules.length,
        'вузлів у деревах параметрів і результатів': nodes,
        'лише для інтерфейсу (api.module називає без опису)': clientOnly,
        'схеми, яких api.method не вкладає (відкриваються через api.schema)':
            opened.toList()..sort(),
        'методи з урізаними прикладами (бюджет api.method)': fewerExamples,
        'без прикладів у типовій відповіді (лише за exampleFrom)': emptyAnswer,
        'методи без жодного прикладу': [
          for (final m in all.values)
            if (JsonReader(m).list('examples').isEmpty &&
                JsonReader(m).list('x-errorExamples').isEmpty)
              m['name'],
        ],
      });
    },
    skip: skip,
    timeout: const Timeout(Duration(minutes: 5)),
  );

  test(
    'every type of the model of rpc.discover is reached overview → module '
    '→ schema and its page is built',
    () async {
      final model = JsonReader(asJsonMap(discover['x-model'], 'x-model'));
      // The screen shows the model of every module in the overview.
      final shown = await api.model(overview);
      final schemas = JsonReader(
        asJsonMap(discover['components'], 'components'),
      ).mapOr('schemas');
      final differs = <String>[];
      final deferred = <String>{};
      final regformsWithoutModule = <String>[];
      var pages = 0;
      for (final kind in ApiModelKind.values) {
        final key = switch (kind) {
          ApiModelKind.documents => 'documentTypes',
          ApiModelKind.catalogs => 'catalogTypes',
          ApiModelKind.reports => 'reports',
          ApiModelKind.regforms => 'regforms',
          ApiModelKind.registers => 'registers',
        };
        final all = {
          for (final i in model.mapList(key))
            JsonReader(i).requireString('code'),
        };
        final reached = {for (final i in kind.of(shown)) i.code};
        expect(
          all.difference(reached),
          isEmpty,
          reason: '$key: є в rpc.discover, немає в моделі жодного модуля',
        );
        expect(reached.difference(all), isEmpty, reason: '$key: зайві');
        expect(kind.of(shown).length, reached.length, reason: '$key: повтори');
        final schema = kind.schema;
        if (schema == null) continue;
        for (final code in all) {
          final ref = schema.ref(code);
          final purposes = <String?>[
            for (final (purpose, _) in schemaPurposes(schema)) purpose,
          ];
          for (final purpose in purposes.isEmpty ? [null] : purposes) {
            final doc = await api.schema(ref, purpose: purpose);
            expect(doc.ref, ref);
            final view = ApiSchemaView(doc);
            expect(view.nodes, isNotEmpty, reason: '$ref ($purpose)');
            deferred.addAll(view.unresolved);
            pages++;
          }
          // Without a purpose the schema is the component of the document.
          final plain = await api.schema(ref);
          if (jsonEncode(plain.schema) != jsonEncode(schemas[ref])) {
            differs.add(ref);
          }
          if (schema == ApiSchemaKind.regform && plain.module.isEmpty) {
            regformsWithoutModule.add(code);
          }
        }
      }
      expect(differs, isEmpty, reason: 'api.schema ≠ components.schemas');
      for (final name in deferred) {
        expect(
          ApiSchemaView(await api.schema('schema:$name')).nodes,
          isNotEmpty,
          reason: 'schema:$name',
        );
      }

      _report('модель', {
        'типів документів': shown.documentTypes.length,
        'довідників': shown.catalogTypes.length,
        'звітів': shown.reports.length,
        'регламентних форм': shown.regforms.length,
        'регістрів (лише перелік: api.schema їх не знає)':
            shown.registers.length,
        'побудовано сторінок схем': pages,
        'схеми, яких api.schema не вкладає': deferred.toList()..sort(),
        'регламентні форми з module = null у відповіді (модуль лише в x-form)':
            regformsWithoutModule,
      });
    },
    skip: skip,
    timeout: const Timeout(Duration(minutes: 5)),
  );

  test('the errors, the recipes and the search of the screen', () async {
    // Errors: every case in the overview has the schema of its data.
    for (final e in overview.errors) {
      final doc = await api.schema('error:${e.key}');
      expect(doc.error?.code, e.code, reason: e.key);
      ApiSchemaView(doc);
    }
    final cases = JsonReader(asJsonMap(discover['components'], 'components'))
        .mapOr('errors')
        .keys
        .toSet();
    final hinted = {for (final e in overview.errors) e.key};

    // Recipes are served by `api.guide`, not by the published document
    // (`rpc.discover` has no `x-guides`). The list has each recipe once, and
    // each one opens and calls methods that exist.
    final methods = {for (final m in discovered('methods')) m['name']};
    final listed = (await api.guides()).items;
    expect(discovered('x-guides'), isEmpty);
    expect(listed, isNotEmpty);
    expect({for (final g in listed) g.topic}.length, listed.length);
    for (final g in listed) {
      final guide = await api.guide(g.topic);
      expect(guide.steps.length, g.steps, reason: g.topic);
      for (final s in guide.steps) {
        expect(methods, contains(s.call), reason: '${g.topic}: ${s.call}');
      }
    }
    final overviewGuides = {for (final g in overview.guides) g.topic};

    // Search: for a method by its name, a type by its label and a recipe by its
    // label, the first hit opens the right page.
    final byName = await api.search('doc.post');
    expect(byName.items.first.kind, SearchItemKind.method);
    expect(byName.items.first.ref, 'doc.post');
    final byLabel = await api.search('податкова накладна');
    expect(
      byLabel.items.map((h) => h.ref),
      containsAll(['doc:vat.tax_invoice']),
    );
    final recipe = await api.search(listed.first.label);
    expect(
      recipe.items
          .where((h) => h.kind == SearchItemKind.guide)
          .map((h) => h.ref),
      contains(listed.first.topic),
    );

    // The search for «ПДФО»: every kind it returns is one the screen knows and
    // has a page for (it asks only for those: ApiDocsApi.searchKinds).
    final pdfo = await api.search('ПДФО');
    expect(pdfo.words, ['пдфо']);
    expect(pdfo.hint, contains('catalog.list'));
    expect([for (final h in pdfo.items) h.kindWire], everyElement(isNotEmpty));
    expect([
      for (final h in pdfo.items)
        if (h.kind == null || apiHitPageOf(h.kind!) == null) h.kindWire,
    ], isEmpty);
    // The same query without `kinds` (as from an agent) also finds the places
    // of the interface: the model knows each kind and reads its target, and the
    // words and the hint match those of the screen's search.
    final everything = ApiSearchResult.fromJson(
      await server!.callMap('api.search', {'query': 'ПДФО', 'limit': 50}),
    );
    expect(everything.words, pdfo.words);
    expect(everything.hint, pdfo.hint);
    expect([
      for (final h in everything.items)
        if (h.kind == null) h.kindWire,
    ], isEmpty);
    final places = [
      for (final h in everything.items)
        if (apiHitPageOf(h.kind!) == null) h,
    ];
    expect(places, isNotEmpty);
    expect([
      for (final h in places)
        if (h.target == null) h.ref,
    ], isEmpty);
    // The whole response fits in the limit: apart from the places, it is what
    // the screen gets.
    expect(everything.items, hasLength(everything.total));
    expect(everything.total, pdfo.total + places.length);
    expect(
      [
        for (final h in everything.items)
          if (apiHitPageOf(h.kind!) != null) h.ref,
      ],
      [for (final h in pdfo.items) h.ref],
    );
    // The open build has no calculation rule in the API document (the
    // explanations module of another edition adds them).
    expect([
      for (final h in pdfo.items)
        if (h.kind == SearchItemKind.calcRule) h.ref,
    ], isEmpty);
    // The params of a report, where «?» marks an optional one.
    final sales = await api.search('валовий прибуток');
    final gross = sales.items.firstWhere(
      (h) => h.ref == 'report:trade.sales_gross_profit',
    );
    expect(gross.params, ['org', 'from', 'to', 'counterparty?']);

    _report('помилки, рецепти, пошук', {
      'місць інтерфейсу за «ПДФО» без kinds (сторінки «Опису API» немає)': [
        for (final h in places) h.kindWire,
      ],
      'випадків помилок у components.errors': cases.length,
      'без підказки в api.overview': cases.difference(hinted).toList()..sort(),
      'рецептів': listed.length,
      'рецептів у api.overview (решта — api.guide)': overviewGuides.length,
      'правил LIVR з описами в x-livr.customRules (api.* їх не віддає)':
          JsonReader(asJsonMap(discover['x-livr'], 'x-livr'))
              .list('customRules')
              .length,
    });
  }, skip: skip);

  test('the models read every key of api.search and of the model of '
      'api.module', () async {
    final audit = KeyAudit();
    for (final query in ['ПДФО', 'накладна', 'ліміт доходу ФОП', 'кава']) {
      final raw = await server!.callMap('api.search', {
        'query': query,
        'limit': 50,
      });
      final search = audit.wrapMap(raw, 'search');
      ApiSearchResult.fromJson(search);
      // A caller's response carries its accessHash (the suite logs in), and
      // ApiDocsApi keeps the responses by it.
      search['accessHash'];
    }
    for (final code in modules.keys) {
      final raw = await server!.callMap('api.module', {'code': code});
      if (raw['model'] case final Map<String, Object?> model) {
        ApiModel.fromJson(audit.wrapMap(model, 'model'));
      }
    }
    expect(audit.unread(), isEmpty);
    // Not vacuous: the new keys of the search and of the model are read.
    expect(
      audit.seen,
      containsAll([
        'search.words',
        'search.hint',
        'search.items[].params',
        'search.items[].matched',
        'search.items[].whole',
        'search.items[].target',
        'model.reports[].required',
        'model.processors[].method',
        'model.sections[].label',
        // ledgerd declares no setting yet:
        // the key is read, its rows are not
        'model.settings',
      ]),
    );
  }, skip: skip);

  test('an answer is kept by its etag', () async {
    // Every level of `api.*` is an artifact: with `ifNoneMatch` the response is
    // `{etag, value}`, and a caller that holds the current `etag` gets
    // `{notModified: true, etag}`. The suite logs in, so the response is the
    // caller's own (its `etag` is kept per set of rights); `apiHash` remains
    // the content of the level, not its tag.
    final first = await server!.callMap('api.overview', {
      'ifNoneMatch': noEtag,
    });
    final etag = first['etag'];
    expect(etag, isA<String>());
    expect(etag as String, startsWith('e1:'));
    expect(first.containsKey('notModified'), isFalse);
    final value = asJsonMap(first['value'], 'api.overview value');
    expect(value['apiHash'], overview.apiHash);
    final again = await server.callMap('api.overview', {'ifNoneMatch': etag});
    expect(again['notModified'], true);
    expect(again['etag'], etag);
    expect(again.containsKey('value'), isFalse);
    // The old tag, `apiHash`, is not a tag, so the value is sent again.
    final byHash = await server.callMap('api.overview', {
      'ifNoneMatch': overview.apiHash,
    });
    expect(byHash['notModified'], isNot(true));
    expect(byHash['etag'], etag);
    expect(discover['x-apiHash'], overview.apiHash);
  }, skip: skip);

  test(
    'the fixtures of the widget tests are rewritten on request',
    () async {
      for (final (name, method, params) in fixtures) {
        final answer = await server!.rpc.call(method, params);
        File('$_fixturesDir/$name.json').writeAsStringSync(
          '${const JsonEncoder.withIndent(' ').convert(answer)}\n',
        );
      }
      // The model page needs the one-line response of every module.
      final summaries = {
        for (final m in overview.modules)
          m.code: await server!.rpc.call('api.module', {'code': m.code}),
      };
      File('$_fixturesDir/api.module.summaries.json').writeAsStringSync(
        '${const JsonEncoder.withIndent(' ').convert(summaries)}\n',
      );
    },
    skip: skip != false
        ? skip
        : Platform.environment['API_DOCS_FIXTURES_UPDATE'] == '1'
        ? false
        : 'API_DOCS_FIXTURES_UPDATE=1 переписує фікстури віджет-тестів',
  );
}
