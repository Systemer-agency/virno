import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/config/server_config.dart';
import '../../core/format/formatters.dart';
import '../../core/providers.dart';
import '../../core/rpc/change_poller.dart';
import '../../core/session.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../features/auth/auth_models.dart';
import '../../features/auth/server_admin.dart';
import '../../features/auth/server_admin_password_dialog/server_admin_password_dialog.dart';

/// «Сервер»: address of `ledgerd`, connection check and server info. The
/// address can be copied: agents and scripts talk to the same JSON-RPC
/// (`POST /rpc`, `rpc.discover`). A desktop build talks to the `ledgerd` it
/// started unless another address is saved («Локальний» returns to it).
class ServerSettingsCard extends ConsumerStatefulWidget {
  const ServerSettingsCard({super.key});

  @override
  ConsumerState<ServerSettingsCard> createState() => _ServerSettingsCardState();
}

class _ServerSettingsCardState extends ConsumerState<ServerSettingsCard> {
  late final _url = TextEditingController(
    text: ref.read(serverUrlProvider).toString(),
  );
  String? _error;

  @override
  void dispose() {
    _url.dispose();
    super.dispose();
  }

  void _refreshAll() {
    invalidateMetadata(ref);
    ref.invalidate(organizationsProvider);
  }

  Future<void> _apply() async {
    final error = await ref.read(serverUrlProvider.notifier).set(_url.text);
    if (!mounted) return;
    setState(() => _error = error);
    if (error == null) {
      _refreshAll();
      showInfoSnack(context, 'Адресу сервера збережено');
    }
  }

  Future<void> _reset() async {
    final error = await ref.read(serverUrlProvider.notifier).reset();
    if (!mounted) return;
    _url.text = ref.read(serverUrlProvider).toString();
    setState(() => _error = error);
    _refreshAll();
  }

  Future<void> _copy() async {
    final url = ref.read(serverUrlProvider).toString();
    await Clipboard.setData(ClipboardData(text: url));
    if (mounted) showInfoSnack(context, 'Адресу скопійовано: $url');
  }

  @override
  Widget build(BuildContext context) {
    final info = ref.watch(systemInfoProvider);
    final live = ref.watch(liveStatusProvider).value ?? LiveStatus.connecting;
    final theme = Theme.of(context);
    return TitledCard(
      title: 'Сервер обліку',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            ServerConfig.desktop
                ? 'Програма сама запускає сервер обліку на цьому комп\'ютері. '
                      'Щоб працювати з віддаленим сервером, вкажіть його адресу; '
                      '«Локальний» повертає до сервера на цьому комп\'ютері. '
                      'Цю адресу використовують і агенти та скрипти (JSON-RPC, '
                      'метод rpc.discover).'
                : 'Типова адреса: ${ServerConfig.defaultUrl}. '
                      'Її можна задати під час збирання: --dart-define=LEDGER_URL=…',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: 12),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.end,
            children: [
              SizedBox(
                width: 360,
                child: TextField(
                  key: const Key('server-url'),
                  controller: _url,
                  onSubmitted: (_) => unawaited(_apply()),
                  decoration: DsFieldStyle.labelled(
                    context,
                    'Адреса сервера',
                    InputDecoration(errorText: _error),
                  ),
                ),
              ),
              FilledButton(
                key: const Key('server-url-apply'),
                onPressed: () => unawaited(_apply()),
                child: const Text('Застосувати'),
              ),
              TextButton(
                key: const Key('server-url-reset'),
                onPressed: () => unawaited(_reset()),
                child: Text(ServerConfig.desktop ? 'Локальний' : 'Типова'),
              ),
              TextButton.icon(
                key: const Key('server-url-copy'),
                onPressed: () => unawaited(_copy()),
                icon: const Icon(DsIcons.copy),
                label: const Text('Скопіювати адресу'),
              ),
            ],
          ),
          const SizedBox(height: 12),
          Row(
            children: [
              Icon(
                live == LiveStatus.connected ? DsIcons.link : DsIcons.linkOff,
                size: 18,
                color: theme.colorScheme.toneColor(
                  live == LiveStatus.connected
                      ? StatusTone.success
                      : StatusTone.error,
                ),
              ),
              const SizedBox(width: 6),
              Text(live.label),
            ],
          ),
          const SizedBox(height: 8),
          ...switch (ref.watch(serverAdminStatusProvider)) {
            final admin? => [
              const SizedBox(height: DsSpace.lg),
              _ServerAdminRow(status: admin),
              const SizedBox(height: DsSpace.lg),
            ],
            null => const [],
          },
          info.when(
            loading: () => const Text('Перевірка з\'єднання…'),
            error: (e, _) => Text(
              'Сервер недоступний: ${describeError(e)}',
              style: TextStyle(color: theme.colorScheme.error),
            ),
            data: (i) => Text(
              'Версія сервера: ${i.version}'
              '${i.modules.isEmpty ? '' : '  •  Модулі: ${i.modules.map((m) => m.label).join(', ')}'}'
              '${i.today == null ? '' : '  •  Дата сервера: ${i.today}'}',
            ),
          ),
        ],
      ),
    );
  }
}

/// The card's «Пароль адміністратора програми» row: whether the password is set
/// and where it comes from. A password set in the server environment is
/// read-only and shown with its variable; «Змінити…» asks for the current one,
/// and «Задати…» is offered at the first start on this computer.
class _ServerAdminRow extends ConsumerWidget {
  const _ServerAdminRow({required this.status});

  final ServerAdminStatus status;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final theme = Theme.of(context);
    final refusal = ref.watch(serverActionRefusalProvider);
    final text = switch (status) {
      _ when refusal != null => refusal,
      ServerAdminStatus(fixedByEnvironment: true) =>
        'Задано змінною оточення OBLIK_SERVER_ADMIN_PASSWORD сервера: '
            'змінити його можна лише там.',
      ServerAdminStatus(passwordSet: true, :final setAt) =>
        'Задано${setAt == null ? '' : ' ${Fmt.dateTime(setAt)}'}. Програма '
            'питає його лише під час дії сервера: нова база, видалення бази, '
            'у яку не ввійти, мережевий доступ, журнал серверних дій.',
      _ =>
        'Ще не задано: задайте його, щоб створювати бази й змінювати '
            'мережевий доступ.',
    };
    final changeable =
        !status.fixedByEnvironment &&
        (status.passwordSet || status.canSetFirst);
    return Column(
      key: const Key('server-admin-password'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SectionTitle.minor('Пароль адміністратора програми'),
        const SizedBox(height: DsSpace.xs),
        Text(text, style: theme.textTheme.bodySmall),
        if (changeable) ...[
          const SizedBox(height: DsSpace.sm),
          OutlinedButton.icon(
            key: const Key('server-admin-password-change'),
            icon: const Icon(DsIcons.password),
            label: Text(
              status.passwordSet ? 'Змінити пароль…' : 'Задати пароль…',
            ),
            onPressed: () async {
              final done = await showAppDialog<ServerAdminPasswordOutcome>(
                context,
                builder: (_) =>
                    ServerAdminPasswordDialog(first: !status.passwordSet),
              );
              if (done != null && context.mounted) {
                showInfoSnack(
                  context,
                  'Пароль адміністратора програми збережено',
                );
              }
            },
          ),
        ],
      ],
    );
  }
}
