import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/diagnostics/client_diagnostics.dart';
import '../../../../core/models/meta.dart';
import '../../../../core/modules/active_modules.dart';
import '../../../../core/providers.dart';
import '../../../../core/rpc/rpc_exception.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/form_dialog/form_dialog.dart';
import '../../agent_access_fields.dart';
import '../../agent_setup_api.dart';
import '../../agent_tokens_api.dart';
import '../../users_slots.dart';

/// «Видати токен агента»: the current user issues a token for themselves,
/// giving its purpose and access; the agent will act on their behalf and see
/// what they see. After `user.agentToken.create` the same dialog shows the
/// token once (the result step of [FormDialog]), with «Скопіювати», the API
/// address from `server.agentSetup.get` and the sections of the agent channels
/// the build serves (the [agentChannel] slot). Pops the issued token (`null` if
/// nothing was issued). Enter moves to the next field, Ctrl+Enter issues, then
/// «Готово» closes.
class AgentTokenDialog extends ConsumerStatefulWidget {
  const AgentTokenDialog({super.key});

  @override
  ConsumerState<AgentTokenDialog> createState() => _AgentTokenDialogState();
}

class _AgentTokenDialogState extends ConsumerState<AgentTokenDialog> {
  static final List<FieldMeta> _fields = [
    FieldMeta(
      name: 'label',
      label: 'Призначення',
      kind: FieldKind.string,
      hint: 'Де працює агент: «Claude Desktop на ноутбуці»',
    ),
    agentAccessField,
  ];

  /// `server.agentSetup.get`: the address of the API and the channels of
  /// agents; `null` with [_setupFailure] when the server did not tell.
  AgentSetup? _setup;
  Object? _setupFailure;
  late final ClientDiagnostics _diagnostics;

  @override
  void initState() {
    super.initState();
    _diagnostics = ref.read(clientDiagnosticsProvider);
  }

  @override
  void dispose() {
    // The token leaves the screen with the dialog, so screenshots are allowed
    // again.
    _diagnostics.hideSecret(this);
    super.dispose();
  }

  Future<IssuedAgentToken> _issue(Map<String, Object?> values) async {
    final setupApi = ref.read(agentSetupApiProvider);
    final issued = await ref
        .read(agentTokensApiProvider)
        .create(
          label: (values['label']?.toString() ?? '').trim(),
          access: tokenAccessOf(values['access']?.toString()),
        );
    try {
      _setup = await setupApi.setup();
    } on Object catch (e) {
      _setupFailure = e;
    }
    return issued;
  }

  Future<void> _copy(String text, String what) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (mounted) showSnack(context, '$what скопійовано');
  }

  /// The message of the failed `server.agentSetup.get`; `null` without one.
  String? get _setupMessage => switch (_setupFailure) {
    RpcException(:final message) when message.isNotEmpty => message,
    _ => null,
  };

  Widget _copyButton({
    required String id,
    required String label,
    required IconData icon,
    required String text,
    required String what,
    bool autofocus = false,
  }) => OutlinedButton.icon(
    key: Key('agent-token-$id'),
    autofocus: autofocus,
    onPressed: () => unawaited(_copy(text, what)),
    icon: Icon(icon, size: DsSize.iconMd),
    label: Text(label),
  );

  @override
  Widget build(BuildContext context) => FormDialog<IssuedAgentToken>(
    id: 'agent-token',
    title: 'Видати токен агента',
    fields: _fields,
    initial: {'access': TokenAccess.read.wire},
    saveLabel: 'Видати',
    saveIcon: DsIcons.key,
    save: _issue,
    below: (context, _) => Padding(
      padding: const EdgeInsets.only(top: DsSpace.xs),
      child: Text(
        key: const Key('agent-token-on-behalf'),
        agentOnYourBehalfText,
        style: DsText.caption(context),
      ),
    ),
    result: FormDialogResult(
      title: (issued) => issued.info.label.isEmpty
          ? 'Ваш токен ШІ-агента'
          : 'Ваш токен ШІ-агента «${issued.info.label}»',
      onShown: (_) => _diagnostics.showSecret(this),
      build: _shown,
    ),
  );

  Widget _shown(BuildContext context, IssuedAgentToken issued) {
    final setup = _setup;
    final apiUrl = setup?.rpcUrl;
    final parts = agentChannelParts(ref.read(activeModulesProvider), setup);
    // One group, so Tab goes through every copy button before «Готово»,
    // including those scrolled below the dialog's buttons (the reading order
    // compares the rectangles of the nodes).
    return FocusTraversalGroup(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const NoticeBanner(
            key: Key('agent-token-once'),
            tone: StatusTone.warning,
            text:
                'Токен показано лише зараз: програма зберігає тільки його '
                'відбиток. Скопіюйте його в налаштування агента. Загубили — '
                'відкличте й видайте новий.',
          ),
          const SizedBox(height: DsSpace.lg),
          DsReadOnlyField(
            key: const Key('agent-token-value'),
            label: 'Токен (Authorization: Bearer)',
            text: issued.token,
          ),
          const SizedBox(height: DsSpace.sm),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: _copyButton(
              id: 'copy',
              label: 'Скопіювати токен',
              icon: DsIcons.copy,
              text: issued.token,
              what: 'Токен',
            ),
          ),
          const SizedBox(height: DsSpace.lg),
          if (apiUrl != null) ...[
            DsReadOnlyField(
              key: const Key('agent-token-rpc-url'),
              label: 'Адреса API',
              text: apiUrl,
            ),
            const SizedBox(height: DsSpace.sm),
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: _copyButton(
                id: 'copy-rpc-url',
                label: 'Скопіювати адресу API',
                icon: DsIcons.link,
                text: apiUrl,
                what: 'Адресу API',
              ),
            ),
          ] else
            NoticeBanner(
              key: const Key('agent-token-no-setup'),
              tone: StatusTone.info,
              dense: true,
              text: noAgentSetupText(_setupMessage),
            ),
          for (final (name, part) in parts) ...[
            const SizedBox(height: DsSpace.lg),
            part.section(
              context,
              AgentChannelContext(
                dialog: AgentTokenDialogKind.issue,
                channel: name,
                setup: setup,
                setupFailure: _setupMessage,
                token: issued.token,
                access: issued.info.access,
                copyButton: _copyButton,
              ),
            ),
          ],
        ],
      ),
    );
  }
}
