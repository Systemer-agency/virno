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

/// An agent connected by «Підключити ШІ-агента»: the token of the current
/// user it works with (shown once).
class ConnectedAgent {
  const ConnectedAgent(this.issued);

  final IssuedAgentToken issued;
}

/// Questions an accountant asks an agent that reads the books.
const agentQuestionExamples = [
  'Які в нас заборгованості покупців?',
  'Скільки нараховано зарплати за жовтень?',
  'Що і коли треба сплатити й подати?',
];

/// «Підключити ШІ-агента» (engine/docs/help/19-admin.md, «Підключити
/// ШІ-агента»): the current user issues a token for themselves and gets what to
/// paste into the AI program. The dialog asks for the purpose and «Доступ»
/// («Лише читання» by default; «Читання і запис» shows a warning) and states
/// the limits: the agent acts on the user's behalf and sees everything they
/// see, including employees' personal data. «Підключити» (Ctrl+Enter) runs
/// `user.agentToken.create`; then the same dialog shows the token once and what
/// to copy: the API address from `server.agentSetup.get`, the sections of the
/// agent channels the build serves (the [agentChannel] slot) and, for a
/// read-only token, the prompt of `api.prompt {transport: "HTTP"}` with the
/// address and the token filled in. Pops the [ConnectedAgent] (`null` if
/// nothing was connected).
///
/// While the token is on screen, a bug report takes no screenshot
/// ([ClientDiagnostics.showSecret]). The token, the path and the prompt never
/// go into the call log: only the parameters of the calls do, and none of them
/// carries these.
class AgentConnectDialog extends ConsumerStatefulWidget {
  const AgentConnectDialog({super.key, this.onReadMethods});

  /// Called when «Що може агент з таким токеном» is chosen: the dialog closes
  /// without a token, and the opener shows «Опис API» filtered to the read-only
  /// methods. Without this callback the dialog has no such link.
  final VoidCallback? onReadMethods;

  @override
  ConsumerState<AgentConnectDialog> createState() => _AgentConnectDialogState();
}

class _AgentConnectDialogState extends ConsumerState<AgentConnectDialog> {
  static final List<FieldMeta> _fields = [
    FieldMeta(
      name: 'label',
      label: 'Призначення',
      kind: FieldKind.string,
      hint: 'Де працює агент: «Claude Desktop на ноутбуці бухгалтера»',
    ),
    agentAccessField,
  ];

  late final ClientDiagnostics _diagnostics;

  /// `server.agentSetup.get`, or why it is not known.
  AgentSetup? _setup;
  Object? _setupFailure;

  /// `api.prompt {transport: "HTTP"}` (a read-only token only), or why it
  /// is not known.
  String? _prompt;
  Object? _promptFailure;

  @override
  void initState() {
    super.initState();
    _diagnostics = ref.read(clientDiagnosticsProvider);
  }

  @override
  void dispose() {
    _diagnostics.hideSecret(this);
    super.dispose();
  }

  Future<ConnectedAgent> _connect(Map<String, Object?> values) async {
    final access = tokenAccessOf(values['access']?.toString());
    final issued = await ref
        .read(agentTokensApiProvider)
        .create(
          label: (values['label']?.toString() ?? '').trim(),
          access: access,
        );
    // The dialog was closed while the token was being issued, so there is
    // nothing left to set up.
    if (!mounted) return ConnectedAgent(issued);
    await _loadSetup(access);
    return ConnectedAgent(issued);
  }

  /// Loads what the copy buttons need; a failure only removes the affected
  /// button.
  Future<void> _loadSetup(TokenAccess access) async {
    final api = ref.read(agentSetupApiProvider);
    try {
      _setup = await api.setup();
    } on Object catch (e) {
      _setupFailure = e;
    }
    if (access != TokenAccess.read) return;
    try {
      _prompt = await api.httpPrompt();
    } on Object catch (e) {
      _promptFailure = e;
    }
  }

  Future<void> _copy(String text, String what) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (mounted) showSnack(context, '$what скопійовано');
  }

  /// «Що може агент з таким токеном»: the dialog closes (nothing has been
  /// issued yet), and the opener shows what a «Лише читання» token may call.
  void _showReadMethods() {
    widget.onReadMethods?.call();
    Navigator.of(context).pop();
  }

  @override
  Widget build(BuildContext context) => FormDialog<ConnectedAgent>(
    id: 'agent-connect',
    title: 'Підключити ШІ-агента',
    fields: _fields,
    initial: {'access': TokenAccess.read.wire},
    saveLabel: 'Підключити',
    saveIcon: Icons.link,
    save: _connect,
    header: Text(
      key: const Key('agent-connect-intro'),
      'Програма видасть вам токен ШІ-агента для цієї бази. '
      '$agentOnYourBehalfText',
      style: DsText.caption(context),
    ),
    below: _below,
    result: FormDialogResult(
      title: (c) => c.issued.info.label.isEmpty
          ? 'ШІ-агента підключено'
          : 'ШІ-агента «${c.issued.info.label}» підключено',
      onShown: (_) => _diagnostics.showSecret(this),
      // Enter copies the first thing to paste
      focusDone: false,
      build: _shown,
    ),
  );

  /// Below the fields: what a read-only token may call, the warning about write
  /// access and the limits.
  Widget _below(BuildContext context, FormDialogScope scope) {
    final write = scope.values['access'] == TokenAccess.write.wire;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (!write && widget.onReadMethods != null) ...[
          const SizedBox(height: DsSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: BusyButton(
              key: const Key('agent-connect-read-methods'),
              kind: DsButtonKind.text,
              busy: false,
              onPressed: scope.busy ? null : _showReadMethods,
              icon: Icons.menu_book_outlined,
              label: const Text('Що може агент з таким токеном'),
            ),
          ),
        ],
        if (write) ...[
          const SizedBox(height: DsSpace.md),
          const NoticeBanner(
            key: Key('agent-connect-write-warning'),
            tone: StatusTone.warning,
            dense: true,
            text:
                'Агент зможе створювати й змінювати довідники й '
                'документи, проводити їх і готувати звітність від '
                'вашого імені. Агент, що викликає API напряму, не питає '
                'вашої згоди навіть на закриття місяця й інші небезпечні '
                'дії. Обирайте запис лише для агента, якому довіряєте.',
          ),
        ],
        const SizedBox(height: DsSpace.md),
        const NoticeBanner(
          key: Key('agent-connect-limits'),
          tone: StatusTone.info,
          dense: true,
          text: 'Перш ніж підключати',
          details: [
            'Агент бачить усе, що бачите ви, включно із зарплатами, '
                'РНОКПП і кадровими даними працівників: окремого '
                'дозволу на персональні дані немає.',
            'Те, що агент прочитає, передається постачальнику '
                'ШІ-моделі. Не підключайте агента до бази з даними, '
                'які не можна передавати.',
            'Токен «Лише читання» захищає від помилок агента, а не '
                'від програми з доступом до командного рядка цього '
                'комп\'ютера: така програма обійдеться без токена.',
            'Промпт працює лише для агента на цьому самому '
                'комп\'ютері.',
          ],
        ),
      ],
    );
  }

  Widget _copyButton({
    required String id,
    required String label,
    required IconData icon,
    required String text,
    required String what,
    bool autofocus = false,
  }) => BusyButton(
    key: Key('agent-connect-$id'),
    kind: DsButtonKind.outlined,
    busy: false,
    autofocus: autofocus,
    onPressed: () => unawaited(_copy(text, what)),
    icon: icon,
    label: Text(label),
  );

  /// The message of the failed `server.agentSetup.get`; `null` without one.
  String? get _setupMessage => switch (_setupFailure) {
    RpcException(:final message) when message.isNotEmpty => message,
    _ => null,
  };

  Widget _shown(BuildContext context, ConnectedAgent connected) {
    final token = connected.issued.token;
    final info = connected.issued.info;
    final read = info.access == TokenAccess.read;
    final setup = _setup;
    final apiUrl = setup?.rpcUrl;
    final prompt = _prompt;
    final promptText = read && setup != null && prompt != null
        ? promptWith(prompt, url: setup.rpcUrl, token: token)
        : null;
    final channels = [
      for (final (name, part) in agentChannelParts(
        ref.read(activeModulesProvider),
        setup,
      ))
        (
          part,
          AgentChannelContext(
            dialog: AgentTokenDialogKind.connect,
            channel: name,
            setup: setup,
            setupFailure: _setupMessage,
            token: token,
            access: info.access,
            copyButton: _copyButton,
          ),
        ),
    ];
    // Enter copies the first thing to paste: that of a channel, the prompt,
    // else the token.
    final first = channels.indexWhere(
      (c) => c.$1.pastesFirst?.call(c.$2) ?? false,
    );
    final focus = first >= 0
        ? 'channel'
        : promptText != null
        ? 'prompt'
        : 'token';
    final promptTitle =
        channels.map((c) => c.$1.promptTitle).nonNulls.firstOrNull ??
        'Промпт для агента';
    final writeWithoutPrompt =
        channels.map((c) => c.$1.writeWithoutPrompt).nonNulls.firstOrNull ??
        'Для токена «Читання і запис» промпта немає: агент сам надсилає '
            'запити на адресу API з цим токеном.';
    final caption = DsText.caption(context);
    const gap = SizedBox(height: DsSpace.sm);
    const section = SizedBox(height: DsSpace.xl);
    // One group, so Tab goes through every copy button before «Готово»,
    // including those scrolled below the dialog's buttons (the reading order
    // compares the rectangles of the nodes).
    return FocusTraversalGroup(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const NoticeBanner(
            key: Key('agent-connect-once'),
            tone: StatusTone.warning,
            dense: true,
            text:
                'Токен показано лише зараз: програма зберігає тільки його '
                'відбиток. Скопіюйте налаштування чи промпт зараз. Загубили '
                '— відкличте токен на вкладці «Токени агентів» і підключіть '
                'агента знову.',
          ),
          const SizedBox(height: DsSpace.lg),
          Text(
            key: const Key('agent-connect-summary'),
            'Доступ: ${info.access.label}. Агент діє від імені '
            '«${info.userName}».',
            style: DsText.strong(context),
          ),
          gap,
          Text('Токен (Authorization: Bearer)', style: caption),
          const SizedBox(height: DsSpace.xxs),
          SelectableText(
            key: const Key('agent-connect-token'),
            token,
            semanticsLabel: token,
            style: DsText.mono(context),
          ),
          gap,
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: _copyButton(
              id: 'copy-token',
              label: 'Скопіювати токен',
              icon: Icons.key,
              text: token,
              what: 'Токен',
              autofocus: focus == 'token',
            ),
          ),
          section,
          const SectionTitle.minor('Адреса API', maxLines: 2),
          gap,
          if (apiUrl != null) ...[
            SelectableText(
              key: const Key('agent-connect-rpc-url'),
              apiUrl,
              semanticsLabel: apiUrl,
              style: DsText.mono(context),
            ),
            gap,
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: _copyButton(
                id: 'copy-rpc-url',
                label: 'Скопіювати адресу API',
                icon: Icons.link,
                text: apiUrl,
                what: 'Адресу API',
              ),
            ),
          ] else
            NoticeBanner(
              key: const Key('agent-connect-no-setup'),
              tone: StatusTone.info,
              dense: true,
              text: noAgentSetupText(_setupMessage),
            ),
          for (final (i, (part, channel)) in channels.indexed) ...[
            section,
            part.section(context, i == first ? channel.withFocus() : channel),
          ],
          section,
          SectionTitle.minor(promptTitle, maxLines: 2),
          gap,
          if (promptText != null) ...[
            Text(
              'Інструкція з адресою програми й токеном — першим '
              'повідомленням агентові, який сам надсилає запити (наприклад, '
              'має командний рядок). Працює лише для агента на цьому самому '
              'комп\'ютері.',
              style: caption,
            ),
            gap,
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: _copyButton(
                id: 'copy-prompt',
                label: 'Скопіювати промпт',
                icon: Icons.content_paste_go_outlined,
                text: promptText,
                what: 'Промпт',
                autofocus: focus == 'prompt',
              ),
            ),
          ] else
            Text(
              key: const Key('agent-connect-no-prompt'),
              read
                  ? 'Сервер не дав тексту промпта'
                        '${_reason(setup == null ? _setupFailure : _promptFailure)}.'
                  : writeWithoutPrompt,
              style: caption,
            ),
          section,
          const SectionTitle.minor('Про що спитати агента'),
          gap,
          for (final q in agentQuestionExamples) Text('• $q', style: caption),
        ],
      ),
    );
  }

  /// « (причина)» of a failed request, empty without one.
  static String _reason(Object? error) => switch (error) {
    RpcException(:final message) when message.isNotEmpty => ' ($message)',
    _ => '',
  };
}
