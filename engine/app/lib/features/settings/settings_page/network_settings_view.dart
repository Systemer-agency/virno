import '../../../core/ui/tab_order.dart';

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../../auth/auth_api.dart';
import '../../auth/server_admin.dart';
import '../../auth/auth_controller.dart';
import '../../bases/other_sessions.dart';

/// `server.network.get`.
final networkSettingsProvider = FutureProvider.autoDispose<NetworkSettings>(
  (ref) => ref.watch(authApiProvider).networkGet(),
);

/// The warning shown before network access is switched on;
/// [usersWithoutPassword] is the `{N}` of the text.
List<String> networkWarning(int usersWithoutPassword) => [
  'Колеги в тій самій локальній мережі зможуть відкрити програму в браузері '
      'за адресою цього комп\'ютера і працювати з базами одночасно з вами.',
  'Цей комп\'ютер має бути увімкнений, а програма — запущена, поки колеги '
      'працюють.',
  'З\'єднання не шифрується. Пароль і дані передаються мережею відкрито. '
      'Вмикайте лише в довіреній офісній мережі, ніколи — у публічному Wi-Fi '
      'і не відкривайте порт в інтернет (роутер, переадресація портів).',
  'Користувач без пароля з іншого комп\'ютера не увійде. Зараз без пароля: '
      '$usersWithoutPassword ${_users(usersWithoutPassword)}. Задайте паролі '
      'в «Адміністрування → Користувачі».',
  'Windows може запитати дозвіл брандмауера для «ledgerd» — дозвольте для '
      'приватних мереж.',
  'Не кладіть файл бази на мережевий диск і не відкривайте його двома '
      'програмами одночасно: спільна робота — лише через цей режим.',
];

String _users(int n) {
  final m10 = n % 10, m100 = n % 100;
  if (m10 == 1 && m100 != 11) return 'користувач';
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return 'користувачі';
  return 'користувачів';
}

/// «Адміністрування → Мережевий доступ»: the «Дозволити підключення з інших
/// комп'ютерів» switch, the addresses for colleagues, extra computer names and
/// the idle timeout. Changes apply after a restart. Only the computer the
/// program runs on can change them; others see the card read-only.
class NetworkSettingsView extends ConsumerStatefulWidget {
  const NetworkSettingsView({super.key});

  @override
  ConsumerState<NetworkSettingsView> createState() =>
      _NetworkSettingsViewState();
}

class _NetworkSettingsViewState extends ConsumerState<NetworkSettingsView> {
  bool? _enabled;
  FormModel? _model;
  final _form = GlobalKey<FormBuilderState>();
  final _host = GlobalKey<ActionHostState>();
  bool _restartRequired = false;
  NetworkSettings? _loaded;

  @override
  void dispose() {
    _model?.dispose();
    super.dispose();
  }

  FormModel _fill(NetworkSettings s) {
    final model = _model;
    if (model != null && identical(s, _loaded)) return model;
    _loaded = s;
    _enabled = s.enabled;
    _restartRequired = s.restartRequired;
    // The old form may still be listened to in this frame.
    if (model != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => model.dispose());
    }
    return _model = FormModel(
      fields: _networkFields(s.fixedByEnvironment),
      initial: {'hostnames': s.hostnames.join(', '), 'idleHours': s.idleHours},
    );
  }

  bool _local(NetworkSettings s) => s.local ?? ref.read(authProvider).local;

  Future<void> _toggle(NetworkSettings s, bool value) async {
    if (value) {
      // Opening the program to the network lifts a protection: a
      // destructive confirmation, «Скасувати» has the focus.
      final ok = await showConfirmDialog(
        context,
        key: const Key('network-warning'),
        title: 'Увімкнути доступ з мережі?',
        content: NetworkWarningText(
          usersWithoutPassword: s.usersWithoutPassword,
        ),
        confirmLabel: 'Увімкнути',
        confirmKey: const Key('network-warning-enable'),
        destructive: true,
      );
      if (!ok || !mounted) return;
    }
    setState(() => _enabled = value);
    // The switch saves immediately, like «Зберегти».
    await _host.currentState?.run('save');
  }

  /// «Зберегти»: `server.network.set` of the switch and the fields.
  Future<String?> _save() async {
    final model = _model;
    if (model == null) return null;
    final idle = model.values['idleHours'];
    if (idle is! int || idle < 1 || idle > 168) {
      model.errors = ValidationErrors.of(
        clientValidationError(const [
          FieldMessage(field: 'idleHours', message: 'Від 1 до 168 годин'),
        ]),
      );
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => _form.currentState?.focusFirstError(),
      );
      return null;
    }
    final hostnames = model.values['hostnames']?.toString() ?? '';
    // This server action is done with the server administrator's password.
    final restart = await withServerPassword(
      context,
      ref,
      action: 'Мережевий доступ',
      call: (serverPassword) => ref
          .read(authApiProvider)
          .networkSet(
            enabled: _enabled ?? false,
            hostnames: [
              for (final h in hostnames.split(RegExp(r'[,\s]+')))
                if (h.trim().isNotEmpty) h.trim(),
            ],
            idleHours: idle,
            serverPassword: serverPassword,
          ),
    );
    if (restart == null) return null;
    // Saved: the form now holds what the server keeps.
    model.accept();
    if (mounted) setState(() => _restartRequired = restart);
    return 'Налаштування мережевого доступу збережено';
  }

  Future<void> _shutdown() async {
    final ok = await showConfirmDialog(
      context,
      title: 'Завершити роботу програми?',
      message:
          'Сервер обліку буде зупинено, дані збережено. Запустіть програму '
          'знову, щоб зміни мережевого доступу набули чинності.',
      confirmLabel: 'Завершити роботу',
      confirmKey: const Key('network-shutdown-confirm'),
    );
    if (!ok || !mounted) return;
    try {
      final api = ref.read(authApiProvider);
      final done = await runEndingOtherSessions(context, (force) async {
        await api.shutdown(force: force);
        return true;
      });
      if (done == null) return;
      if (mounted) {
        showSnack(context, 'Роботу завершено. Запустіть програму знову.');
      }
    } on Object catch (e) {
      if (mounted) showErrorSnack(context, e);
    }
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(networkSettingsProvider);
    return AsyncView<NetworkSettings>(
      value: value,
      onRetry: () => ref.invalidate(networkSettingsProvider),
      data: (s) {
        final model = _fill(s);
        final local = _local(s);
        return UnsavedGuard(
          dirty: () => model.changed,
          changes: model,
          save: () async {
            await _host.currentState?.run('save');
            return mounted && !(_model?.changed ?? false);
          },
          discard: () => ref.invalidate(networkSettingsProvider),
          title: 'Закрити налаштування мережевого доступу?',
          message:
              'Налаштування мережевого доступу змінено і не збережено. Якщо '
              'закрити без збереження, зміни буде втрачено.',
          child: ActionHost(
            key: _host,
            actions: [
              AppAction(
                id: 'save',
                label: 'Зберегти',
                shortcut: AppCommands.save,
                primary: true,
                enabled: local,
                disabledReason:
                    'Змінюється лише на комп\'ютері, де запущено '
                    'програму.',
                run: _save,
              ),
            ],
            child: TabOrder.fieldsFirst(
              Builder(builder: (context) => _body(context, s, model, local)),
            ),
          ),
        );
      },
    );
  }

  Widget _body(
    BuildContext context,
    NetworkSettings s,
    FormModel model,
    bool local,
  ) {
    final busy = ActionHost.of(context).busy;
    final enabled = _enabled ?? s.enabled;
    final fixed = s.fixedByEnvironment;
    final enabledVariable = fixed['enabled'];
    return ListView(
      padding: const EdgeInsets.all(DsSpace.xl),
      children: [
        TitledCard(
          title: 'Мережевий доступ',
          icon: Icons.lan_outlined,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const Text(
                'Робота кількох бухгалтерів з різних комп\'ютерів '
                'однієї офісної мережі з базами цього комп\'ютера.',
              ),
              if (!local) ...[
                const SizedBox(height: DsSpace.md),
                const NoticeBanner(
                  key: Key('network-readonly'),
                  tone: StatusTone.info,
                  dense: true,
                  icon: Icons.lock_outline,
                  text:
                      'Змінюється лише на комп\'ютері, де '
                      'запущено програму.',
                ),
              ],
              if (fixed.isNotEmpty) ...[
                const SizedBox(height: DsSpace.md),
                NoticeBanner(
                  key: const Key('network-env'),
                  tone: StatusTone.info,
                  dense: true,
                  icon: Icons.lock_outline,
                  text: environmentNotice(fixed),
                ),
              ],
              const SizedBox(height: DsSpace.md),
              DsCheckboxField(
                key: const Key('network-enabled'),
                label:
                    'Дозволити підключення з інших комп\'ютерів '
                    'локальної мережі',
                value: enabled,
                onChanged: !local || busy || enabledVariable != null
                    ? null
                    : (v) => unawaited(_toggle(s, v)),
              ),
              const SizedBox(height: DsSpace.md),
              Text(
                s.active
                    ? 'Зараз програма приймає підключення з мережі.'
                    : 'Зараз програма приймає підключення лише з '
                          'цього комп\'ютера.',
              ),
              if (s.addresses.isNotEmpty) ...[
                const SizedBox(height: DsSpace.md),
                const SectionTitle.minor('Адреси для колег'),
                for (final a in s.addresses)
                  Row(
                    children: [
                      Expanded(child: SelectableText(a, semanticsLabel: a)),
                      TextButton.icon(
                        key: Key('network-copy-$a'),
                        onPressed: () {
                          unawaited(Clipboard.setData(ClipboardData(text: a)));
                          showSnack(context, 'Адресу скопійовано');
                        },
                        icon: const Icon(Icons.copy, size: DsSize.iconSm),
                        label: const Text('Копіювати'),
                      ),
                    ],
                  ),
              ],
              const SizedBox(height: DsSpace.lg),
              ListenableBuilder(
                listenable: model,
                builder: (context, _) => FormBuilder(
                  key: _form,
                  fields: _networkFields(fixed),
                  values: model.values,
                  errors: model.errors,
                  readOnly: !local || busy,
                  onChanged: model.set,
                ),
              ),
              if (local) ...[
                const SizedBox(height: DsSpace.lg),
                const Align(
                  alignment: Alignment.centerLeft,
                  child: ActionButtons(),
                ),
              ],
            ],
          ),
        ),
        if (_restartRequired) ...[
          const SizedBox(height: DsSpace.lg),
          _RestartBanner(
            onShutdown: local ? () => unawaited(_shutdown()) : null,
          ),
        ],
      ],
    );
  }
}

/// The card fields; the example of the names is the field's hint. A field set
/// by an environment variable ([fixed]: field → variable) is read-only, and its
/// hint names the variable.
List<FieldMeta> _networkFields(Map<String, String> fixed) {
  String? byEnv(String field) {
    final variable = fixed[field];
    return variable == null ? null : 'Задано змінною оточення $variable';
  }

  return [
    FieldMeta(
      name: 'hostnames',
      label: 'Додаткові імена комп\'ютера',
      kind: FieldKind.string,
      readOnly: fixed.containsKey('hostnames'),
      hint:
          byEnv('hostnames') ??
          'Необов\'язково, через кому: buh-pc, buh-pc.local',
    ),
    FieldMeta(
      name: 'idleHours',
      label: 'Завершувати неактивний сеанс через, год',
      kind: FieldKind.int_,
      readOnly: fixed.containsKey('idleHours'),
      hint: byEnv('idleHours'),
    ),
  ];
}

/// The labels of the settings the environment may give, by the field of
/// `server.network.set`.
const _settingLabels = {
  'enabled': 'мережевий доступ',
  'hostnames': 'додаткові імена комп\'ютера',
  'idleHours': 'завершення неактивного сеансу',
};

/// «Задано змінними оточення сервера …»: what the interface cannot change and
/// where it is changed instead.
String environmentNotice(Map<String, String> fixed) {
  final items = [
    for (final e in fixed.entries)
      '${_settingLabels[e.key] ?? e.key} — ${e.value}',
  ];
  return 'Задано змінними оточення, з якими запущено програму: '
      '${items.join('; ')}. Тут їх не змінити: змініть змінні там, де '
      'запускають програму, і перезапустіть її.';
}

class _RestartBanner extends StatelessWidget {
  const _RestartBanner({required this.onShutdown});

  final VoidCallback? onShutdown;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('network-restart'),
    tone: StatusTone.warning,
    icon: Icons.restart_alt,
    text:
        'Зміни застосуються після перезапуску програми: закрийте її і '
        'запустіть знову.',
    actions: [
      if (onShutdown != null)
        FilledButton.tonal(
          key: const Key('network-shutdown'),
          onPressed: onShutdown,
          child: const Text('Завершити роботу програми'),
        ),
    ],
  );
}

/// The text of «Увімкнути доступ з мережі?».
class NetworkWarningText extends StatelessWidget {
  const NetworkWarningText({super.key, required this.usersWithoutPassword});

  final int usersWithoutPassword;

  @override
  Widget build(BuildContext context) {
    final lines = networkWarning(usersWithoutPassword);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(lines.first),
        const SizedBox(height: DsSpace.md),
        for (final l in lines.skip(1))
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.sm),
            child: Text('• $l'),
          ),
      ],
    );
  }
}
