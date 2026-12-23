// Tests what modules add to a problem report: a module's part goes into
// `context` under its key, and «Що буде надіслано» lists its lines; a module
// that fails or does not answer in time adds nothing, and the report opens all
// the same; without a module nothing is added.
import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/features/bug_report/bug_report_context.dart';
import 'package:oblik/features/bug_report/bug_report_scope.dart';
import 'package:oblik/features/bug_report/bug_report_slots.dart';
import 'package:oblik/modules.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import 'bug_report_dialog/bug_report_dialog_harness.dart';

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==',
);

const _sent = {
  'number': 7,
  'url': 'https://example.invalid/issues/7',
  'queued': false,
  'id': '20261209-101500-abcdef',
};

ClientModule _module(List<BugReportSectionSource> sources) => ClientModule(
  'test_sections',
  label: 'Розділи звіту',
  contributes: [for (final s in sources) bugReportSections.add(s)],
);

Future<TestApp> _pump(
  WidgetTester tester,
  FakeRpc rpc,
  List<BugReportSectionSource> sources,
) => pumpApp(
  tester,
  rpc,
  modules: [...clientModules, _module(sources)],
  overrides: [screenshotTakerProvider.overrideWithValue(() async => _png)],
);

Future<BugReportSection?> _assistant(Object _) async => const BugReportSection(
  key: 'assistant',
  json: {
    'conversationId': 'c-1',
    'runs': [
      {'id': 'r-1', 'limit': 'STEP_LIMIT', 'steps': 15, 'stepLimit': 15},
    ],
  },
  summary: [('Помічник', 'розмова c-1, запусків: 1')],
);

void main() {
  testWidgets('the part of a module is sent and listed', (tester) async {
    final rpc = standardRpc()..onValue('bug.report', _sent);
    final app = await _pump(tester, rpc, [_assistant]);
    await app.screen.keys.bugReport();
    final dialog = app.screen.bugReportDialog;
    await dialog.openDetails();
    expect(dialog.summary, showsTextContaining('Помічник', times: null));
    expect(dialog.summary, showsTextContaining('розмова c-1, запусків: 1'));
    await dialog.titleField.enterText('Помічник не встиг');
    await app.screen.keys.submit();
    final context = asJsonMap(rpc.lastParams('bug.report')['context']);
    final assistant = asJsonMap(context['assistant']);
    expect(assistant['conversationId'], 'c-1');
    expect((assistant['runs']! as List).single, containsPair('steps', 15));
    // The client's part stays as it was.
    expect(context['route'], isNotNull);
  });

  testWidgets('a module that fails or is late adds nothing; the report opens', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('bug.report', _sent);
    final never = Completer<BugReportSection?>();
    final app = await _pump(tester, rpc, [
      (_) async => throw StateError('служба недоступна'),
      (_) => never.future,
    ]);
    await app.screen.keys.bugReport();
    await tester.pump(bugReportSectionWait);
    await tester.pumpAndSettle();
    final dialog = app.screen.bugReportDialog;
    expect(dialog, isShown);
    await dialog.titleField.enterText('Без помічника');
    await app.screen.keys.submit();
    final context = asJsonMap(rpc.lastParams('bug.report')['context']);
    expect(context.containsKey('assistant'), isFalse);
  });

  test('a part under a key the client has is left out', () {
    const client = BugReportContext(
      json: {'route': '/'},
      summary: [('Сторінка', '/')],
    );
    final merged = withSections(client, const [
      BugReportSection(key: 'route', json: {}, summary: [('Х', 'х')]),
      null,
      BugReportSection(key: 'assistant', json: {'a': 1}, summary: [('П', 'п')]),
    ]);
    expect(merged.json, {
      'route': '/',
      'assistant': {'a': 1},
    });
    expect(merged.summary, [('Сторінка', '/'), ('П', 'п')]);
  });

  test('a part is masked as everything the report sends', () {
    const client = BugReportContext(json: {}, summary: []);
    final merged = withSections(client, const [
      BugReportSection(
        key: 'assistant',
        json: {
          'journal': [
            {'runId': 'run-1', 'error': 'відмова для anna@example.com'},
          ],
        },
        summary: [],
      ),
    ]);
    final sent = jsonEncode(merged.json);
    expect(sent, isNot(contains('anna@example.com')));
    expect(sent, contains('run-1'));
  });
}
