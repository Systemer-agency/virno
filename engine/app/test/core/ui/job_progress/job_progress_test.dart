// Tests `JobProgressView` and `runJob`: a long server operation is started by
// its `<name>.start`, followed with `job.get` («Місяць 3 з 12» and a bar) and
// cancelled by «Скасувати» or Esc, without the mouse.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/api/job_runner.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/job_progress/job_progress.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_jobs.dart';
import '../../../support/fake_rpc.dart';
import 'job_progress_harness.dart';

Future<JobProgressViewHarness> _pump(
  WidgetTester tester,
  JobControl control,
) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: JobProgressView(control: control, unit: 'Місяць'),
      ),
    ),
  );
  await tester.pump();
  return ScreenHarness(tester).first(JobProgressViewHarness.kind);
}

void main() {
  test(
    'runJob starts the operation, follows its parts and gives its result',
    () async {
      final rpc = FakeRpc();
      final job = FakeJob(
        rpc,
        'integrity.repost.start',
        total: 3,
        result: {'ok': true, 'reposted': 7},
      );
      final control = JobControl();
      final seen = <String>[];
      control.progress.addListener(() {
        seen.add(JobProgressView.textOf(control.progress.value, 'Місяць'));
      });
      final result = await runJob(
        rpc,
        'integrity.repost.start',
        {'org': 'o', 'from': '2026-01-01', 'to': '2026-03-31'},
        control: control,
        pollEvery: Duration.zero,
      );
      expect(result, {'ok': true, 'reposted': 7});
      expect(job.started, {
        'org': 'o',
        'from': '2026-01-01',
        'to': '2026-03-31',
      });
      expect(seen, [
        'Місяць 1 з 3',
        'Місяць 2 з 3',
        'Місяць 3 з 3',
        'Місяць 3 з 3',
      ]);
      expect(rpc.calls.map((c) => c.method), [
        'integrity.repost.start',
        'job.get',
        'job.get',
        'job.get',
      ]);
    },
  );

  test('a task the server stopped is an error with its reason', () async {
    final rpc = FakeRpc();
    FakeJob(rpc, 'integrity.repost.start', total: 5, result: null, stopAt: 2);
    await expectLater(
      runJob(rpc, 'integrity.repost.start', const {}, pollEvery: Duration.zero),
      throwsA(
        isA<JobStopped>()
            .having((e) => e.cancelled, 'cancelled', false)
            .having((e) => e.message, 'message', contains('Зупинено')),
      ),
    );
  });

  test('a cancel asked before the start answered cancels the task', () async {
    final rpc = FakeRpc();
    final job = FakeJob(rpc, 'integrity.repost.start', total: 5, result: null);
    final control = JobControl();
    final run = runJob(
      rpc,
      'integrity.repost.start',
      const {},
      control: control,
      pollEvery: Duration.zero,
    );
    await control.cancel();
    await expectLater(
      run,
      throwsA(isA<JobStopped>().having((e) => e.cancelled, 'cancelled', true)),
    );
    expect(job.state, 'CANCELLED');
    expect(rpc.calls.where((c) => c.method == 'job.cancel'), hasLength(1));
  });

  testWidgets('the view says the part under way and the share done', (
    tester,
  ) async {
    final control = JobControl();
    addTearDown(control.dispose);
    final view = await _pump(tester, control);
    expect(view.text, 'Починаємо…');
    expect(view.share, isNull);
    control.progress.value = const JobProgress(done: 2, total: 12);
    await tester.pump();
    expect(view.text, 'Місяць 3 з 12');
    expect(view.share, closeTo(2 / 12, 1e-9));
  });

  testWidgets('«Скасувати» has the focus and Esc cancels without the mouse', (
    tester,
  ) async {
    final rpc = FakeRpc();
    final job = FakeJob(rpc, 'integrity.repost.start', total: 5, result: null);
    final control = JobControl();
    addTearDown(control.dispose);
    final view = await _pump(tester, control);
    final run = runJob(
      rpc,
      'integrity.repost.start',
      const {},
      control: control,
      pollEvery: const Duration(milliseconds: 10),
    );
    final stopped = expectLater(
      run,
      throwsA(isA<JobStopped>().having((e) => e.cancelled, 'cancelled', true)),
    );
    await tester.pump();
    expect(view.cancelButton.hasFocus, isTrue);
    await view.press(LogicalKeyboardKey.escape);
    await tester.pump(const Duration(milliseconds: 50));
    await stopped;
    expect(job.state, 'CANCELLED');
  });

  testWidgets('«Скасувати» cancels by a tap', (tester) async {
    final rpc = FakeRpc();
    final job = FakeJob(rpc, 'integrity.repost.start', total: 5, result: null);
    final control = JobControl();
    addTearDown(control.dispose);
    final view = await _pump(tester, control);
    final run = runJob(
      rpc,
      'integrity.repost.start',
      const {},
      control: control,
      pollEvery: const Duration(milliseconds: 10),
    );
    final stopped = expectLater(run, throwsA(isA<JobStopped>()));
    await tester.pump();
    await view.cancel();
    await tester.pump(const Duration(milliseconds: 50));
    await stopped;
    expect(job.state, 'CANCELLED');
  });
}
