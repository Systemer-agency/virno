import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../shell/routes.dart';
import '../../auth/auth_controller.dart';
import '../agent_tokens_api.dart';
import 'agent_connect_dialog/agent_connect_dialog.dart';
import 'agent_token_dialog/agent_token_dialog.dart';

/// `user.agentToken.list` (including revoked tokens if requested).
final agentTokensProvider = FutureProvider.autoDispose
    .family<List<AgentTokenInfo>, bool>(
      (ref, includeRevoked) => ref
          .watch(agentTokensApiProvider)
          .list(includeRevoked: includeRevoked),
    );

/// Opens «Видати токен агента» (a token of the current user) and tells
/// whether a token was issued.
Future<bool> issueAgentToken(BuildContext context, WidgetRef ref) async {
  final issued = await showAppDialog<IssuedAgentToken>(
    context,
    builder: (_) => const AgentTokenDialog(),
  );
  if (context.mounted) ref.invalidate(agentTokensProvider);
  return issued != null;
}

/// The outcome of «Підключити ШІ-агента»: the connected agent or `null`, and
/// whether the dialog was left for «Що може агент з таким токеном», in which
/// case the «Опис API» screen is shown.
typedef AgentConnectOutcome = ({ConnectedAgent? connected, bool readMethods});

/// Opens «Підключити ШІ-агента» and refreshes the tokens; «Що може агент з
/// таким токеном» leads on to «Опис API» filtered to the read-only methods.
Future<AgentConnectOutcome> connectAiAgent(
  BuildContext context,
  WidgetRef ref,
) async {
  var readMethods = false;
  final connected = await showAppDialog<ConnectedAgent>(
    context,
    builder: (_) => AgentConnectDialog(onReadMethods: () => readMethods = true),
  );
  if (!context.mounted) return (connected: connected, readMethods: readMethods);
  ref.invalidate(agentTokensProvider);
  if (readMethods) context.go(AppRoutes.apiDocsReadOnly);
  return (connected: connected, readMethods: readMethods);
}

/// The action «Підключити ШІ-агента…» of the tabs «Користувачі» and
/// «Токени агентів».
AppAction connectAiAgentAction(BuildContext context, WidgetRef ref) =>
    AppAction(
      id: 'connectAgent',
      label: 'Підключити ШІ-агента…',
      icon: Icons.smart_toy_outlined,
      run: () async {
        await connectAiAgent(context, ref);
        return null;
      },
    );

/// «Токени агентів»: whose token it is (the agent acts on that user's behalf,
/// «(ви)» marks the current user's), what it is for, its access and when it was
/// used. Without the permission to administer users the list holds only the
/// user's own tokens. Ins issues a token to yourself (shown once), Del revokes
/// the selected one after a confirmation.
class AgentTokensView extends ConsumerStatefulWidget {
  const AgentTokensView({super.key});

  @override
  ConsumerState<AgentTokensView> createState() => _AgentTokensViewState();
}

class _AgentTokensViewState extends ConsumerState<AgentTokensView> {
  bool _showRevoked = false;

  void _reload() => ref.invalidate(agentTokensProvider(_showRevoked));

  String _state(AgentTokenInfo t) {
    if (t.revoked) return 'відкликано';
    if (!t.active) return 'користувача вимкнено';
    return 'діє';
  }

  List<AppAction> _actions(AgentTokenInfo? t) {
    final name = t == null || t.label.isEmpty ? '…${t?.tokenHint}' : t.label;
    return [
      AppAction(
        id: 'create',
        label: 'Видати токен',
        icon: Icons.key,
        shortcut: AppCommands.create,
        primary: true,
        run: () async {
          if (await issueAgentToken(context, ref) && mounted) _reload();
          return null;
        },
      ),
      connectAiAgentAction(context, ref),
      AppAction(
        id: 'markDeletion',
        label: 'Відкликати',
        shortcut: AppCommands.markDeletion,
        enabled: t != null && !t.revoked,
        disabledReason: t != null && t.revoked ? 'Токен уже відкликано' : null,
        destructive: true,
        confirm:
            'ШІ-агент, що працює з токеном «$name» від імені '
            '«${t?.userName}», одразу втратить доступ до бази. Відкликаний '
            'токен лишається в переліку й журналі змін; щоб агент працював '
            'далі, видайте новий.',
        run: () async {
          await ref.read(agentTokensApiProvider).revoke(t!.id);
          if (mounted) _reload();
          return 'Токен «$name» користувача «${t.userName}» відкликано';
        },
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final tokens = ref.watch(agentTokensProvider(_showRevoked));
    final me = ref.watch(currentUserProvider)?.id;
    return ListBuilder<AgentTokenInfo>(
      id: 'admin.agentTokens',
      value: tokens,
      onRetry: _reload,
      rowKey: (t) => t.id,
      actions: _actions,
      emptyText:
          'Токенів ще немає. '
          '${AppCommands.withKey(context, 'Видайте собі токен', AppCommands.create)} '
          'або підключіть ШІ-агента: агент діятиме від вашого імені',
      filters: SizedBox(
        width: 220,
        child: DsCheckboxField(
          key: const Key('agent-tokens-show-revoked'),
          label: 'Показати відкликані',
          value: _showRevoked,
          onChanged: (v) => setState(() => _showRevoked = v),
        ),
      ),
      rowTextStyle: (context, t) => t.active
          ? null
          : TextStyle(color: Theme.of(context).colorScheme.outline),
      columns: [
        GridColumn(
          id: 'user',
          label: 'Чий токен',
          flex: 2,
          sortKey: 'user',
          value: (t) => t.userId == me ? '${t.userName} (ви)' : t.userName,
        ),
        GridColumn(
          id: 'label',
          label: 'Призначення',
          flex: 3,
          sortKey: 'label',
          value: (t) => t.label,
        ),
        GridColumn(
          id: 'access',
          role: ColumnRole.code,
          label: 'Доступ',
          sortKey: 'access',
          value: (t) => t.access.label,
        ),
        GridColumn(
          id: 'tokenHint',
          role: ColumnRole.code,
          label: 'Токен',
          sortKey: 'tokenHint',
          value: (t) => '…${t.tokenHint}',
        ),
        GridColumn(
          id: 'createdBy',
          label: 'Видав',
          flex: 2,
          sortKey: 'createdBy',
          value: (t) => t.createdBy,
        ),
        GridColumn(
          id: 'createdAt',
          role: ColumnRole.code,
          label: 'Видано',
          sortKey: 'createdAt',
          value: (t) => Fmt.dateTime(t.createdAt),
          sortValue: (t) => t.createdAt,
        ),
        GridColumn(
          id: 'lastUsed',
          role: ColumnRole.code,
          label: 'Використано',
          sortKey: 'lastUsed',
          value: (t) => Fmt.dateTime(t.lastUsedAt),
          sortValue: (t) => t.lastUsedAt,
        ),
        GridColumn(
          id: 'state',
          role: ColumnRole.code,
          label: 'Стан',
          sortKey: 'state',
          value: _state,
        ),
      ],
    );
  }
}
