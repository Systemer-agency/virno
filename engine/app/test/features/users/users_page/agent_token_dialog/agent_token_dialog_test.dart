// Checks «Видати токен агента» in isolation: the current user issues a token to
// herself, the purpose and the access go to `user.agentToken.create`, and the
// dialog says the agent acts on her behalf and sees what she sees. The token is
// shown once with «Скопіювати» and the API address from `server.agentSetup.get`
// (or why there is none), followed by the sections of the agent channels the
// build serves (the slot `agentChannel`): none in the program itself, and a
// channel without a part shows nothing. While the token is shown, a bug report
// takes no screenshot; server errors stay under their fields; everything can be
// done from the keyboard.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/users/agent_tokens_api.dart';
import 'package:oblik/features/users/users_page/agent_token_dialog/agent_token_dialog.dart';
import 'package:oblik/features/users/users_slots.dart';
import 'package:oblik/modules.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../../../support/fake_rpc.dart';
import 'agent_token_dialog_harness.dart';

const _annaId = '0192f000-0000-7000-8000-0000000000a1';
const _path = '/opt/oblik/ledgerd';
const _rpcUrl = 'http://127.0.0.1:17381/rpc';
const _otherUrl = 'http://127.0.0.1:17381/other';
const _token =
    'local.agt_0123456789abcdef0123456789abcdef_'
    'abababababababababababababababababababababababababababababababab';

Map<String, Object?> _issued(Map<String, Object?> p) => {
  'token': _token,
  'id': '0123456789abcdef0123456789abcdef',
  'user': {'id': _annaId, 'name': 'Анна Коваль', 'disabled': false},
  'label': p['label'] ?? '',
  'tokenHint': 'abab',
  'access': p['access'],
  'createdAt': '2026-11-10T08:00:00Z',
  'createdBy': 'Анна Коваль',
  'lastUsedAt': null,
  'revokedAt': null,
  'revokedBy': null,
  'active': true,
};

/// A module made up for the test with a part for the channel `test_channel`:
/// a line with the address of the channel (or why there is none) and a
/// copy button.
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
            Text(
              key: c.key('test-channel'),
              c.url ?? 'Канал невідомий: ${c.setupFailure}',
            ),
            c.copyButton(
              id: 'copy-test-channel',
              label: 'Скопіювати канал',
              icon: DsIcons.link,
              text: '${c.url} ${c.token} ${c.access.wire}',
              what: 'Канал',
            ),
          ],
        ),
      ),
    ),
  ],
);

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

Future<(DialogAnswer<IssuedAgentToken>, AgentTokenDialogHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  List<ClientModule>? modules,
}) async {
  final answer = await openDialog<IssuedAgentToken>(
    tester,
    (c) => showAppDialog<IssuedAgentToken>(
      c,
      builder: (_) => const AgentTokenDialog(),
    ),
    rpc: rpc,
    modules: modules,
  );
  return (answer, ScreenHarness(tester).first(AgentTokenDialogHarness.kind));
}

void main() {
  setUp(ClientDiagnostics.instance.clear);

  testWidgets('a READ token of your own by default; shown once with the '
      'address of the API', (tester) async {
    final copied = _clipboard(tester);
    final rpc = FakeRpc()
      ..on('user.agentToken.create', _issued)
      ..onValue('server.agentSetup.get', {
        'rpcUrl': _rpcUrl,
        'channels': const <Object?>[],
        'executable': _path,
        'local': true,
      });
    final (answer, dialog) = await _open(tester, rpc);
    expect(dialog.title, 'Видати токен агента');
    expect(dialog.accessField.text, 'Лише читання');
    // The limit: there is no permission for personal data; the agent is you.
    expect(dialog.onBehalfNote.text, contains('від вашого імені'));
    expect(
      dialog.onBehalfNote.text,
      contains('персональними даними працівників'),
    );
    expect(dialog, isNot(showsTextContaining('Без позначки')));
    expect(dialog.labelField.hasFocus, isTrue);

    await dialog.labelField.enterText(' Claude Desktop ');
    await dialog.keys.submit();
    expect(rpc.lastParams('user.agentToken.create'), {
      'label': 'Claude Desktop',
      'access': 'READ',
    });
    expect(dialog.title, 'Ваш токен ШІ-агента «Claude Desktop»');
    expect(dialog.onceBanner, showsTextContaining('Токен показано лише зараз'));
    expect(dialog.tokenField.text, _token);
    expect(dialog.apiUrlField.text, _rpcUrl);
    expect(dialog.noSetup, isNotShown);
    expect(ClientDiagnostics.instance.secretShown, isTrue);
    // The program alone has no channel of agents besides the API.
    expect(dialog.buttonLabels, [
      'Скопіювати токен',
      'Скопіювати адресу API',
      'Готово (Ctrl+Enter)',
    ]);

    await dialog.copyButton.tap();
    expect(copied.last, _token);
    expect(dialog.screen, showsText('Токен скопійовано'));
    await dialog.copyApiUrlButton.tap();
    expect(copied.last, _rpcUrl);

    await dialog.doneButton.tap();
    expect(answer.value?.token, _token);
    expect(answer.value?.info.access, TokenAccess.read);
    expect(ClientDiagnostics.instance.secretShown, isFalse);
  });

  testWidgets('a channel the build serves without a part in the client '
      'shows nothing', (tester) async {
    final rpc = FakeRpc()
      ..on('user.agentToken.create', _issued)
      ..onValue('server.agentSetup.get', {
        'rpcUrl': _rpcUrl,
        'channels': [
          {'name': 'other', 'url': _otherUrl},
        ],
        'executable': _path,
        'local': true,
      });
    final (_, dialog) = await _open(tester, rpc);
    await dialog.issueButton.tap();
    expect(dialog.apiUrlField.text, _rpcUrl);
    expect(dialog, hidesTextContaining(_otherUrl));
    expect(dialog.buttonLabels, [
      'Скопіювати токен',
      'Скопіювати адресу API',
      'Готово (Ctrl+Enter)',
    ]);
  });

  testWidgets('the part of a channel the build serves stands after the '
      'address of the API and copies with the token', (tester) async {
    final copied = _clipboard(tester);
    final rpc = FakeRpc()
      ..on('user.agentToken.create', _issued)
      ..onValue('server.agentSetup.get', {
        'rpcUrl': _rpcUrl,
        'channels': [
          {'name': 'test_channel', 'url': _otherUrl},
        ],
        'executable': _path,
        'local': true,
      });
    final (_, dialog) = await _open(
      tester,
      rpc,
      modules: [...clientModules, _channelModule],
    );
    await dialog.issueButton.tap();
    expect(dialog.apiUrlField.text, _rpcUrl);
    expect(dialog, showsText(_otherUrl));
    expect(dialog.buttonLabels, [
      'Скопіювати токен',
      'Скопіювати адресу API',
      'Скопіювати канал',
      'Готово (Ctrl+Enter)',
    ]);
    // The key is the dialog's, the id is the part's.
    await dialog.button(const Key('agent-token-copy-test-channel')).tap();
    expect(copied.last, '$_otherUrl $_token READ');
    expect(dialog.screen.snackMessages, contains('Канал скопійовано'));
  });

  testWidgets('a build that does not serve the channel: its part is not '
      'shown', (tester) async {
    final rpc = FakeRpc()
      ..on('user.agentToken.create', _issued)
      ..onValue('server.agentSetup.get', {
        'rpcUrl': _rpcUrl,
        'channels': const <Object?>[],
        'local': true,
      });
    final (_, dialog) = await _open(
      tester,
      rpc,
      modules: [...clientModules, _channelModule],
    );
    await dialog.issueButton.tap();
    expect(dialog.apiUrlField.text, _rpcUrl);
    expect(dialog, hidesTextContaining('Канал невідомий'));
    expect(dialog, hidesText('Скопіювати канал'));
  });

  testWidgets('a server without «server.agentSetup.get»: why there is no '
      'address; the parts of the channels say why they have nothing', (
    tester,
  ) async {
    final copied = _clipboard(tester);
    final rpc = FakeRpc()..on('user.agentToken.create', _issued);
    final (_, dialog) = await _open(
      tester,
      rpc,
      modules: [...clientModules, _channelModule],
    );
    await dialog.issueButton.tap();
    expect(dialog.tokenField.text, _token);
    expect(dialog.apiUrlField, isNotShown);
    expect(dialog.copyApiUrlButton, isNotShown);
    expect(
      dialog.noSetup,
      showsText(
        'Сервер не повідомив адреси API (Метод «server.agentSetup.get» '
        'не підтримується (FakeRpc)).',
      ),
    );
    expect(dialog, showsTextContaining('Канал невідомий: Метод'));
    await dialog.copyButton.tap();
    expect(copied.last, _token);
  });

  testWidgets('WRITE: only the purpose and the access go to the server', (
    tester,
  ) async {
    final rpc = FakeRpc()..on('user.agentToken.create', _issued);
    final (_, dialog) = await _open(tester, rpc);
    await dialog.accessField.choose('Читання і запис');
    // The explanation of the access is the hint of its variant: at the
    // bottom of the open list (the form has no text under a field).
    await dialog.accessField.open();
    expect(dialog.accessField.optionHint, contains('адміністрування — ніколи'));
    await dialog.accessField.open();
    await dialog.issueButton.tap();
    expect(rpc.lastParams('user.agentToken.create'), {'access': 'WRITE'});
    expect(dialog.tokenField.text, _token);
  });

  testWidgets('an error of a field stays under it', (tester) async {
    final rpc = FakeRpc()
      ..onError(
        'user.agentToken.create',
        const RpcException(
          code: 1001,
          message: 'Призначення задовге',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'label',
                'message': 'Призначення: не довше за 100 символів',
              },
            ],
          },
        ),
      );
    final (answer, dialog) = await _open(tester, rpc);
    await dialog.issueButton.tap();
    expect(dialog.labelField.errorText, contains('100 символів'));
    expect(dialog.issueButton, isShown);
    expect(answer.closed, isFalse);
  });

  testWidgets('«Система» issues no token: the refusal of the server shows', (
    tester,
  ) async {
    final rpc = FakeRpc()
      ..onError(
        'user.agentToken.create',
        const RpcException(
          code: 1006,
          message:
              'Токен ШІ-агента видає користувач, що увійшов у програму: '
              'агент діятиме від його імені',
        ),
      );
    final (answer, dialog) = await _open(tester, rpc);
    await dialog.issueButton.tap();
    expect(dialog, showsTextContaining('що увійшов у програму'));
    expect(dialog.issueButton, isShown);
    expect(answer.closed, isFalse);
  });
}
