import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';

/// How an agent reaches this running server (`server.agentSetup.get`): the real
/// address of `POST /rpc`, the agent channels this build serves besides it
/// ([channels]: a name and an address each; none in a build without them) and
/// the path of the running `ledgerd` (only for a caller on the computer running
/// the program).
///
/// The path contains the OS user name, so it lives only in the dialog that
/// shows it and in the clipboard: never in the call log, a bug report or the
/// preferences.
class AgentSetup {
  const AgentSetup({
    required this.rpcUrl,
    this.channels = const [],
    this.executable,
    this.local = false,
  });

  factory AgentSetup.fromJson(JsonMap json) {
    final r = JsonReader(json);
    String? nonEmpty(String key) {
      final v = r.optString(key)?.trim();
      return v == null || v.isEmpty ? null : v;
    }

    return AgentSetup(
      rpcUrl: r.stringOr('rpcUrl', ''),
      channels: [
        for (final c in r.mapList('channels')) ?AgentChannel.fromJson(c),
      ],
      executable: nonEmpty('executable'),
      local: r.boolOr('local', false),
    );
  }

  /// The address of `POST /rpc`, used as `{{url}}` in the prompt.
  final String rpcUrl;

  /// The channels of agents the build serves besides `POST /rpc`, in the
  /// order of the server.
  final List<AgentChannel> channels;

  /// The path of the running `ledgerd`; `null` when the program was opened from
  /// another computer, so the path is unknown here.
  final String? executable;

  /// The client runs on the computer of the server.
  final bool local;

  /// The address of channel [name]; `null` if the build has no such channel.
  String? channelUrl(String name) => [
    for (final c in channels)
      if (c.name == name) c.url,
  ].firstOrNull;
}

/// An agent channel that a build serves: its name (the key of its part in the
/// token dialogs, `agentChannel` in `users_slots.dart`) and its address.
class AgentChannel {
  const AgentChannel({required this.name, required this.url});

  /// `null` for an entry without a name or an address.
  static AgentChannel? fromJson(JsonMap json) {
    final r = JsonReader(json);
    final name = r.stringOr('name', '').trim();
    final url = r.stringOr('url', '').trim();
    if (name.isEmpty || url.isEmpty) return null;
    return AgentChannel(name: name, url: url);
  }

  final String name;
  final String url;
}

/// The token dialogs' text when `server.agentSetup.get` failed; [message] is
/// the error's message, or `null` if there is none.
String noAgentSetupText(String? message) =>
    'Сервер не повідомив адреси API${message == null ? '' : ' ($message)'}.';

/// The places of the address and the token in the text of
/// `api.prompt {transport: "HTTP"}` (`engine::…::openrpc::prompt`).
const promptUrlPlaceholder = '{{url}}';
const promptTokenPlaceholder = '{{token}}';

/// [text] of `api.prompt` with the address and the token in their places.
String promptWith(String text, {required String url, required String token}) =>
    text
        .replaceAll(promptUrlPlaceholder, url)
        .replaceAll(promptTokenPlaceholder, token);

/// `server.agentSetup.get` and `api.prompt`: what a user copies to connect an
/// LLM agent.
class AgentSetupApi {
  const AgentSetupApi(this.rpc);

  final Rpc rpc;

  /// `server.agentSetup.get {}` (people only, not agents).
  Future<AgentSetup> setup() async => AgentSetup.fromJson(
    asJsonMap(await rpc.call('server.agentSetup.get'), 'server.agentSetup.get'),
  );

  /// The text of `api.prompt {transport: "HTTP"}`: the instruction for an
  /// agent that sends the requests itself, with [promptUrlPlaceholder] and
  /// [promptTokenPlaceholder].
  Future<String> httpPrompt() async => JsonReader(
    asJsonMap(
      await rpc.call('api.prompt', {'transport': PromptTransport.http.wire}),
      'api.prompt',
    ),
  ).stringOr('text', '');
}

final agentSetupApiProvider = Provider<AgentSetupApi>(
  (ref) => AgentSetupApi(ref.watch(rpcProvider)),
);
