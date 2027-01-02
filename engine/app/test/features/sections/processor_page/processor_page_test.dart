import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/sections/processor_page/processor_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../section_page/section_page_harness.dart';

/// «Звітність» and «Виробництво» as a server places a module processor
/// that the client has no screen for (it has a method only).
final _sections = [
  {
    'code': 'main',
    'label': 'Головне',
    'icon': 'home',
    'order': 10,
    'help': 'main',
    'groups': <Object?>[],
  },
  {
    'code': 'production',
    'label': 'Виробництво',
    'icon': 'factory',
    'order': 50,
    'help': 'production',
    'groups': [
      {
        'code': 'processors',
        'label': 'Обробки',
        'items': [
          {
            'kind': 'PROCESSOR',
            'code': 'production.costing',
            'label': 'Калькуляція собівартості',
            'method': 'production.calculate',
            'module': 'production',
          },
        ],
      },
    ],
  },
  {
    'code': 'reporting',
    'label': 'Звітність',
    'icon': 'assessment',
    'order': 120,
    'help': 'statements',
    'groups': [
      {
        'code': 'reports',
        'label': 'Звіти',
        'items': [
          {'kind': 'REPORT', 'code': 'trial_balance', 'label': 'ОСВ'},
        ],
      },
      // Placed by the server (regforms), not added by the client.
      {
        'code': 'regulatory',
        'label': 'Регламентні',
        'items': [
          {
            'kind': 'PROCESSOR',
            'code': 'reporting.regforms',
            'label': 'Регламентована звітність (XML для ДПС)',
            'route': '/regforms',
          },
        ],
      },
    ],
  },
];

/// `api.method {name}` of a server with [methods] (Method Objects of its
/// OpenRPC document): returns the object with the requested name, or 1004 for
/// any other name.
RpcHandler _apiMethod(List<Map<String, Object?>> methods) => (params) {
  for (final m in methods) {
    if (m['name'] == params['name']) return {'apiHash': 'h', 'method': m};
  }
  throw RpcException(
    code: RpcErrorCode.notFound,
    message: 'Метод «${params['name']}» не знайдено',
  );
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.sections', _sections)
  // The Method Object of the server (`api.method`):
  // the processor form is built from the Content Descriptors of the method.
  ..on(
    'api.method',
    _apiMethod([
      {
        'name': 'production.calculate',
        'summary': 'Калькуляція собівартості випуску за місяць',
        'paramStructure': 'by-name',
        'params': [
          {
            'name': 'org',
            'summary': 'Організація',
            'required': true,
            'x-livr': ['required', 'uuid'],
          },
          {
            'name': 'period',
            'summary': 'Місяць',
            'required': true,
            'x-livr': ['required', 'period'],
          },
          {
            'name': 'post',
            'summary': 'Провести документи',
            'required': false,
            'x-livr': [
              {'default': false},
              'boolean',
            ],
          },
          {
            'name': 'note',
            'required': false,
            'x-livr': [
              'trim',
              'string',
              {'max_length': 5},
            ],
          },
        ],
        'x-kind': 'COMMAND',
        'x-effect': 'LEDGER',
      },
    ]),
  )
  ..onValue('production.calculate', {
    'message': 'Розраховано 2 продукти',
    'products': [
      {'name': 'Хліб', 'amount': '70977.38'},
      {'name': 'Батон', 'amount': '50462.62'},
    ],
  });

void main() {
  testWidgets('a module processor gets a form from its method and runs it', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/section/production');
    await app
        .harness(SectionPageHarness.kind)
        .openItem('processor', 'production.costing');
    expect(app.location, '/processor/production/production.costing');
    final processor = app.harness(ProcessorHarness.kind);
    expect(app.screen, showsText('Калькуляція собівартості', times: null));
    expect(processor.title, 'Калькуляція собівартості');
    expect(app.screen, showsText('Калькуляція собівартості випуску за місяць'));
    // The description of its one method, not the whole document of the API
    // (`rpc.discover` is megabytes).
    expect(rpc.paramsOf('api.method'), [
      {'name': 'production.calculate'},
    ]);
    expect(rpc.count('rpc.discover'), 0);
    // The working period is filled in, the organization is implied.
    expect(processor.param(WidgetHarness.kind, 'period'), showsText('03.2026'));
    expect(processor.param(WidgetHarness.kind, 'org'), isNotShown);

    // The method's own rules check the params first.
    final note = processor.param(TextFieldHarness.kind, 'note');
    await note.enterText('занадто довго');
    await processor.runButton.tap();
    expect(rpc.count('production.calculate'), 0);
    expect(
      app.screen,
      showsText('Параметр «note»: має бути не більше 5 символів', times: null),
    );

    await note.enterText('ок');
    // The names of the params are the server's (`params[].summary`).
    expect(app.screen, showsText('Провести документи'));
    await processor.param(DsCheckboxHarness.kind, 'post').toggle();
    await processor.run();
    // It changes data: confirmation first.
    expect(processor.confirmDialog, isShown);
    await processor.confirmDialog.confirm();
    expect(rpc.lastParams('production.calculate'), {
      'org': orgId,
      'period': '2026-03',
      'post': true,
      'note': 'ок',
    });
    expect(processor.result, isShown);
    expect(app.screen, showsText('message: Розраховано 2 продукти'));
    expect(processor.result, showsText('message: Розраховано 2 продукти'));
    expect(app.screen, showsText('Хліб • 70977.38'));
    expect(processor.result, showsText('Хліб • 70977.38'));
  });

  // A processor form opened on the month in its address (the target of a
  // processor with `onMonth`) is filled with that month, the working period the
  // shell took from the address.
  testWidgets('the form on the month of its address fills that month and '
      'runs the method on it', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/processor/production/production.costing?period=2026-12',
    );
    expect(app.location, '/processor/production/production.costing');
    final processor = app.harness(ProcessorHarness.kind);
    expect(processor.param(WidgetHarness.kind, 'period'), showsText('12.2026'));
    await processor.run();
    await processor.confirmDialog.confirm();
    expect(rpc.lastParams('production.calculate'), {
      'org': orgId,
      'period': '2026-12',
      'post': false,
    });
  });

  // A date and a month are typed like in any other field (`150426`, `4.2026`),
  // F4 still opens the calendar (they could only be picked).
  testWidgets('date and month parameters are typed from the keyboard', (
    tester,
  ) async {
    final rpc = _rpc()
      ..on(
        'api.method',
        _apiMethod([
          {
            'name': 'production.calculate',
            'summary': 'Калькуляція',
            'params': [
              {
                'name': 'org',
                'required': true,
                'x-livr': ['required', 'uuid'],
              },
              {
                'name': 'period',
                'required': true,
                'x-livr': ['required', 'period'],
              },
              {
                'name': 'date',
                'required': true,
                'x-livr': ['required', 'date'],
              },
            ],
            'x-kind': 'QUERY',
          },
        ]),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/processor/production/production.costing',
    );
    final processor = app.processor;
    TextFieldHarness field(String name) =>
        processor.param(TextFieldHarness.kind, name);
    expect(field('period'), isShown);
    expect(field('date'), isShown);
    expect(app.screen, showsText('31.03.2026'));
    expect(field('date').text, '31.03.2026');

    await field('period').tap();
    await field('period').enterText('4.2026');
    await field('period').commit();
    expect(app.screen, showsText('04.2026'));
    expect(field('period').text, '04.2026');
    // Tab / Enter moved on to the date; a short form typed there is
    // committed by Ctrl+Enter, which then runs the processor.
    expect(field('date').hasFocus, isTrue);
    await field('date').enterText('150426');
    await processor.run();
    expect(rpc.lastParams('production.calculate'), {
      'org': orgId,
      'period': '2026-04',
      'date': '2026-04-15',
    });

    // F4 in the date opens the calendar, as everywhere.
    await field('date').tap();
    await processor.keys.openPicker();
    expect(app.screen.datePicker, isShown);
  });

  // A processor page is a form of parameters, so the first Tab goes to the
  // first parameter, not to «←» «Назад (Esc)» of the title bar.
  testWidgets('the first Tab lands on the first parameter, not on the bar', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/processor/production/production.costing',
    );
    final processor = app.processor;
    await processor.keys.tab();
    expect(processor.param(WidgetHarness.kind, 'period').hasFocus, isTrue);

    // «←» comes before the fields: Shift+Tab from the first one.
    await processor.keys.shiftTab();
    expect(processor.backButton.hasFocus, isTrue);
    await processor.keys.tab();
    expect(processor.param(WidgetHarness.kind, 'period').hasFocus, isTrue);

    // The run button follows the fields.
    var run = false;
    for (var i = 0; i < 8 && !run; i++) {
      await processor.keys.tab();
      run = processor.runButton.hasFocus;
    }
    expect(run, isTrue);
  });

  testWidgets('«Звітність» links «Регламентована звітність»; the palette '
      'lists processors', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/section/reporting');
    expect(
      app
          .harness(SectionPageHarness.kind)
          .item('processor', 'reporting.regforms'),
      isShown,
    );
    final palette = await app.shell.openPalette();
    await palette.search('калькуляція');
    expect(app.screen, showsText('Обробка: Калькуляція собівартості'));
    expect(palette, showsText('Обробка: Калькуляція собівартості'));
    await palette.runSelected();
    expect(app.location, '/processor/production/production.costing');
  });

  // A processor's commands come from the menu item data (`actions`): the button
  // is the server's `run` with its label and hint; Esc goes back to the
  // section.
  testWidgets('the button is the command «run» of the server; Esc goes to '
      'the section', (tester) async {
    final sections = [
      for (final s in _sections)
        if (s['code'] == 'production')
          {
            ...s,
            'groups': [
              {
                'code': 'processors',
                'label': 'Обробки',
                'items': [
                  {
                    'kind': 'PROCESSOR',
                    'code': 'production.costing',
                    'label': 'Калькуляція собівартості',
                    'method': 'production.calculate',
                    'module': 'production',
                    'actions': [
                      {
                        'id': 'run',
                        'label': 'Розрахувати собівартість',
                        'scope': 'LIST',
                        'method': 'production.calculate',
                        'hint': 'Розподіляє витрати місяця на випуск',
                      },
                    ],
                  },
                ],
              },
            ],
          }
        else
          s,
    ];
    final app = await pumpApp(
      tester,
      _rpc()..onValue('meta.sections', sections),
      location: '/processor/production/production.costing',
    );
    final processor = app.processor;
    expect(processor.runButton.label, 'Розрахувати собівартість');
    expect(
      processor.runButton.tooltip,
      'Розрахувати собівартість (Ctrl+Enter). '
      'Розподіляє витрати місяця на випуск',
    );
    expect(processor.backButton.tooltip, 'Назад (Esc)');
    await processor.keys.escape();
    expect(app.location, '/section/production');
  });

  testWidgets('a 1001 of the server stands under its parameter', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'production.calculate',
        RpcException(
          code: RpcErrorCode.validation,
          message: 'Перевірте параметри',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'period', 'message': 'Місяць уже закрито'},
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/processor/production/production.costing',
    );
    final processor = app.processor;
    await processor.run();
    await processor.confirmDialog.confirm();
    expect(rpc.count('production.calculate'), 1);
    expect(
      processor.param(WidgetHarness.kind, 'period'),
      showsText('Місяць уже закрито'),
    );
    expect(processor.result, isNotShown);
  });

  testWidgets('a method the server does not describe runs without '
      'parameters', (tester) async {
    final rpc = _rpc()..on('api.method', _apiMethod([]));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/processor/production/production.costing',
    );
    final processor = app.processor;
    expect(processor.title, 'Калькуляція собівартості');
    expect(processor.param(WidgetHarness.kind, 'period'), isNotShown);
    await processor.run();
    await processor.confirmDialog.confirm();
    expect(rpc.lastParams('production.calculate'), <String, Object?>{});
    expect(processor.result, showsText('message: Розраховано 2 продукти'));
  });

  testWidgets('a failed read of the method offers a retry', (tester) async {
    var fail = true;
    final described = _rpc().handlerOf('api.method')!;
    final rpc = _rpc()
      ..on('api.method', (params) {
        if (fail) {
          throw RpcException(
            code: RpcErrorCode.internalError,
            message: 'Збій сервера',
          );
        }
        return described(params);
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/processor/production/production.costing',
    );
    final processor = app.processor;
    expect(processor.param(WidgetHarness.kind, 'period'), isNotShown);
    expect(processor.error.message, contains('Збій сервера'));
    expect(processor.error.canRetry, isTrue);
    fail = false;
    await processor.error.retry();
    expect(processor.param(WidgetHarness.kind, 'period'), showsText('03.2026'));
    expect(rpc.count('api.method'), 2);
  });

  test('a Method Object of the server gives the summary, the LIVR schema '
      'and the names of the params', () {
    final m = DiscoveredMethod.fromJson({
      'name': 'vat.taxInvoice.generate',
      'summary': 'Сформувати податкові накладні',
      'description': 'Сформувати податкові накладні; {org, period, post?}',
      'params': [
        {
          'name': 'org',
          'summary': 'Організація',
          'required': true,
          'x-livr': ['required', 'uuid'],
        },
        {
          'name': 'post',
          'required': false,
          'x-livr': [
            {'default': false},
            'boolean',
          ],
        },
      ],
      'x-kind': 'COMMAND',
      'x-effect': 'LEDGER',
    });
    expect(m.name, 'vat.taxInvoice.generate');
    expect(m.description, 'Сформувати податкові накладні');
    expect(m.readOnly, isFalse);
    expect(m.input, {
      'org': ['required', 'uuid'],
      'post': [
        {'default': false},
        'boolean',
      ],
    });
    expect(m.labels, {'org': 'Організація'});
    final params = processorParams(m.input, labels: m.labels);
    expect([for (final p in params) p.label], ['Організація', 'Провести']);
  });

  test('parameter kinds come from the rules', () {
    final params = processorParams({
      'org': ['required', 'uuid'],
      'period': ['required', 'period'],
      'date': 'date',
      'post': [
        {'default': false},
        'boolean',
      ],
      'kind': {
        'one_of': [
          ['a', 'b'],
        ],
      },
      'limit': ['integer'],
      'rows': {'list_of': 'string'},
      'name': 'string',
    });
    expect(
      [for (final p in params) p.kind],
      [
        ParamKind.org,
        ParamKind.period,
        ParamKind.date,
        ParamKind.boolean,
        ParamKind.choice,
        ParamKind.number,
        ParamKind.skip,
        ParamKind.text,
      ],
    );
    expect(params[4].choices, ['a', 'b']);
    expect(params[3].defaultValue, false);
    expect(params[1].required, isTrue);
  });

  // «←» «Назад» goes back to the section when the page was opened over it.
  // Opened directly (Ctrl+K, a reload), it also goes to its section, because
  // the parent route has no page. The same at a phone width and at 1280×700.
  for (final (name, window) in [
    ('1280×700', const Size(1280, 700)),
    ('a phone', WindowSize.phone),
  ]) {
    testWidgets('$name: «←» of a processor goes to its section, opened over '
        'it or directly', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/section/production',
        window: window,
      );
      await app
          .harness(SectionPageHarness.kind)
          .openItem('processor', 'production.costing');
      final processor = app.processor;
      await processor.backButton.tap();
      expect(app.location, '/section/production');
      expect(app.screen.page('/section/:code').backButton, isNotShown);

      app.router.go('/processor/production/production.costing');
      await app.screen.settle();
      expect(processor.backButton, isShown);
      await processor.backButton.tap();
      expect(app.location, '/section/production');

      // Alt+← from a parameter does the same.
      app.router.go('/processor/production/production.costing');
      await app.screen.settle();
      await processor.keys.tab();
      await processor.keys.back();
      expect(app.location, '/section/production');
    });
  }
}
