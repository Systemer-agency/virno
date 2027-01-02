// Checks «Налаштування → Повідомлення про проблему»: the status line, the
// masked fields with «Показати», «Перевірити» of the typed tokens, «Зберегти»
// (Ctrl+S), «Скинути до вбудованих» after a confirmation, the explanation of a
// failed check with a link to its step, the «Як створити токен» hint opened
// from the keyboard with the names of the build's repositories, and the
// read-only card on another computer.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/test_app.dart';
import '../../settings_fixtures.dart';
import 'bug_report_tokens_view_harness.dart';

const _token = 'ghp_TesterClassic0000000000000000001';

JsonMap _info({String source = 'BUILT_IN', String? last4, String? login}) => {
  'source': source,
  'configured': source == 'USER',
  'last4': ?last4,
  'login': ?login,
  if (login != null) 'checkedAt': '2026-11-12T08:15:00Z',
  'builtIn': true,
};

JsonMap _state({
  JsonMap? issues,
  JsonMap? files,
  String? author,
  bool canChange = true,
}) => {
  'issues': issues ?? _info(),
  'files': files ?? _info(),
  'repo': 'test-owner/reports',
  'filesRepo': 'test-owner/report-files',
  'webUrl': 'https://github.com',
  'author': ?author,
  'canChange': canChange,
};

FakeRpc _rpc({JsonMap? state}) {
  var current = state ?? _state();
  return settingsRpc()
    ..on('bug.token.get', (_) => current)
    ..on('bug.token.set', (p) {
      current = _state(
        issues: _info(source: 'USER', last4: '0001', login: 'tester-olena'),
        files: p['filesToken'] == null
            ? _info()
            : _info(source: 'USER', last4: '0001', login: 'tester-olena'),
        author: 'tester-olena',
      );
      return {
        'state': current,
        'issues': {'ok': true, 'login': 'tester-olena'},
      };
    })
    ..on('bug.token.reset', (_) => current = _state());
}

Future<BugReportTokensViewHarness> _open(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await pumpApp(tester, rpc, location: AppRoutes.bugReportSettings);
  return app.harness(BugReportTokensViewHarness.kind);
}

void main() {
  testWidgets('the program tokens by default; a tab of «Налаштування»', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.bugReportSettings,
    );
    expect(app.screen, showsText('Повідомлення про проблему', times: null));
    final view = app.harness(BugReportTokensViewHarness.kind);
    expect(view.status.message, 'Використовуються вбудовані токени програми');
    expect(view.issuesField.label, 'Токен для повідомлень');
    expect(view.filesField.label, 'Токен для файлів');
    expect(view.issuesField.hintText, contains('test-owner/reports'));
    expect(view.saveButton.label, 'Зберегти');
    expect(view.saveButton.tooltip, contains('(Ctrl+S)'));
    // The user has saved no tokens, so there is nothing to reset.
    expect(view.resetButton.isEnabled, isFalse);
    expect(view.readOnlyNotice, isNotShown);
  });

  testWidgets('a build without reports of its own: no tokens, the page of '
      'issues instead', (tester) async {
    final rpc = _rpc();
    final info = rpc.handlerOf('system.info.get')!;
    rpc.on(
      'system.info.get',
      (p) async => {
        ...asJsonMap(await info(p)),
        'bugReports': false,
        'issuesUrl': 'https://github.com/example-org/oblik-ce/issues',
      },
    );
    final view = await _open(tester, rpc);
    expect(view.reportsOff, isShown);
    expect(
      view.reportsOff.text,
      contains('https://github.com/example-org/oblik-ce/issues'),
    );
    expect(view.issuesField, isNotShown);
    expect(view.saveButton, isNotShown);
    expect(rpc.count('bug.token.get'), 0);
  });

  testWidgets('the reports go to the server of reports of the program: no '
      'tokens, the explanation instead', (tester) async {
    final rpc = _rpc();
    final info = rpc.handlerOf('system.info.get')!;
    rpc.on(
      'system.info.get',
      (p) async => {
        ...asJsonMap(await info(p)),
        'bugReports': true,
        'bugReportsVia': 'RELAY',
      },
    );
    final view = await _open(tester, rpc);
    expect(view.reportsOff, isShown);
    expect(view.reportsOff.text, contains('сервер повідомлень virno'));
    expect(view.issuesField, isNotShown);
    expect(rpc.count('bug.token.get'), 0);
  });

  testWidgets('a token is masked, «Показати» reveals it, Ctrl+S saves it and '
      'the status names the GitHub login', (tester) async {
    final rpc = _rpc();
    final view = await _open(tester, rpc);
    await view.issuesField.enterText(_token);
    expect(view.isMasked(view.issuesField), isTrue);
    await view.revealButton(view.issuesField).tap();
    expect(view.isMasked(view.issuesField), isFalse);
    await view.revealButton(view.issuesField).tap();
    expect(view.isMasked(view.issuesField), isTrue);

    await view.issuesField.focus();
    await view.keys.save();
    expect(rpc.lastParams('bug.token.set'), {'issuesToken': _token});
    expect(
      view.status.message,
      'Повідомлення створюються від імені @tester-olena',
    );
    expect(
      view.check('issues').message,
      'Токен для повідомлень: GitHub приймає токен, власник — @tester-olena',
    );
    // The typed token is cleared from the field after saving.
    expect(view.issuesField.text, '');
    expect(view.issuesField.hintText, contains('ваш токен …0001'));
    expect(view.issuesField.hintText, contains('@tester-olena'));
  });

  testWidgets('«Перевірити» checks the typed tokens without saving and '
      'explains a failure with the link to its step', (tester) async {
    final rpc = _rpc()
      ..on(
        'bug.token.check',
        (_) => {
          'state': _state(),
          'issues': {
            'ok': false,
            'code': 'NO_REPO_ACCESS',
            'message':
                'Користувач @stranger не має доступу до репозиторію '
                'test-owner/reports: … (крок 1 підказки «Як створити токен»)',
            'step': 1,
          },
        },
      );
    final view = await _open(tester, rpc);
    await view.issuesField.enterText(_token);
    await view.checkButton.tap();
    expect(rpc.lastParams('bug.token.check'), {'issuesToken': _token});
    expect(rpc.count('bug.token.set'), 0);
    expect(view.check('issues').message, contains('не має доступу'));
    expect(view.howtoStep(1), isNotShown);
    await view.stepLink(1).tap();
    expect(view.howtoStep(1), isShown);
    expect(view.isHighlighted(1), isTrue);
    expect(view.isHighlighted(2), isFalse);
  });

  testWidgets('«Як створити токен» opens from the keyboard and names the '
      'repositories of the build', (tester) async {
    final view = await _open(tester, _rpc());
    expect(view.howto, showsText('Як створити токен'));
    expect(view.howtoStep(1), isNotShown);
    await view.howtoHeader.focus();
    await view.keys.enter();
    for (var n = 1; n <= 6; n++) {
      expect(view.howtoStep(n), isShown);
    }
    expect(
      view.howtoStep(1),
      showsTextContaining('test-owner/reports і test-owner/report-files'),
    );
    expect(view.howtoStep(2), showsTextContaining('Tokens (classic)'));
    expect(view.howtoStep(4), showsTextContaining('«repo»'));
    expect(view.howto, showsTextContaining('Право «repo» дає токенові доступ'));
    expect(view.helpLink, isShown);
    // Space closes it again
    await view.howtoHeader.focus();
    await view.keys.space();
    expect(view.howtoStep(1), isNotShown);
  });

  testWidgets('«Скинути до вбудованих» asks first', (tester) async {
    final rpc = _rpc(
      state: _state(
        issues: _info(source: 'USER', last4: '0001', login: 'tester-olena'),
        author: 'tester-olena',
      ),
    );
    final view = await _open(tester, rpc);
    expect(
      view.status.message,
      'Повідомлення створюються від імені @tester-olena',
    );
    await view.resetButton.tap();
    await view.resetQuestion.confirmButton.tap();
    expect(rpc.count('bug.token.reset'), 1);
    expect(view.status.message, 'Використовуються вбудовані токени програми');
  });

  testWidgets('on another computer the card only shows the state', (
    tester,
  ) async {
    final view = await _open(tester, _rpc(state: _state(canChange: false)));
    expect(view.readOnlyNotice, isShown);
    expect(view.issuesField.isEnabled, isFalse);
    expect(view.saveButton, isNotShown);
  });
}
