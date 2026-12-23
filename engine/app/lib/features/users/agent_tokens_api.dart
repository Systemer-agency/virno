import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';

// Re-exports the generated enum of agent token access.
export '../../core/models/server_enums.g.dart' show TokenAccess;

/// The label of an agent token's access ([TokenAccess]: `READ` allows only
/// methods that change nothing; `WRITE` also allows data and the books, never
/// administration).
extension TokenAccessLabel on TokenAccess {
  String get label => switch (this) {
    TokenAccess.read => 'Лише читання',
    TokenAccess.write => 'Читання і запис',
  };
}

/// [TokenAccess.parse] with the fallback of the client: an unknown access is
/// [TokenAccess.read].
TokenAccess tokenAccessOf(String? wire) =>
    TokenAccess.parse(wire) ?? TokenAccess.read;

/// A token of an AI agent as `user.agentToken.list` shows it (never the
/// secret). It belongs to the user who issued it: the agent acts on that
/// user's behalf and sees what the user sees.
class AgentTokenInfo {
  const AgentTokenInfo({
    required this.id,
    required this.userId,
    required this.userName,
    required this.label,
    required this.tokenHint,
    required this.access,
    this.createdAt,
    this.createdBy = '',
    this.lastUsedAt,
    this.revokedAt,
    this.revokedBy,
    this.active = true,
  });

  factory AgentTokenInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final user = JsonReader(r.mapOr('user'));
    return AgentTokenInfo(
      id: r.stringOr('id', ''),
      userId: user.stringOr('id', ''),
      userName: user.stringOr('name', ''),
      label: r.stringOr('label', ''),
      tokenHint: r.stringOr('tokenHint', ''),
      access: tokenAccessOf(r.optString('access')),
      createdAt: r.optString('createdAt'),
      createdBy: r.stringOr('createdBy', ''),
      lastUsedAt: r.optString('lastUsedAt'),
      revokedAt: r.optString('revokedAt'),
      revokedBy: r.optString('revokedBy'),
      active: r.boolOr('active', true),
    );
  }

  final String id;

  /// The user the token belongs to.
  final String userId;
  final String userName;
  final String label;

  /// The last 4 characters of the token.
  final String tokenHint;
  final TokenAccess access;
  final String? createdAt;
  final String createdBy;
  final String? lastUsedAt;
  final String? revokedAt;
  final String? revokedBy;

  /// Not revoked and the user is enabled.
  final bool active;

  bool get revoked => revokedAt != null;
}

/// A token just issued: [token] is shown once.
class IssuedAgentToken {
  const IssuedAgentToken(this.token, this.info);

  final String token;
  final AgentTokenInfo info;
}

/// `user.agentToken.*`: users issue tokens to themselves and see and revoke
/// their own; the tokens of other users need the permission to administer
/// users. An agent manages none.
class AgentTokensApi {
  const AgentTokensApi(this.rpc);

  final Rpc rpc;

  /// `user.agentToken.list {includeRevoked}`: the tokens of every user if the
  /// caller may administer users, otherwise only the caller's own.
  Future<List<AgentTokenInfo>> list({bool includeRevoked = false}) async {
    final r = JsonReader(
      asJsonMap(
        await rpc.call('user.agentToken.list', {
          'includeRevoked': includeRevoked,
        }),
        'user.agentToken.list',
      ),
    );
    return [for (final t in r.mapList('items')) AgentTokenInfo.fromJson(t)];
  }

  /// `user.agentToken.create`: a token of the current user, the token in
  /// the answer only.
  Future<IssuedAgentToken> create({
    required String label,
    required TokenAccess access,
  }) async {
    final json = asJsonMap(
      await rpc.call('user.agentToken.create', {
        if (label.isNotEmpty) 'label': label,
        'access': access.wire,
      }),
      'user.agentToken.create',
    );
    return IssuedAgentToken(
      JsonReader(json).stringOr('token', ''),
      AgentTokenInfo.fromJson(json),
    );
  }

  /// `user.agentToken.revoke {id}`.
  Future<AgentTokenInfo> revoke(String id) async => AgentTokenInfo.fromJson(
    asJsonMap(
      await rpc.call('user.agentToken.revoke', {'id': id}),
      'user.agentToken.revoke',
    ),
  );
}

final agentTokensApiProvider = Provider<AgentTokensApi>(
  (ref) => AgentTokensApi(ref.watch(rpcProvider)),
);
