// Checks «Підключити ШІ-агента» (engine/docs/help/19-admin.md): read-only by
// default; the dialog says the agent acts on your behalf and sees what you see,
// personal data included; «Підключити» issues a token of the current user
// (there is no agent user). Each copy action puts the expected text on the
// clipboard: the token, the API address from `server.agentSetup.get`, the
// `api.prompt` prompt with the address and the token in their places (for a
// read-only token only). The sections of the agent channels the build serves
// come from the slot `agentChannel` (none in the program itself; a part that
// declares it takes the focus, sets the title of the prompt and supplies the
// words for a writing token). Also checks what stands in for a missing action,
// the keyboard, the window sizes, and that a bug report has neither the token
// nor the path.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/bug_report/bug_report_scope.dart';
import 'package:oblik/features/users/agent_tokens_api.dart';
import 'package:oblik/features/users/users_page/agent_connect_dialog/agent_connect_dialog.dart';
import 'package:oblik/features/users/users_slots.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_auth.dart';
import '../../../../support/test_app.dart';
import '../../../api_docs/api_docs_fixtures.dart';
import '../../../bug_report/bug_report_dialog/bug_report_dialog_harness.dart';
import 'agent_connect_dialog_harness.dart';

const _annaId = '0192f000-0000-7000-8000-0000000000c1';
const _token =
    'local.agt_0123456789abcdef0123456789abcdef_'
    'cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd';

/// A path as a real build gives it, under the home directory of a (made up) OS
/// user: exactly what must not reach a bug report.
const _path = '/home/tester-olena/oblik/ledgerd';
const _rpcUrl = 'http://127.0.0.1:17383/rpc';
const _channelUrl = 'http://127.0.0.1:17383/test-channel';

/// The shape of `api.prompt {transport: "HTTP"}`: the address and the token
/// as placeholders, JSON in single braces.
const _prompt =
    'Ви — помічник бухгалтера в програмі virno.\n\n'
    'JSON-RPC 2.0 через HTTP. Кожен виклик:\n\n'
    'POST {{url}}\n'
    'Authorization: Bearer {{token}}\n'
    'Content-Type: application/json\n\n'
    '{"jsonrpc": "2.0", "id": 1, "method": "api.overview", "params": {}}';

/// A 1×1 PNG.
final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==',
);

JsonMap _issued(JsonMap p) => {
  'token': _token,
  'id': '0123456789abcdef0123456789abcdee',
  'user': {'id': _annaId, 'name': 'Анна Коваль', 'disabled': false},
  'label': p['label'] ?? '',
  'tokenHint': 'cdcd',
  'access': p['access'],
  'createdAt': '2026-11-13T08:00:00Z',
  'createdBy': 'Анна Коваль',
  'lastUsedAt': null,
  'revokedAt': null,
  'revokedBy': null,
  'active': true,
};

/// The answer of `server.agentSetup.get` of the program: no channel of
/// agents besides the API.
const _setup = {
  'rpcUrl': _rpcUrl,
  'channels': <Object?>[],
  'executable': _path,
  'local': true,
};

/// The response of a build that serves the channel `test_channel`.
const _setupWithChannel = {
  'rpcUrl': _rpcUrl,
  'executable': _path,
  'local': true,
  'channels': [
    {'name': 'test_channel', 'url': _channelUrl},
  ],
};

/// A module made up for the test, with a part for the channel `test_channel`
/// that has the first thing to paste, its own prompt title and its own words
/// for a writing token.
final _channelModule = ClientModule(
  'test_channel',
  label: 'Канал для перевірки',
  contributes: [
    agentChannel.on(
      'test_channel',
      AgentChannelPart(
        section: (context, c) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(c.url ?? 'Канал невідомий: ${c.setupFailure}'),
            if (c.url case final url?)
              c.copyButton(
                id: 'copy-test-channel',
                label: 'Скопіювати канал',
                icon: DsIcons.link,
                text: '$url ${c.token}',
                what: 'Канал',
                autofocus: c.autofocus,
              ),
          ],
        ),
        pastesFirst: (c) => c.url != null,
        promptTitle: 'Агент без каналу: промпт',
        writeWithoutPrompt: 'Для запису — лише канал.',
      ),
    ),
  ],
);

/// What the copy actions need from the server; [setup] replaces the response of
/// `server.agentSetup.get` (`null` means the method is unknown).
FakeRpc _server(FakeRpc rpc, {JsonMap? setup = _setup}) {
  rpc
    ..on('user.agentToken.create', _issued)
    ..onValue('api.prompt', {'apiHash': 'h1', 'text': _prompt});
  if (setup != null) rpc.onValue('server.agentSetup.get', setup);
  return rpc;
}

/// The texts put on the clipboard.
List<String> _clipboard(WidgetTester tester) {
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

Future<(DialogAnswer<ConnectedAgent>, AgentConnectDialogHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  Size window = const Size(1600, 1000),
  List<ClientModule>? modules,
}) async {
  final answer = await openDialog<ConnectedAgent>(
    tester,
    (c) => showAppDialog<ConnectedAgent>(
      c,
      builder: (_) => const AgentConnectDialog(),
    ),
    rpc: rpc,
    window: window,
    modules: modules,
  );
  return (answer, ScreenHarness(tester).first(AgentConnectDialogHarness.kind));
}

/// Connects with Ctrl+Enter.
Future<void> _connect(AgentConnectDialogHarness dialog) async {
  await dialog.keys.submit();
}

void main() {
  setUp(ClientDiagnostics.instance.clear);

  testWidgets('read-only by default; the agent acts on your behalf and the '
      'limits are told before connecting', (tester) async {
    final (_, dialog) = await _open(tester, _server(FakeRpc()));
    expect(dialog.title, 'Підключити ШІ-агента');
    expect(dialog.hasId('dialog:agent-connect'), isTrue);
    for (final id in [
      'field:label',
      'field:access',
      'action:agent-connect-save',
      'action:dismiss',
    ]) {
      expect(dialog.hasId(id), isTrue, reason: id);
    }
    // No agent user to name, no boxes of personal data.
    expect(dialog.hasId('field:name'), isFalse);
    expect(dialog.hasId('field:area_payroll'), isFalse);
    expect(dialog.labelField.hasFocus, isTrue);
    expect(dialog.accessField.text, 'Лише читання');
    expect(dialog.intro.text, contains('від вашого імені'));
    expect(dialog.intro.text, contains('персональними даними працівників'));
    expect(dialog.writeWarning, isNotShown);
    expect(dialog.limits, showsTextContaining('Агент бачить усе, що бачите'));
    expect(dialog.limits, showsTextContaining('постачальнику ШІ-моделі'));
    expect(dialog.limits, showsTextContaining('від помилок агента'));
    expect(dialog.limits, showsTextContaining('на цьому самому комп'));
    expect(dialog.connectButton.label, 'Підключити (Ctrl+Enter)');

    // «Читання і запис» is a separate choice, and it shows a warning.
    await dialog.accessField.choose('Читання і запис');
    expect(dialog.writeWarning, showsTextContaining('якому довіряєте'));
    await dialog.accessField.choose('Лише читання');
    expect(dialog.writeWarning, isNotShown);
  });

  testWidgets('«Що може агент з таким токеном» opens «Опис API» on the '
      'methods that only read; a writing token has no such link', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _server(apiDocsRpc()),
      location: AppRoutes.agentConnect,
    );
    final dialog = app.screen.first(AgentConnectDialogHarness.kind);
    expect(dialog.hasId('action:agent-connect-read-methods'), isTrue);
    await dialog.accessField.choose('Читання і запис');
    expect(dialog.readMethodsButton, isNotShown);
    await dialog.accessField.choose('Лише читання');
    await dialog.readMethodsButton.tap();
    expect(app.location, '/api-docs?effect=NONE');
    expect(app.screen.hasId('dialog:agent-connect'), isFalse);
  });

  testWidgets('«Підключити» issues a read-only token of the current user; '
      'the copy actions put the token, the address of the API and the prompt '
      'on the clipboard', (tester) async {
    final copied = _clipboard(tester);
    final rpc = _server(FakeRpc());
    final (answer, dialog) = await _open(tester, rpc);
    await dialog.labelField.enterText(' Claude Desktop на ноутбуці ');
    await _connect(dialog);

    expect(rpc.count('user.create'), 0);
    expect(rpc.lastParams('user.agentToken.create'), {
      'label': 'Claude Desktop на ноутбуці',
      'access': 'READ',
    });
    expect(rpc.lastParams('api.prompt'), {'transport': 'HTTP'});
    expect(rpc.count('server.agentSetup.get'), 1);

    expect(dialog.title, 'ШІ-агента «Claude Desktop на ноутбуці» підключено');
    expect(dialog.hasId('dialog:agent-connect-result'), isTrue);
    expect(dialog.onceBanner, showsTextContaining('Токен показано лише зараз'));
    expect(
      dialog.summary.text,
      'Доступ: Лише читання. Агент діє від імені «Анна Коваль».',
    );
    expect(dialog.token.text, _token);
    expect(dialog.apiUrl.text, _rpcUrl);
    expect(dialog.noSetup, isNotShown);
    expect(dialog.noPrompt, isNotShown);
    expect(dialog, showsText('Адреса API'));
    expect(dialog, showsText('Промпт для агента'));
    expect(dialog, showsText('• Які в нас заборгованості покупців?'));
    expect(dialog, showsText('• Скільки нараховано зарплати за жовтень?'));
    expect(dialog, showsText('• Що і коли треба сплатити й подати?'));
    // The program alone has no channel of agents besides the API.
    expect(dialog.buttonLabels, [
      'Скопіювати токен',
      'Скопіювати адресу API',
      'Скопіювати промпт',
      'Готово (Ctrl+Enter)',
    ]);
    // Enter copies the prompt, the first thing to paste
    expect(dialog.focusedButtons, ['Скопіювати промпт']);

    await dialog.copyApiUrlButton.tap();
    expect(copied.last, _rpcUrl);
    expect(dialog.screen, showsText('Адресу API скопійовано'));

    await dialog.copyTokenButton.tap();
    expect(copied.last, _token);

    await dialog.copyPromptButton.tap();
    final prompt = copied.last;
    expect(prompt, contains('POST $_rpcUrl\n'));
    expect(prompt, contains('Authorization: Bearer $_token\n'));
    expect(prompt, isNot(contains('{{')));
    expect(prompt, isNot(contains('{{token}}')));
    expect(prompt, contains('"params": {}}'));

    await dialog.doneButton.tap();
    expect(answer.value?.issued.info.userId, _annaId);
    expect(answer.value?.issued.token, _token);
    expect(answer.value?.issued.info.access, TokenAccess.read);
  });

  testWidgets('«Читання і запис»: no prompt, the agent sends the requests to '
      'the address of the API itself', (tester) async {
    final copied = _clipboard(tester);
    final rpc = _server(FakeRpc());
    final (_, dialog) = await _open(tester, rpc);
    await dialog.accessField.choose('Читання і запис');
    expect(dialog.writeWarning, showsTextContaining('від вашого імені'));
    await _connect(dialog);
    expect(rpc.lastParams('user.agentToken.create'), {'access': 'WRITE'});
    expect(rpc.count('api.prompt'), 0);
    expect(dialog.title, 'ШІ-агента підключено');
    expect(
      dialog.summary.text,
      'Доступ: Читання і запис. Агент діє від імені «Анна Коваль».',
    );
    expect(dialog.copyPromptButton, isNotShown);
    expect(
      dialog.noPrompt.text,
      'Для токена «Читання і запис» промпта немає: агент сам надсилає '
      'запити на адресу API з цим токеном.',
    );
    expect(dialog.focusedButtons, ['Скопіювати токен']);
    await dialog.copyApiUrlButton.tap();
    expect(copied.last, _rpcUrl);
  });

  testWidgets('a channel the build serves without a part in the client '
      'shows nothing', (tester) async {
    final rpc = _server(FakeRpc(), setup: _setupWithChannel);
    final (_, dialog) = await _open(tester, rpc);
    await _connect(dialog);
    expect(dialog.apiUrl.text, _rpcUrl);
    expect(dialog, hidesTextContaining(_channelUrl));
    expect(dialog, showsText('Промпт для агента'));
    expect(dialog.focusedButtons, ['Скопіювати промпт']);
  });

  testWidgets('the part of a channel the build serves: after the address of '
      'the API, Enter copies it first, its title of the prompt; a writing '
      'token has its words', (tester) async {
    final copied = _clipboard(tester);
    final modules = [...clientModules, _channelModule];
    final (_, dialog) = await _open(
      tester,
      _server(FakeRpc(), setup: _setupWithChannel),
      modules: modules,
    );
    await _connect(dialog);
    expect(dialog.apiUrl.text, _rpcUrl);
    expect(dialog, showsText(_channelUrl));
    expect(dialog, showsText('Агент без каналу: промпт'));
    expect(dialog, hidesText('Промпт для агента'));
    expect(dialog.buttonLabels, [
      'Скопіювати токен',
      'Скопіювати адресу API',
      'Скопіювати канал',
      'Скопіювати промпт',
      'Готово (Ctrl+Enter)',
    ]);
    expect(dialog.hasId('action:agent-connect-copy-test-channel'), isTrue);
    expect(dialog.focusedButtons, ['Скопіювати канал']);
    await dialog.keys.enter();
    expect(copied.last, '$_channelUrl $_token');
    await dialog.doneButton.tap();

    final (_, writing) = await _open(
      tester,
      _server(FakeRpc(), setup: _setupWithChannel),
      modules: modules,
    );
    await writing.accessField.choose('Читання і запис');
    await _connect(writing);
    expect(writing.noPrompt.text, 'Для запису — лише канал.');
    expect(writing.focusedButtons, ['Скопіювати канал']);
  });

  testWidgets('a build that does not serve the channel: its part, its title '
      'and its words are not shown', (tester) async {
    final (_, dialog) = await _open(
      tester,
      _server(FakeRpc()),
      modules: [...clientModules, _channelModule],
    );
    await dialog.accessField.choose('Читання і запис');
    await _connect(dialog);
    expect(dialog, hidesTextContaining('Канал'));
    expect(dialog, showsText('Промпт для агента'));
    expect(dialog.noPrompt.text, contains('на адресу API'));
  });

  testWidgets('a server without «server.agentSetup.get»: neither the address '
      'nor a prompt, each says why; the parts of the channels say why they '
      'have nothing; the token still copies', (tester) async {
    final copied = _clipboard(tester);
    final rpc = _server(FakeRpc(), setup: null);
    final (_, dialog) = await _open(
      tester,
      rpc,
      modules: [...clientModules, _channelModule],
    );
    await _connect(dialog);
    expect(dialog.token.text, _token);
    expect(dialog.apiUrl, isNotShown);
    expect(dialog.copyApiUrlButton, isNotShown);
    expect(dialog.copyPromptButton, isNotShown);
    expect(
      dialog.noSetup,
      showsText(
        'Сервер не повідомив адреси API (Метод «server.agentSetup.get» '
        'не підтримується (FakeRpc)).',
      ),
    );
    expect(dialog, showsTextContaining('Канал невідомий: Метод'));
    expect(dialog, showsText('Агент без каналу: промпт'));
    expect(dialog.noPrompt.text, contains('Сервер не дав тексту'));
    expect(dialog.focusedButtons, ['Скопіювати токен']);
    await dialog.keys.enter();
    expect(copied.last, _token);
  });

  testWidgets('a purpose the server refuses stays under «Призначення»; a '
      'refusal that is not a field\'s is a banner, and the next Ctrl+Enter '
      'issues the token', (tester) async {
    final rpc = _server(FakeRpc());
    var answers = 0;
    rpc.on('user.agentToken.create', (p) {
      answers++;
      if (answers == 1) {
        throw const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'label',
                'message': 'Призначення: не довше за 100 символів',
              },
            ],
          },
        );
      }
      if (answers == 2) {
        throw const RpcException(
          code: RpcErrorCode.businessRule,
          message:
              'Токен ШІ-агента видає користувач, що увійшов у програму: '
              'агент діятиме від його імені',
        );
      }
      return _issued(p);
    });
    final (_, dialog) = await _open(tester, rpc);
    await _connect(dialog);
    expect(dialog.labelField.errorText, contains('100 символів'));
    await dialog.keys.submit();
    expect(dialog, showsTextContaining('що увійшов у програму'));
    await dialog.connectButton.tap();
    expect(rpc.count('user.agentToken.create'), 3);
    expect(rpc.count('user.create'), 0);
    expect(dialog.token.text, _token);
  });

  testWidgets('the keyboard: Enter between the fields, Ctrl+Enter connects, '
      'Enter and Tab copy, Esc closes', (tester) async {
    final copied = _clipboard(tester);
    final rpc = _server(FakeRpc());
    final (answer, dialog) = await _open(tester, rpc);
    final screen = dialog.screen;
    expect(screen.focusedFieldName, 'label');
    await dialog.labelField.commitText('Claude Desktop');
    expect(screen.focusedFieldName, 'access');
    await dialog.keys.submit();
    expect(rpc.lastParams('user.agentToken.create'), {
      'label': 'Claude Desktop',
      'access': 'READ',
    });

    // The result: Enter copies the prompt, the first thing to paste.
    expect(dialog.focusedButtons, ['Скопіювати промпт']);
    await dialog.keys.enter();
    expect(copied.last, contains('Authorization: Bearer $_token'));
    await dialog.keys.tab();
    expect(dialog.focusedButtons, ['Готово (Ctrl+Enter)']);
    await dialog.keys.shift(LogicalKeyboardKey.tab);
    await dialog.keys.shift(LogicalKeyboardKey.tab);
    expect(dialog.focusedButtons, ['Скопіювати адресу API']);
    await dialog.keys.press(LogicalKeyboardKey.space);
    expect(copied.last, _rpcUrl);
    await dialog.keys.escape();
    expect(answer.closed, isTrue);
    expect(dialog, isNotShown);
  });

  testWidgets('both steps read at every window size without overflow', (
    tester,
  ) async {
    for (final size in const [
      Size(1280, 700),
      Size(1440, 900),
      Size(1920, 1080),
      Size(2560, 1440),
    ]) {
      final (_, dialog) = await _open(tester, _server(FakeRpc()), window: size);
      await dialog.accessField.choose('Читання і запис');
      expect(tester.takeException(), isNull, reason: '$size form');
      await dialog.connectButton.ensureVisible();
      expect(dialog.connectButton.isVisible, isTrue, reason: '$size form');
      await _connect(dialog);
      expect(tester.takeException(), isNull, reason: '$size result');
      for (final b in [dialog.copyTokenButton, dialog.copyApiUrlButton]) {
        await b.ensureVisible();
        expect(b.isVisible, isTrue, reason: '$size ${b.label}');
      }
      await dialog.doneButton.ensureVisible();
      expect(dialog.doneButton.isVisible, isTrue, reason: '$size');
      // Live resizing re-lays the open dialog out.
      tester.view.physicalSize = const Size(1280, 700);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull, reason: '$size → 1280×700');
      await dialog.doneButton.tap();
    }
  });

  testWidgets('a bug report over the dialog: no screenshot of the token; '
      'neither the token, nor the path, nor the prompt in the context', (
    tester,
  ) async {
    var shots = 0;
    final rpc =
        _server(withAuth(standardRpc(), signedIn: annaId, baseName: 'Демо'))
          ..diagnostics = ClientDiagnostics.instance
          ..onValue('ui.prefs.get', const <String, Object?>{})
          ..on('ui.prefs.set', (_) => null)
          ..onValue('user.list', [userJson(annaId, 'Анна Коваль')])
          ..onValue('session.list', const <Object?>[])
          ..onValue('user.agentToken.list', {'items': const <Object?>[]})
          ..onValue('bug.report', {
            'number': 7,
            'url': 'https://tracker.example.com/issues/7',
            'queued': false,
            'id': '20261113-101500-abcdef',
          });
    final copied = _clipboard(tester);
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.agentConnect,
      overrides: [
        screenshotTakerProvider.overrideWithValue(() async {
          shots++;
          return _png;
        }),
      ],
    );
    final dialog = app.screen.first(AgentConnectDialogHarness.kind);
    await _connect(dialog);
    await dialog.copyApiUrlButton.tap();
    await dialog.copyPromptButton.tap();
    await dialog.copyTokenButton.tap();
    expect(copied, hasLength(3));
    expect(ClientDiagnostics.instance.secretShown, isTrue);

    await app.screen.keys.bugReport();
    final report = app.screen.bugReportDialog;
    expect(shots, 0);
    expect(report.screenshot.isChecked, isFalse);
    expect(report, showsTextContaining('на екрані був токен агента'));
    await report.titleField.enterText('Перевірка звіту');
    await app.screen.keys.submit();
    final sent = jsonEncode(rpc.lastParams('bug.report'));
    final context = asJsonMap(rpc.lastParams('bug.report')['context']);
    final calls = [
      for (final c in context['rpcCalls']! as List) asJsonMap(c)['method'],
    ];
    // The call log is present, with the calls of the dialog among them.
    expect(calls, containsAll(['user.agentToken.create', 'api.prompt']));
    expect(calls, contains('server.agentSetup.get'));
    for (final secret in [
      _token,
      'cdcdcdcdcdcdcdcd',
      _path,
      'tester-olena',
      'Authorization: Bearer',
      'Ви — помічник бухгалтера',
    ]) {
      expect(sent, isNot(contains(secret)), reason: secret);
    }
    await report.keys.escape();

    // The token gone from the screen, the screenshot is back.
    await dialog.doneButton.tap();
    expect(ClientDiagnostics.instance.secretShown, isFalse);
    expect(app.location, AppRoutes.agentTokens);
    await app.screen.keys.bugReport();
    expect(shots, 1);
    expect(app.screen.bugReportDialog.screenshot.isChecked, isTrue);
  });
}
