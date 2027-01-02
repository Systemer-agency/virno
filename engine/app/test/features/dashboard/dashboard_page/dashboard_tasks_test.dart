// Checks «Що зробити», the head of the desktop: the order of the rows, the
// sentence over them, the words of the states, the button of a row, the counting
// again on the way back, what could not be counted, and a phone.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/models/target.dart';
import 'package:oblik/features/dashboard/dashboard_tasks.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import '../../closing/closing_fixtures.dart';
import 'dashboard_page_harness.dart';

/// What waits in a base in the middle of March, in the order of the menu.
Map<String, JsonMap> _waiting() => {
  'engine.unposted_documents': signalView(
    'engine.unposted_documents',
    3,
    label: 'Непроведені документи',
    task: 'Провести документи',
    text: 'Реалізації товарів і послуг — 3',
    target: {'kind': 'DOCUMENT_JOURNAL', 'status': 'DRAFT'},
  ),
  'trade.overdue_receivables': signalView(
    'trade.overdue_receivables',
    1,
    label: 'Прострочена заборгованість покупців',
    task: 'Стягнути прострочені борги покупців',
    text: 'найдавніший строк — 17.01.2026',
    severity: 'WARNING',
    amount: '24000.00',
    date: '2026-01-17',
    target: {'kind': 'REPORT', 'code': 'trade.settlements'},
  ),
  'cash.rates_not_entered': signalView(
    'cash.rates_not_entered',
    1,
    label: 'Не введено курси валют',
    task: 'Ввести курси валют',
    severity: 'WARNING',
    target: {'kind': 'SETTINGS', 'tab': 'RATES'},
  ),
  'payroll.salary_overdue': signalView(
    'payroll.salary_overdue',
    2,
    label: 'Прострочена виплата зарплати',
    task: 'Виплатити зарплату',
    text: 'найдавніший строк — 07.02.2026',
    severity: 'ERROR',
    amount: '66527.77',
    date: '2026-02-07',
    overdue: 2,
    target: {'kind': 'REPORT', 'code': 'payroll.pay_terms'},
  ),
  'closing.unclosed_months': signalView(
    'closing.unclosed_months',
    2,
    label: 'Незакриті місяці',
    task: 'Закрити місяці',
    text: 'січень, лютий',
    severity: 'WARNING',
    date: '2026-01-01',
    target: {'kind': 'CLOSING'},
  ),
  'closing.failed': signalView(
    'closing.failed',
    1,
    label: 'Закриття з помилкою',
    task: 'Виправити помилки закриття',
    severity: 'ERROR',
    target: {'kind': 'CLOSING'},
  ),
  'trade.unpaid_invoices': signalView('trade.unpaid_invoices', 0),
};

FakeRpc _rpc(
  Map<String, JsonMap> signals, {
  Map<String, String> failed = const {},
  Map<String, JsonMap>? workspaces,
}) {
  final rpc = closingRpc()
    ..on('closing.month.list', (_) => compactStatus(statusMarchOpen()))
    ..onValue('doc.list', {'items': <Object?>[], 'total': 0})
    ..onValue('vat.deadline.list', <Object?>[])
    ..on('report.run', (_) => trialBalanceResult);
  fakeWorkspace(rpc, workspaces: workspaces);
  fakeSignals(rpc, signals, failed: failed);
  return rpc;
}

SectionSignals _signals(
  Map<String, JsonMap> values, {
  Map<String, String> failed = const {},
}) => SectionSignals.fromJson({
  'today': '2026-03-20',
  'horizonDays': 7,
  'signals': values.values.toList(),
  'failed': [
    for (final MapEntry(:key, :value) in failed.entries)
      {'code': key, 'label': key, 'reason': value},
  ],
});

void main() {
  test('what is overdue or fails comes first, then what needs attention, then '
      'the ordinary work; among equals the oldest date', () {
    final tasks = dashboardTasks(_signals(_waiting()));
    expect(
      [for (final t in tasks) (t.signal.code, t.state)],
      [
        ('payroll.salary_overdue', TaskState.overdue),
        ('closing.failed', TaskState.failed),
        ('closing.unclosed_months', TaskState.attention),
        ('trade.overdue_receivables', TaskState.attention),
        ('cash.rates_not_entered', TaskState.attention),
        ('engine.unposted_documents', TaskState.plain),
      ],
    );
    expect(tasks[2].counted, 'Закрити місяці (2)');
    expect(tasks[3].counted, 'Стягнути прострочені борги покупців');
  });

  test('the sentence names the first task; the check mark needs every signal '
      'counted', () {
    final many = TasksSentence.of(
      dashboardTasks(_signals(_waiting())),
      failed: 0,
    );
    expect(many.text, 'Найперше: виплатити зарплату.');
    expect(many.count, 'Усього справ: 6, прострочено: 1');
    expect(many.rest, isNull);
    expect(many.checked, isFalse);

    final none = TasksSentence.of(const [], failed: 0);
    expect(none.text, 'Нагальних справ немає.');
    expect(none.checked, isTrue);

    final unknown = TasksSentence.of(const [], failed: 2);
    expect(unknown.text, 'Не все вдалося перевірити.');
    expect(unknown.checked, isFalse);
  });

  test('inside a sentence an abbreviation keeps its capitals', () {
    expect(TasksSentence.lowerFirst('Закрити місяці'), 'закрити місяці');
    expect(TasksSentence.lowerFirst('ПДВ сплатити'), 'ПДВ сплатити');
  });

  test('a row that leads nowhere has no button', () {
    expect(taskAction(null), isNull);
    expect(taskAction(const ClosingTarget()), 'Відкрити закриття');
  });

  testWidgets('the desktop opens with the most urgent task and one black '
      'button; the signals of every section come in one call', (tester) async {
    final rpc = _rpc(_waiting());
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.tasksSentence, showsText('Найперше: виплатити зарплату.'));
    expect(dash.tasksCard, showsText('Усього справ: 6, прострочено: 1'));
    expect(dash.tasksChecked, isFalse);
    expect(dash.tasks, [
      'payroll.salary_overdue',
      'closing.failed',
      'closing.unclosed_months',
      'trade.overdue_receivables',
      'cash.rates_not_entered',
    ]);
    final first = dash.task('payroll.salary_overdue');
    for (final text in [
      'Виплатити зарплату (2)',
      'найдавніший строк — 07.02.2026',
      'Прострочено',
    ]) {
      expect(first, showsText(text), reason: text);
    }
    expect(dash.task('closing.failed'), showsText('Помилка'));
    // Only what is late or has failed says so in a word.
    expect(dash.task('closing.unclosed_months'), hidesText('Увага'));
    expect(dash.taskButton('payroll.salary_overdue').look, ButtonLook.filled);
    expect(dash.taskButton('closing.failed').look, ButtonLook.outlined);
    final calls = rpc.paramsOf('review.signal.list');
    expect(calls, hasLength(1));
    expect(calls.single.containsKey('section'), isFalse);
  });

  testWidgets('«Показати всі» shows the rows named under the first ones', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(_waiting()));
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.tasksCard, showsText('Ще 1: провести документи'));
    await dash.allTasksButton.ensureVisible();
    await dash.allTasksButton.tap();
    expect(dash.tasks.last, 'engine.unposted_documents');
    expect(dash.tasks, hasLength(6));
    expect(dash.allTasksButton.exists, isFalse);
  });

  testWidgets('the button opens the screen of the task; back on the desktop '
      'the list is counted again', (tester) async {
    final rpc = _rpc(_waiting());
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    await dash.taskButton('closing.unclosed_months').ensureVisible();
    await dash.taskButton('closing.unclosed_months').tap();
    expect(app.location, startsWith('/closing'));
    fakeSignals(rpc, {
      for (final MapEntry(:key, :value) in _waiting().entries)
        if (key != 'closing.unclosed_months') key: value,
    });
    app.router.pop();
    await tester.pumpAndSettle();
    expect(dash.tasks, isNot(contains('closing.unclosed_months')));
    expect(dash.tasks.first, 'payroll.salary_overdue');
  });

  testWidgets('nothing waits: the sentence with the check mark, no rows', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(const {}));
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.tasksSentence, showsText('Нагальних справ немає.'));
    expect(dash.tasksChecked, isTrue);
    expect(dash.tasks, isEmpty);
  });

  testWidgets('a signal that could not be counted: no check mark, the number '
      'of them and «Повторити»', (tester) async {
    final rpc = _rpc(const {}, failed: {'vat.registration_deadlines': 'збій'});
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.tasksSentence, showsText('Не все вдалося перевірити.'));
    expect(dash.tasksChecked, isFalse);
    expect(dash.tasksFailed, showsText('Не вдалося перевірити показників: 1'));
    fakeSignals(rpc, const {});
    await dash.tasksRetryButton.tap();
    expect(dash.tasksSentence, showsText('Нагальних справ немає.'));
    expect(dash.tasksChecked, isTrue);
  });

  testWidgets('a phone: the button stands under the text of its row', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(_waiting()),
      window: const Size(390, 844),
    );
    final dash = app.harness(DashboardPageHarness.kind);
    final row = dash.task('payroll.salary_overdue');
    final button = dash.taskButton('payroll.salary_overdue');
    final picture = row.first(GlassIconHarness.kind).rect;
    expect(button.rect.top, greaterThan(row.rect.top + row.rect.height / 2));
    expect(button.rect.left, lessThan(row.rect.center.dx));
    // All its words are beside the picture, one under another.
    for (final MapEntry(key: text, value: place) in row.layout.entries) {
      if (!text.startsWith('text:')) continue;
      expect(place.left, greaterThanOrEqualTo(picture.right), reason: text);
    }
    expect(button.rect.left, greaterThanOrEqualTo(picture.right));
  });

  testWidgets('no section has signals for the user: no card, nothing asked', (
    tester,
  ) async {
    final rpc = _rpc(_waiting(), workspaces: const {});
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.tasksCard.exists, isFalse);
    expect(rpc.count('review.signal.list'), 0);
  });
}
