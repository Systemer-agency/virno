import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/config/server_config.dart';
import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../auth/auth_controller.dart';

/// Where the conversation goes: what the server's extension says of itself
/// (`auth.status.get` → `extensions.helper`).
typedef HelperService = ({String provider, String model});

/// The language model of the server; `null` on a server without one, where the
/// helper answers with the pages of the help.
final helperServiceProvider = Provider<HelperService?>((ref) {
  final status = ref.watch(
    authProvider.select((a) => a.status?.extension('helper')),
  );
  if (status == null) return null;
  final r = JsonReader(status);
  final provider = r.optString('provider');
  if (provider == null) return null;
  return (provider: provider, model: r.optString('model') ?? '');
});

/// One thing the helper asks the client to read.
final class HelperCall {
  const HelperCall({required this.id, required this.tool, this.arguments});

  final String id;
  final String tool;

  /// `null`: the model wrote something that is not a JSON object.
  final JsonMap? arguments;
}

/// The next message of the helper.
final class HelperReply {
  const HelperReply({
    required this.text,
    required this.turn,
    required this.end,
    this.calls = const [],
  });

  factory HelperReply.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HelperReply(
      text: r.optString('text') ?? '',
      turn: r.optString('turn') ?? '',
      // An unknown code of a newer server reads as an answer: its text is
      // shown.
      end: HelperEnd.parse(r.optString('end')) ?? HelperEnd.answer,
      calls: [
        for (final c in r.mapList('calls'))
          HelperCall(
            id: JsonReader(c).requireString('id'),
            tool: JsonReader(c).requireString('tool'),
            arguments: JsonReader(c).optMap('arguments'),
          ),
      ],
    );
  }

  final String text;

  /// The message as the provider wants it back, sent with the next call as it
  /// is.
  final String turn;

  /// What the client does next.
  final HelperEnd end;
  final List<HelperCall> calls;
}

/// The transports of the helper: [person] calls the server as the signed-in
/// person, [reader] with a token that only reads.
///
/// They are apart from `rpcProvider` for two reasons. A conversation does not
/// belong in the log of calls a bug report takes with it. And a question that
/// got no answer is not sent again by itself: every one costs money.
typedef HelperTransport = ({
  Rpc person,
  Rpc Function(String? Function() token) reader,
});

/// The longest wait for an answer of the model; the server gives up earlier and
/// says why.
const helperTimeout = Duration(minutes: 2);

/// The transports of the helper; tests give their own.
final helperTransportProvider = Provider<HelperTransport>((ref) {
  final endpoint = ServerConfig.rpcUri(ref.watch(serverUrlProvider));
  final http = ref.watch(httpClientProvider);
  final local = ref.watch(localTokenProvider);
  final session = ref.watch(sessionTokenProvider);
  Rpc of(String? Function() token) => HttpRpcClient(
    endpoint: endpoint,
    client: http,
    tokenOf: token,
    localToken: local,
    timeout: helperTimeout,
    methodKinds: const RpcMethodKinds(
      serverWrites: {'helper.reply', 'session.agentToken.create'},
    ),
  );
  return (person: of(() => session.value), reader: of);
});

/// `helper.reply`.
final class HelperApi {
  const HelperApi(this._rpc);

  final Rpc _rpc;

  /// The next message in the conversation [messages].
  Future<HelperReply> reply(List<JsonMap> messages) async =>
      HelperReply.fromJson(
        asJsonMap(await _rpc.call('helper.reply', {'messages': messages})),
      );
}

final helperApiProvider = Provider<HelperApi>(
  (ref) => HelperApi(ref.watch(helperTransportProvider).person),
);
