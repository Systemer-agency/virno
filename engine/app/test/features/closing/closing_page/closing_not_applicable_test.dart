import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/closing/closing_models.dart';
import 'package:oblik/features/closing/closing_steps_view.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

/// Registered steps with their modules (`meta.closingSteps`).
final _meta = <JsonMap>[
  {
    'code': 'period_checks',
    'label': 'Перевірки періоду',
    'order': 5,
    'module': 'closing',
  },
  {
    'code': 'fop.income_check',
    'label': 'ФОП: перевірка книги доходів',
    'order': 15,
    'module': 'fop',
  },
  {
    'code': 'fop.limit_check',
    'label': 'ФОП: ліміт доходу',
    'order': 16,
    'module': 'fop',
  },
  {
    'code': 'assets.depreciation',
    'label': 'Нарахування амортизації',
    'order': 20,
    'module': 'assets',
  },
  {
    'code': 'retail.checks',
    'label': 'Роздріб: перевірки',
    'order': 26,
    'module': 'retail',
  },
  {
    'code': 'production.level_1',
    'label': 'Виробництво: рівень 1',
    'order': 34,
    'module': 'production',
  },
  {
    'code': 'production.final_check',
    'label': 'Виробництво: контроль',
    'order': 39,
    'module': 'production',
  },
  {
    'code': 'close_income_expense',
    'label': 'Закриття доходів і витрат',
    'order': 70,
    'module': 'closing',
  },
  {
    'code': 'closing.profit_tax',
    'label': 'Податок на прибуток',
    'order': 80,
    'scope': 'QUARTER_END',
    'module': 'closing',
  },
];

/// A step of a general-system trading ТОВ without production and shops (the
/// demo «Приклад Трейд»); [na] is the reason the server marks it with
/// (`notApplicable`, `engine::closing::applicability`).
ClosingStepState _s(
  String code,
  ClosingStepStatus status, {
  int movements = 0,
  bool diagnostic = false,
  String? na,
}) => ClosingStepState(
  code: code,
  status: status,
  movements: movements,
  notApplicable: na,
  diagnostics: [
    if (diagnostic)
      Diagnostic.fromJson({
        'severity': 'WARNING',
        'code': 'fop_book_gap',
        'message': 'Є записи книги доходів без документа',
      }),
  ],
);

void main() {
  // The server decides which module applies to which organization
  // (`engine::closing::applicability`, whose Rust tests carry the cases); the
  // client folds what the server marks.
  group('steps the server marks as not applicable', () {
    const fop = 'ФОП і єдиний податок';
    test('the marked steps are folded, with the reasons of the server', () {
      final steps = [
        _s('period_checks', ClosingStepStatus.done),
        _s('fop.income_check', ClosingStepStatus.skipped, na: fop),
        // A step of a not-applicable module that found something is not
        // marked by the server and is shown.
        _s('fop.limit_check', ClosingStepStatus.skipped, diagnostic: true),
        _s(
          'retail.checks',
          ClosingStepStatus.pending,
          na: 'роздрібна торгівля',
        ),
        _s('production.level_1', ClosingStepStatus.done, movements: 2),
        _s(
          'production.final_check',
          ClosingStepStatus.skipped,
          na: 'виробництво',
        ),
        _s('close_income_expense', ClosingStepStatus.skipped),
      ];
      expect(notApplicableCodes(steps), {
        'fop.income_check',
        'retail.checks',
        'production.final_check',
      });
      final split = splitApplicableSteps(steps);
      expect(
        [for (final s in split.shown) s.code],
        [
          'period_checks',
          'fop.limit_check',
          'production.level_1',
          'close_income_expense',
        ],
      );
      expect(
        [for (final s in split.hidden) s.code],
        ['fop.income_check', 'retail.checks', 'production.final_check'],
      );
      expect(
        notApplicableSummary(split.hidden),
        'Не застосовуються до організації: 3 кроки (ФОП і єдиний податок, '
        'роздрібна торгівля, виробництво)',
      );
    });

    test('the run summary keeps «пропущено» for applicable steps only', () {
      final r = ClosingRunResult(
        steps: [
          _s('period_checks', ClosingStepStatus.done),
          _s('fop.income_check', ClosingStepStatus.skipped, na: fop),
          _s('fop.limit_check', ClosingStepStatus.skipped, na: fop),
          _s(
            'production.level_1',
            ClosingStepStatus.skipped,
            na: 'виробництво',
          ),
          _s('close_income_expense', ClosingStepStatus.skipped),
        ],
      );
      expect(
        runSummary(r, notApplicable: notApplicableCodes(r.steps)),
        'Кроків: 2 · виконано 1 · пропущено 1 · проводок 0 · '
        'рухів регістрів 0 · '
        'не застосовуються 3',
      );
      expect(
        runSummary(r),
        'Кроків: 5 · виконано 1 · пропущено 4 · проводок 0 · '
        'рухів регістрів 0',
      );
    });
  });

  testWidgets('the closing page folds the steps that do not apply to the '
      'organization and shows them on demand', (tester) async {
    final rpc = closingRpc(
      status: {
        'months': [
          monthJson(
            '2026-03',
            'OPEN',
            steps: [
              stepJson('period_checks', 'Перевірки періоду', 'DONE'),
              {
                ...stepJson(
                  'fop.income_check',
                  'ФОП: перевірка книги доходів',
                  'SKIPPED',
                ),
                'notApplicable': 'ФОП і єдиний податок',
              },
              {
                ...stepJson('fop.limit_check', 'ФОП: ліміт доходу', 'SKIPPED'),
                'notApplicable': 'ФОП і єдиний податок',
              },
              {
                ...stepJson('retail.checks', 'Роздріб: перевірки', 'SKIPPED'),
                'notApplicable': 'роздрібна торгівля',
              },
              {
                ...stepJson(
                  'production.level_1',
                  'Виробництво: рівень 1',
                  'SKIPPED',
                ),
                'notApplicable': 'виробництво',
              },
              {
                ...stepJson(
                  'production.final_check',
                  'Виробництво: контроль',
                  'SKIPPED',
                ),
                'notApplicable': 'виробництво',
              },
              stepJson(
                'close_income_expense',
                'Закриття доходів і витрат',
                'DONE',
              ),
            ],
          ),
        ],
      },
    )..onValue('meta.closingSteps', _meta);
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = app.harness(ClosingPageHarness.kind);

    expect(app.screen, showsText('Закриття доходів і витрат'));
    expect(app.screen, hidesText('ФОП: перевірка книги доходів'));
    expect(app.screen, hidesText('Виробництво: рівень 1'));
    expect(
      app.screen,
      showsText(
        'Не застосовуються до організації: 5 кроків (ФОП і єдиний податок, '
        'роздрібна торгівля, виробництво)',
      ),
    );
    expect(
      closing.notApplicable.value,
      'Не застосовуються до організації: 5 кроків (ФОП і єдиний податок, '
      'роздрібна торгівля, виробництво)',
    );

    await closing.notApplicableToggle.tap();
    expect(app.screen, showsText('ФОП: перевірка книги доходів'));
    expect(app.screen, showsText(notApplicableLabel, times: 5));
    expect(app.screen, showsText('Сховати'));
    expect(closing.notApplicableToggle.label, 'Сховати');
  });
}
