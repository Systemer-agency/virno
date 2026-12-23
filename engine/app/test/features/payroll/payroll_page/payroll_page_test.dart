import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'payroll_page_harness.dart';

const nbsp = ' ';
const emp1 = '0192f000-0000-7000-8000-000000000501';
const emp2 = '0192f000-0000-7000-8000-000000000502';
const accrualId = '0192f000-0000-7000-8000-000000000511';

final employees = <JsonMap>[
  {
    'id': emp1,
    'code': '001',
    'name': 'Коваленко Ірина Петрівна',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {r'position$': 'Головний бухгалтер', 'salary': '20000.00'},
  },
  {
    'id': emp2,
    'code': '002',
    'name': 'Шевчук Олег Іванович',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {r'position$': 'Комірник', 'salary': '8647.00'},
  },
];

/// `payroll.employee.list` on 31.03.2026: the two employees of the month plus
/// one dismissed in February and one hired in April (not shown).
final hrEmployees = <JsonMap>[
  {
    'id': emp1,
    'code': '001',
    'name': 'Коваленко Ірина Петрівна',
    'employed': true,
    'hireDate': '2020-01-15',
    'dismissalDate': null,
    'salary': '20000.00',
    'workRate': '1',
    r'position$': 'Головний бухгалтер',
  },
  {
    'id': emp2,
    'code': '002',
    'name': 'Шевчук Олег Іванович',
    'employed': true,
    'hireDate': '2026-03-02',
    'dismissalDate': null,
    'salary': '8647.00',
    'workRate': '1',
    r'position$': 'Комірник',
  },
  {
    'id': '01900000-0000-7000-8000-0000000000e3',
    'code': '003',
    'name': 'Звільнений Петро Петрович',
    'employed': false,
    'hireDate': '2021-05-01',
    'dismissalDate': '2026-02-15',
    'salary': '15000.00',
    r'position$': 'Менеджер',
  },
  {
    'id': '01900000-0000-7000-8000-0000000000e4',
    'code': '004',
    'name': 'Новий Іван Іванович',
    'employed': false,
    'hireDate': '2026-04-01',
    'dismissalDate': null,
    'salary': '12000.00',
    r'position$': 'Водій',
  },
];

const _amountCols = [
  {'key': 'employee', 'label': 'Працівник', 'type': 'string'},
  {'key': 'accrued', 'label': 'Нараховано', 'type': 'amount'},
  {'key': 'pdfo', 'label': 'ПДФО', 'type': 'amount'},
  {'key': 'military', 'label': 'ВЗ', 'type': 'amount'},
  {'key': 'esv', 'label': 'ЄСВ', 'type': 'amount'},
  {'key': 'payable', 'label': 'До виплати', 'type': 'amount'},
];

/// Salary 20 000.00: ПДФО 18 % = 3 600.00, ВЗ 5 % = 1 000.00,
/// ЄСВ 22 % = 4 400.00, to pay 20 000 − 3 600 − 1 000 = 15 400.00.
/// Salary 8 647.00 (МЗП 2026): ПДФО 1 556.46, ВЗ 432.35, ЄСВ 1 902.34,
/// to pay 8 647 − 1 556.46 − 432.35 = 6 658.19.
final payrollSheet = <String, Object?>{
  'title': 'Розрахункова відомість',
  'subtitle': 'Березень 2026',
  'columns': _amountCols,
  'rows': [
    {
      'cells': {
        'employee': 'Коваленко Ірина Петрівна',
        'accrued': '20000.00',
        'pdfo': '3600.00',
        'military': '1000.00',
        'esv': '4400.00',
        'payable': '15400.00',
      },
      'drill': {
        'accrued': {
          'kind': 'REPORT',
          'code': 'payroll.payslip',
          'params': {'employee': emp1},
        },
      },
    },
    {
      'cells': {
        'employee': 'Шевчук Олег Іванович',
        'accrued': '8647.00',
        'pdfo': '1556.46',
        'military': '432.35',
        'esv': '1902.34',
        'payable': '6658.19',
      },
    },
  ],
  'totals': {
    'accrued': '28647.00',
    'pdfo': '5156.46',
    'military': '1432.35',
    'esv': '6302.34',
    'payable': '22058.19',
  },
};

JsonMap payslipOf(String name, String accrued) => {
  'title': 'Розрахунковий листок: $name',
  'subtitle': 'Березень 2026',
  'columns': [
    {'key': 'item', 'label': 'Вид', 'type': 'string'},
    {'key': 'amount', 'label': 'Сума', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'item': 'Оклад', 'amount': accrued},
    },
  ],
};

final taxReport = <String, Object?>{
  'title': 'Звіт з ПДФО і ЄСВ',
  'columns': [
    {'key': 'code', 'label': 'Ознака доходу', 'type': 'string'},
    {'key': 'income', 'label': 'Дохід', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'code': '101', 'income': '28647.00'},
      'drill': {
        'income': {'kind': 'DOCUMENT', 'id': accrualId},
      },
    },
  ],
};

FakeRpc payrollRpc({List<JsonMap> accruals = const []}) {
  final rpc = standardRpc()
    ..onValue('meta.reports', [
      ...reportsMeta,
      {
        'code': 'payroll.sheet',
        'label': 'Розрахункова відомість',
        'module': 'payroll',
        'params': [
          {'name': 'org', 'label': 'Організація', 'kind': 'REF'},
          {'name': 'from', 'label': 'З', 'kind': 'DATE'},
          {'name': 'to', 'label': 'По', 'kind': 'DATE'},
        ],
      },
      {
        'code': 'payroll.tax_report',
        'label': 'Звіт з ПДФО і ЄСВ',
        'module': 'payroll',
        'params': [
          {'name': 'org', 'label': 'Організація', 'kind': 'REF'},
          {'name': 'period', 'label': 'Період', 'kind': 'STRING'},
        ],
      },
    ])
    ..on('catalog.list', (p) {
      final source = switch (p['type']) {
        'organization' => organizations,
        'employee' => employees,
        _ => <JsonMap>[],
      };
      return page(source);
    })
    ..on('payroll.employee.list', (_) => hrEmployees)
    ..on('doc.list', (_) => page(accruals))
    ..on(
      'report.run',
      (p) => switch (p['code']) {
        'payroll.sheet' => payrollSheet,
        'payroll.tax_report' => taxReport,
        _ => throw const RpcException(
          code: RpcErrorCode.notFound,
          message: 'Звіт не знайдено',
        ),
      },
    )
    ..on(
      'payroll.payslip.get',
      (p) => p['employee'] == emp1
          ? payslipOf('Коваленко І. П.', '20000.00')
          : payslipOf('Шевчук О. І.', '8647.00'),
    );
  return rpc;
}

JsonMap accrualDoc({required int version, String? id}) => {
  'id': id ?? accrualId,
  'type': 'payroll.accrual',
  'org': orgId,
  'number': version == 0 ? null : 'НЗ-000003',
  'date': '2026-03-31',
  'status': 'DRAFT',
  'version': version,
  'header': {'period': '2026-03'},
  'tables': {'rows': const <Object?>[]},
  'totals': {'amount': '28647.00'},
};

const existingAccrual = <String, Object?>{
  'id': accrualId,
  'type': 'payroll.accrual',
  'typeLabel': 'Нарахування зарплати',
  'number': 'НЗ-000002',
  'date': '2026-03-31',
  'status': 'POSTED',
  'deletionMark': false,
  'total': '28647.00',
};

void main() {
  testWidgets('sheet: params follow report metadata; totals are shown', (
    tester,
  ) async {
    final rpc = payrollRpc();
    final app = await pumpApp(tester, rpc, location: '/payroll');
    final payroll = app.harness(PayrollPageHarness.kind);
    expect(rpc.lastParams('report.run'), {
      'code': 'payroll.sheet',
      'params': {'org': orgId, 'from': '2026-03-01', 'to': '2026-03-31'},
    });
    expect(app.screen, showsText('Розрахункова відомість', times: null));
    expect(app.screen, showsText('15${nbsp}400,00'));
    expect(app.screen, showsText('6${nbsp}658,19'));
    final totals = payroll.report.totals;
    expect(totals, showsText('22${nbsp}058,19'));
    expect(totals, showsText('6${nbsp}302,34'));
    expect(
      app.screen,
      showsTextContaining('Нарахування за березень 2026 ще не створено'),
    );
    expect(rpc.lastParams('doc.list'), {
      'org': orgId,
      'types': ['payroll.accrual'],
      'from': '2026-03-01',
      'to': '2026-03-31',
      'limit': 50,
      'offset': 0,
    });
  });

  testWidgets('calculate opens the unsaved payroll_accrual draft', (
    tester,
  ) async {
    final rpc = payrollRpc()
      ..onValue('payroll.preview', accrualDoc(version: 0));
    final app = await pumpApp(tester, rpc, location: '/payroll');
    await app.harness(PayrollPageHarness.kind).calculateButton.tap();
    expect(rpc.lastParams('payroll.preview'), {
      'org': orgId,
      'period': '2026-03',
    });
    expect(app.location, '/documents/new/payroll.accrual');
  });

  testWidgets('calculate opens a saved draft by id (Ctrl+Enter)', (
    tester,
  ) async {
    final rpc = payrollRpc()
      ..onValue('payroll.preview', accrualDoc(version: 1));
    final app = await pumpApp(tester, rpc, location: '/payroll');
    await app.screen.keys.submit();
    expect(rpc.count('payroll.preview'), 1);
    expect(app.location, '/documents/$accrualId');
  });

  testWidgets('an existing accrual is shown and recalculation asks first', (
    tester,
  ) async {
    final rpc = payrollRpc(accruals: [existingAccrual])
      ..onValue('payroll.preview', accrualDoc(version: 0));
    final app = await pumpApp(tester, rpc, location: '/payroll');
    final payroll = app.harness(PayrollPageHarness.kind);
    expect(
      payroll.accrual(accrualId),
      showsText('НЗ-000002 від 31.03.2026 • Проведено • 28${nbsp}647,00'),
    );

    await payroll.calculateButton.tap();
    final dialog = payroll.recalcDialog;
    expect(dialog.title, 'Розрахувати зарплату ще раз?');
    expect(app.screen, showsText('Розрахувати зарплату ще раз?'));
    expect(dialog, showsText('• НЗ-000002 від 31.03.2026 — Проведено'));
    await dialog.cancel();
    expect(rpc.count('payroll.preview'), 0);

    await payroll.calculateButton.tap();
    await payroll.recalcConfirmButton.tap();
    expect(rpc.count('payroll.preview'), 1);
    expect(app.location, '/documents/new/payroll.accrual');
  });

  testWidgets('the accrual chip opens the document', (tester) async {
    final rpc = payrollRpc(accruals: [existingAccrual]);
    final app = await pumpApp(tester, rpc, location: '/payroll');
    await app.harness(PayrollPageHarness.kind).accrual(accrualId).tap();
    expect(app.location, '/documents/$accrualId');
  });

  testWidgets('calculation errors are reported', (tester) async {
    final rpc = payrollRpc()
      ..onError(
        'payroll.preview',
        const RpcException(
          code: RpcErrorCode.periodLocked,
          message: 'Період закритий: зміни до 31.03.2026 заборонено',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/payroll');
    await app.harness(PayrollPageHarness.kind).calculateButton.tap();
    expect(
      app.screen,
      showsText('Період закритий: зміни до 31.03.2026 заборонено'),
    );
    expect(app.location, '/payroll');
  });

  testWidgets('no hired employee: the message names them and offers '
      '«Прийняття на роботу»', (tester) async {
    const message =
        'За жовтень 2026 немає нарахувань: в організації немає працівників, '
        'які працювали в цьому місяці. Не прийнято на роботу: Коваленко '
        'Тарас Петрович. Проведіть документ «Прийняття на роботу» (Кадри) '
        'або, якщо працівника взято на облік з іншої програми, вкажіть «Дату '
        'прийняття» в його картці';
    final rpc = payrollRpc()
      ..onError(
        'payroll.preview',
        const RpcException(
          code: RpcErrorCode.businessRule,
          message: message,
          data: {
            'kind': 'NOT_HIRED',
            'employees': [
              {'id': 'e1', 'name': 'Коваленко Тарас Петрович'},
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/payroll');
    await app.harness(PayrollPageHarness.kind).calculateButton.tap();
    final snack = app.screen.snack;
    expect(snack.message, message);
    expect(snack.actionLabel, 'Прийняття на роботу');
    await snack.tapAction();
    expect(app.location, '/documents/new/hr.hire');
  });

  testWidgets('payslips: one per employee, switched from the list', (
    tester,
  ) async {
    final rpc = payrollRpc();
    final app = await pumpApp(tester, rpc, location: '/payroll?tab=payslips');
    final payroll = app.harness(PayrollPageHarness.kind);
    expect(rpc.lastParams('payroll.payslip.get'), {
      'org': orgId,
      'period': '2026-03',
      'employee': emp1,
    });
    expect(app.screen, showsText('Розрахунковий листок: Коваленко І. П.'));
    expect(app.screen, showsText('20${nbsp}000,00'));
    expect(app.screen, showsText('Головний бухгалтер'));
    expect(rpc.lastParams('payroll.employee.list'), {
      'org': orgId,
      'date': '2026-03-31',
    });
    expect(app.screen, hidesText('Звільнений Петро Петрович'));
    expect(app.screen, hidesText('Новий Іван Іванович'));

    await payroll.employees.rowWithText('Шевчук Олег Іванович').select();
    expect(rpc.lastParams('payroll.payslip.get')['employee'], emp2);
    expect(app.screen, showsText('Розрахунковий листок: Шевчук О. І.'));
    expect(app.screen, showsText('8${nbsp}647,00'));

    // Keyboard: ↑ returns to the first employee.
    await payroll.keys.press(LogicalKeyboardKey.arrowUp);
    expect(app.screen, showsText('Розрахунковий листок: Коваленко І. П.'));
  });

  testWidgets('payslips on a phone: the list stands above the payslip', (
    tester,
  ) async {
    final rpc = payrollRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/payroll?tab=payslips',
      window: WindowSize.phone,
    );
    final payroll = app.harness(PayrollPageHarness.kind);
    expect(app.screen, showsText('Розрахунковий листок: Коваленко І. П.'));
    expect(
      payroll.employees.rect.bottom,
      lessThanOrEqualTo(payroll.report.rect.top),
    );
    await payroll.employees.rowWithText('Шевчук Олег Іванович').select();
    expect(app.screen, showsText('Розрахунковий листок: Шевчук О. І.'));
  });

  testWidgets(
    'tax report uses its declared params and drills to the document',
    (tester) async {
      final rpc = payrollRpc()..onValue('doc.get', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/payroll?tab=tax');
      expect(rpc.lastParams('report.run'), {
        'code': 'payroll.tax_report',
        'params': {'org': orgId, 'period': '2026-03'},
      });
      await app
          .harness(PayrollPageHarness.kind)
          .report
          .cellAt('0', 'income')
          .tap();
      expect(app.location, '/documents/$accrualId');
    },
  );

  testWidgets('sheet drill-down opens the generic report viewer', (
    tester,
  ) async {
    final rpc = payrollRpc();
    final app = await pumpApp(tester, rpc, location: '/payroll');
    await app
        .harness(PayrollPageHarness.kind)
        .report
        .cellAt('0', 'accrued')
        .tap();
    expect(Uri.parse(app.location).path, '/reports/payroll.payslip');
    expect(Uri.parse(app.location).queryParameters, {
      'org': orgId,
      'from': '2026-03-01',
      'to': '2026-03-31',
      'employee': emp1,
      'run': '1',
    });
  });

  testWidgets('report errors show retry', (tester) async {
    final rpc = payrollRpc()
      ..onError(
        'report.run',
        const RpcException(
          code: RpcErrorCode.internalError,
          message: 'Модуль зарплати недоступний',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/payroll');
    final payroll = app.harness(PayrollPageHarness.kind);
    expect(app.screen, showsText('Модуль зарплати недоступний'));
    rpc.on('report.run', (_) => payrollSheet);
    await payroll.error.retry();
    expect(app.screen, showsText('15${nbsp}400,00'));
  });
}
