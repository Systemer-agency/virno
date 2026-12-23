// The models of progressive discovery (`core/models/api_docs.dart`) on the
// real answers kept as fixtures: the model of a method (its kind, speed,
// effect, whether it is irreversible).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/api_docs.dart';

import '../../features/api_docs/api_docs_fixtures.dart';

void main() {
  test('the number of methods is the one the overview states; without it, '
      'the sum of the methods its modules state', () {
    final real = apiFixture('api.overview');
    final overview = ApiOverview.fromJson(real);
    expect(overview.methodsTotal, isNull);
    expect(overview.methods, 277);
    final stated = ApiOverview.fromJson({
      ...real,
      'system': {...(real['system']! as Map<String, Object?>), 'methods': 282},
    });
    expect(stated.methods, 282);
  });

  group(
    'the model of a method (x-kind, x-speed, x-effect, x-irreversible)',
    () {
      test('the Method Object says the kind, the speed of a query and the '
          'effect; nothing says «returns a draft» beyond the description', () {
        final fill = ApiMethodDoc.fromJson(
          apiFixture('api.method.trade.basis.fill'),
        );
        expect(fill.kind, ApiMethodKind.query);
        expect(fill.speed, ApiSpeed.fast);
        expect(fill.effect, ApiEffect.none);
        expect(fill.irreversible, isFalse);
        expect(fill.confirmText, isNull);
        final post = ApiMethodDoc.fromJson(apiFixture('api.method.doc.post'));
        expect(post.kind, ApiMethodKind.command);
        expect(post.speed, isNull);
        expect(post.effect, ApiEffect.ledger);
        final close = ApiMethodDoc.fromJson(
          apiFixture('api.method.closing.month.close'),
        );
        // Reopening undoes it, so the user is asked to confirm, but it is not
        // irreversible.
        expect(close.irreversible, isFalse);
        expect(close.confirmText, startsWith('Закрити місяць'));
        final status = ApiMethodDoc.fromJson(
          apiFixture('api.method.vat.erpnStatus.list'),
        );
        expect(status.speed, ApiSpeed.slowOnLargeData);
      });

      test('a module answer: the one-line record says the kind, the effect '
          'and «irreversible»; the Method Object adds the speed', () {
        final vat = ApiModule.fromJson(apiFixture('api.module.vat.full'));
        final incoming = vat.methods.singleWhere(
          (m) => m.name == 'vat.incomingInvoice.fill',
        );
        expect(incoming.kind, ApiMethodKind.query);
        expect(incoming.speed, ApiSpeed.fast);
        expect(incoming.effect, ApiEffect.none);
        final engine = ApiModule.fromJson(apiFixture('api.module.engine.full'));
        ApiMethodBrief of(String name) =>
            engine.methods.singleWhere((m) => m.name == name);
        expect(of('user.create').effect, ApiEffect.access);
        expect(of('user.create').kind, ApiMethodKind.command);
        expect(of('system.reset').effect, ApiEffect.admin);
        expect(of('system.reset').kind, ApiMethodKind.admin);
        expect(of('system.reset').irreversible, isTrue);
        expect(of('closing.month.close').confirm, isTrue);
        expect(of('closing.month.close').irreversible, isFalse);
        expect(of('doc.get').irreversible, isFalse);
      });

      test('the one-line record and the marks of a Method Object', () {
        ApiMethodBrief brief(JsonMap json) =>
            ApiMethodBrief.fromJson({'name': 'closing.month.close', ...json});
        expect(brief({'irreversible': true}).irreversible, isTrue);
        expect(brief({}).irreversible, isFalse);
        expect(brief({'confirm': true}).confirm, isTrue);
        // The record names the effect only of a method that writes the data.
        expect(brief({'kind': 'QUERY'}).effect, ApiEffect.none);
        expect(brief({'kind': 'ADMIN'}).effect, ApiEffect.admin);
        expect(brief({'kind': 'JOB'}).kind, ApiMethodKind.job);
        expect(brief({'kind': 'SOMETHING_NEW'}).kind, isNull);
        final marked = brief({'effect': 'LEDGER'}).withMarksOf({
          'name': 'closing.month.close',
          'x-kind': 'COMMAND',
          'x-effect': 'LEDGER',
          'x-confirmText': 'Закрити місяць?',
        });
        expect(marked.kind, ApiMethodKind.command);
        expect(marked.confirm, isTrue);
        expect(marked.irreversible, isFalse);
        final reset = brief({}).withMarksOf({
          'name': 'system.reset',
          'x-kind': 'ADMIN',
          'x-effect': 'ADMIN',
          'x-confirmText': 'Скинути базу?',
          'x-irreversible': 'WIPES_BASE',
        });
        expect(reset.irreversible, isTrue);
        expect(marked.speed, isNull);
        final query = brief({}).withMarksOf({
          'name': 'report.run',
          'x-kind': 'QUERY',
          'x-speed': 'DEPENDS_ON_PARAMS',
          'x-effect': 'NONE',
        });
        expect(query.speed, ApiSpeed.dependsOnParams);
      });
    },
  );

  group('a hit of api.search (L2b: the places of the interface, target)', () {
    JsonMap hit(String kind, [JsonMap more = const {}]) => {
      'kind': kind,
      'ref': 'x:y',
      'label': 'Щось',
      'module': 'engine',
      'matched': 1,
      'score': 30,
      ...more,
    };

    test('the four kinds of the interface are read by their wire names', () {
      expect(
        {
          for (final w in ['SECTION', 'PROCESSOR', 'SETTING', 'HELP_PAGE'])
            w: ApiSearchHit.fromJson(hit(w)).kind,
        },
        {
          'SECTION': SearchItemKind.section,
          'PROCESSOR': SearchItemKind.processor,
          'SETTING': SearchItemKind.setting,
          'HELP_PAGE': SearchItemKind.helpPage,
        },
      );
    });

    test('a kind this client does not know stays null with its wire name', () {
      final unknown = ApiSearchHit.fromJson(hit('SOMETHING_NEW'));
      expect(unknown.kind, isNull);
      expect(unknown.kindWire, 'SOMETHING_NEW');
    });

    test('target is kept as the server gave it: its kind and its fields', () {
      final setting = ApiSearchHit.fromJson(
        hit('SETTING', {
          'ref': 'policy:vat.method',
          'target': {
            'kind': 'SETTINGS',
            'tab': 'ACCOUNTING',
            'option': 'vat.method',
          },
        }),
      );
      expect(setting.target?.kind, 'SETTINGS');
      expect(setting.target?.fields, {
        'tab': 'ACCOUNTING',
        'option': 'vat.method',
      });
      expect(setting.target?.toJson(), {
        'kind': 'SETTINGS',
        'tab': 'ACCOUNTING',
        'option': 'vat.method',
      });

      final report = ApiSearchHit.fromJson(
        hit('REPORT', {
          'target': {
            'kind': 'REPORT',
            'code': 'trade.sales_gross_profit',
            'params': {'org': 'o-1'},
          },
        }),
      );
      expect(report.target?.fields, {
        'code': 'trade.sales_gross_profit',
        'params': {'org': 'o-1'},
      });
    });

    test('a recipe has no target; a value without kind is no target', () {
      expect(ApiSearchHit.fromJson(hit('GUIDE')).target, isNull);
      for (final bad in <Object?>[
        'SETTINGS',
        <String, Object?>{},
        {'kind': ''},
        {'tab': 'ACCOUNTING'},
      ]) {
        expect(
          ApiSearchHit.fromJson(hit('SETTING', {'target': bad})).target,
          isNull,
          reason: '$bad',
        );
      }
    });
  });

  test('the merged model lists a regulated form once: the module regforms '
      'lists every form of the build, its owner lists it too', () {
    ApiModel model(List<JsonMap> forms) =>
        ApiModel.fromJson({'regforms': forms});
    final declaration = {
      'code': 'J0200126',
      'label': 'Декларація з ПДВ',
      'module': 'vat',
    };
    final payroll = {
      'code': 'J0500110',
      'label': 'Додаток 4ДФ',
      'module': 'payroll',
    };
    final merged = ApiModel.merged([
      model([declaration, payroll]),
      model([declaration]),
      model([payroll]),
    ]);
    expect([for (final f in merged.regforms) f.code], ['J0200126', 'J0500110']);
    expect(merged.regforms.first.module, 'vat');
  });
}
