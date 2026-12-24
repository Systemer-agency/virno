import '../../../../core/ui/tab_order.dart';

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/models/meta.dart';
import '../../../../core/providers.dart';
import '../../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../../core/ui/actions/action_host/action_host.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/async_view/async_view.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/form_builder/form_builder.dart';
import '../../../../shell/routes.dart';
import '../../../auth/server_admin.dart';
import '../../../bug_report/bug_report_scope.dart';
import '../../../bug_report/bug_token_api.dart';

/// What the tab says in a build that takes no problem reports: no tokens are
/// needed, and where to describe a problem instead.
String reportsOffSettingsText(String? issuesUrl) => [
  'Ця збірка програми не надсилає повідомлень про проблему, тож токени '
      'тут не потрібні.',
  if (issuesUrl != null && issuesUrl.isNotEmpty)
    'Описати проблему можна на сторінці $issuesUrl — туди веде й кнопка '
        '«Повідомити про проблему».',
].join(' ');

/// What the tab says when reports go to the program's report server
/// (`bugReportsVia: RELAY`): the user needs no token.
const reportsRelaySettingsText =
    'Повідомлення про проблему йдуть на сервер повідомлень virno, тож '
    'токени тут не потрібні. Що саме надсилається, видно у вікні '
    '«Повідомити про проблему» до надсилання.';

/// The page and anchor of the same instruction in «Можливості програми».
const bugTokenHelpPage = 'platform';
const bugTokenHelpAnchor = 'bug-report-token-howto';

/// The steps of «Як створити токен»: the repository names come from the server
/// ([BugTokenState.repo], [BugTokenState.filesRepo]), never from this text. The
/// same instructions are in `engine/docs/help/01-platform.md`,
/// `#bug-report-token-howto`; the server names these steps in its check
/// messages (`Github::check_token`).
List<(String, String)> bugTokenSteps(BuildContext context, BugTokenState s) {
  final repos = '${s.repo} і ${s.filesRepo}';
  return [
    (
      'Прийміть запрошення співавтора',
      'Власник програми запрошує ваш акаунт GitHub співавтором '
          '(collaborator) репозиторіїв $repos. Прийміть обидва запрошення: '
          'посилання в листі від GitHub або кнопка на сторінці '
          '${s.webUrl}/${s.repo}. Без цього GitHub не покаже токенові ці '
          'приватні репозиторії.',
    ),
    (
      'Створіть токен classic',
      'На github.com: ваш аватар угорі праворуч → Settings → Developer '
          'settings (унизу меню ліворуч) → Personal access tokens → Tokens '
          '(classic) → Generate new token → Generate new token (classic). '
          'Саме classic: токени fine-grained GitHub поки не дають співавторам '
          'доступу до чужих репозиторіїв.',
    ),
    (
      'Назва і строк дії',
      'Note: «virno — повідомлення про проблему». Expiration: до кінця тестування '
          '(наприклад, 90 днів), не «No expiration».',
    ),
    (
      'Право repo',
      'У Select scopes позначте лише «repo» (його підпункти позначаться '
          'самі). Більше нічого не позначайте.',
    ),
    (
      'Скопіюйте токен',
      'Натисніть Generate token і скопіюйте токен (починається з ghp_) '
          'кнопкою копіювання: GitHub показує його лише один раз.',
    ),
    (
      'Вставте токен',
      'Вставте той самий токен в обидва поля вище: «Токен для повідомлень» і '
          '«Токен для файлів». Натисніть «Перевірити», потім '
          '${AppCommands.withKey(context, '«Зберегти»', AppCommands.save)}. Рядок стану покаже, від чийого імені створюються повідомлення.',
    ),
  ];
}

/// The risk of a classic token with `repo`, shown under the steps.
const bugTokenRisk =
    'Право «repo» дає токенові доступ до всіх приватних репозиторіїв вашого '
    'акаунта, не лише до цих двох. Тому створіть окремий токен лише для '
    'virno і зі строком дії. Він зберігається на цьому комп\'ютері у '
    'файлі, який може читати лише ваш користувач ОС, і надсилається лише на '
    'GitHub. Коли тестування скінчиться, натисніть «Скинути до вбудованих» і '
    'видаліть токен на GitHub (Settings → Developer settings → Personal '
    'access tokens → Tokens (classic) → Delete).';

/// For the owner of the repositories only: a fine-grained token works.
String bugTokenFineGrained(BugTokenState s) =>
    'Якщо репозиторії належать вам, можна взяти токен fine-grained: '
    'Fine-grained tokens → Generate new token, Repository access → Only '
    'select repositories, Permissions → Issues: Read and write (токен для '
    'повідомлень, ${s.repo}) і Contents: Read and write (токен для файлів, '
    '${s.filesRepo}).';

/// «Налаштування → Звіти про проблему»: the user's own GitHub tokens for bug
/// reports, so that issues are created under the user's own name. Two masked
/// fields, «Перевірити», «Зберегти» (Ctrl+S), «Скинути до вбудованих», the
/// status line and the hint «Як створити токен». Only the computer the program
/// runs on can change them; others see the state.
class BugReportTokensView extends ConsumerStatefulWidget {
  const BugReportTokensView({super.key});

  @override
  ConsumerState<BugReportTokensView> createState() =>
      _BugReportTokensViewState();
}

class _BugReportTokensViewState extends ConsumerState<BugReportTokensView> {
  /// The typed tokens; a new model (and new fields) after a save, so the
  /// saved values leave the fields.
  FormModel _model = FormModel(fields: _fields);
  int _generation = 0;

  /// The state after the last call (it replaces the provider's one).
  BugTokenState? _state;

  /// The checks of the last «Перевірити» / «Зберегти».
  BugTokenCheck? _issuesCheck;
  BugTokenCheck? _filesCheck;

  /// Whether «Як створити токен» is open (a step link opens it); [_step] is the
  /// step to point at.
  bool _howtoOpen = false;
  int? _step;

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  String? _value(String name) {
    final v = _model.values[name]?.toString().trim();
    return v == null || v.isEmpty ? null : v;
  }

  void _show(BugTokenCheckResult r) {
    if (!mounted) return;
    setState(() {
      _state = r.state;
      _issuesCheck = r.issues;
      _filesCheck = r.files;
    });
  }

  /// «Перевірити»: checks the typed tokens without saving them, or the saved
  /// ones if none are typed.
  Future<String?> _check() async {
    final r = await ref
        .read(bugTokenApiProvider)
        .check(issues: _value('issuesToken'), files: _value('filesToken'));
    _show(r);
    return _summary(r, saved: false);
  }

  /// «Зберегти»: the typed tokens are saved and checked; the fields empty.
  Future<String?> _save() async {
    final issues = _value('issuesToken'), files = _value('filesToken');
    if (issues == null && files == null) {
      return 'Вставте токен хоча б в одне поле';
    }
    // A server action.
    final r = await withServerPassword(
      context,
      ref,
      action: 'Токени повідомлень про проблему',
      call: (serverPassword) => ref
          .read(bugTokenApiProvider)
          .set(issues: issues, files: files, serverPassword: serverPassword),
    );
    if (r == null) return null;
    _show(r);
    if (mounted) {
      final old = _model;
      setState(() {
        _model = FormModel(fields: _fields);
        _generation++;
      });
      // The old form may still be listened to in this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
    }
    return _summary(r, saved: true);
  }

  Future<String?> _reset() async {
    final s = await withServerPassword(
      context,
      ref,
      action: 'Токени повідомлень про проблему',
      call: (serverPassword) =>
          ref.read(bugTokenApiProvider).reset(serverPassword: serverPassword),
    );
    if (s == null) return null;
    if (mounted) {
      setState(() {
        _state = s;
        _issuesCheck = null;
        _filesCheck = null;
      });
    }
    return 'Використовуються вбудовані токени програми';
  }

  String _summary(BugTokenCheckResult r, {required bool saved}) {
    final checks = [?r.issues, ?r.files];
    final failed = checks.where((c) => !c.ok).length;
    final head = saved ? 'Токени збережено' : 'Перевірено';
    if (checks.isEmpty) return head;
    return failed == 0
        ? '$head: GitHub приймає токен'
        : '$head: є що виправити — див. повідомлення під полями';
  }

  void _openStep(int? step) => setState(() {
    _howtoOpen = true;
    _step = step;
  });

  @override
  Widget build(BuildContext context) {
    // The build takes no reports (the open build names no report repository,
    // `system.info.get` `bugReports: false`), so there are no tokens to give.
    final program = ref.watch(systemInfoProvider);
    // Nothing is asked until the build is known (the shell has it loaded
    // already).
    if (!program.hasValue && !program.hasError) return const SizedBox.shrink();
    final info = program.value;
    if (info != null && (!info.bugReports || info.bugReportsRelay)) {
      return Align(
        alignment: Alignment.topCenter,
        child: Padding(
          padding: DsPage.body,
          child: NoticeBanner(
            key: const Key('bug-tokens-off'),
            tone: StatusTone.info,
            text: info.bugReports
                ? reportsRelaySettingsText
                : reportsOffSettingsText(info.issuesUrl),
          ),
        ),
      );
    }
    final value = ref.watch(bugTokenStateProvider);
    return AsyncView<BugTokenState>(
      value: value,
      onRetry: () => ref.invalidate(bugTokenStateProvider),
      data: (loaded) {
        final s = _state ?? loaded;
        final configured = s.issues.configured || s.files.configured;
        const reason = 'Змінюється лише на комп\'ютері, де запущено програму.';
        // This page writes typed data, so it asks before a pasted but unsaved
        // token is lost.
        return UnsavedGuard(
          dirty: () => _model.changed,
          changes: _model,
          save: s.canChange
              ? () async {
                  final model = _model;
                  await _save();
                  return mounted && !identical(model, _model);
                }
              : null,
          discard: () {},
          title: 'Закрити токени повідомлень про проблему?',
          message:
              'Токен вставлено і не збережено. Якщо закрити без збереження, '
              'його доведеться вставити знову.',
          child: ActionHost(
            actions: [
              AppAction(
                id: 'bug-tokens-check',
                label: 'Перевірити',
                icon: Icons.verified_outlined,
                enabled: s.canChange,
                disabledReason: reason,
                hint:
                    'Перевірити токени в полях на GitHub, не зберігаючи; '
                    'порожні поля — збережені токени',
                run: _check,
              ),
              AppAction(
                id: 'save',
                label: 'Зберегти',
                shortcut: AppCommands.save,
                primary: true,
                enabled: s.canChange,
                disabledReason: reason,
                run: _save,
              ),
              AppAction(
                id: 'bug-tokens-reset',
                label: 'Скинути до вбудованих',
                icon: Icons.restart_alt,
                destructive: true,
                enabled: s.canChange && configured,
                disabledReason: s.canChange
                    ? 'Ваших токенів немає: уже використовуються вбудовані'
                    : reason,
                confirm:
                    'Ваші токени буде забуто на цьому комп\'ютері; '
                    'повідомлення про проблему надсилатимуться вбудованими '
                    'токенами програми. На GitHub токени лишаться — видаліть '
                    'їх там самі.',
                run: _reset,
              ),
            ],
            child: TabOrder.fieldsFirst(
              Builder(builder: (context) => _body(context, s)),
            ),
          ),
        );
      },
    );
  }

  Widget _body(BuildContext context, BugTokenState s) {
    final busy = ActionHost.of(context).busy;
    return ListView(
      padding: const EdgeInsets.all(DsSpace.xl),
      children: [
        TitledCard(
          title: 'Повідомлення про проблему',
          icon: Icons.bug_report_outlined,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                '${AppCommands.withKey(context, 'Повідомлення про проблему', BugReportScope.activator)} '
                'потрапляє до розробників на '
                'GitHub. Без ваших токенів його створює вбудований токен '
                'програми; з вашими — воно буде від вашого імені. Поля '
                'необов\'язкові: вказаний токен замінює вбудований того '
                'самого виду, другий лишається вбудованим.',
              ),
              const SizedBox(height: DsSpace.md),
              _Status(state: s),
              if (!s.canChange) ...[
                const SizedBox(height: DsSpace.md),
                const NoticeBanner(
                  key: Key('bug-tokens-readonly'),
                  tone: StatusTone.info,
                  dense: true,
                  icon: Icons.lock_outline,
                  text:
                      'Змінюється лише на комп\'ютері, де запущено '
                      'програму.',
                ),
              ],
              const SizedBox(height: DsSpace.lg),
              ListenableBuilder(
                listenable: _model,
                builder: (context, _) => FormBuilder(
                  key: ValueKey('bug-tokens-form-$_generation'),
                  fields: [
                    _field(_fields[0], s.issues, s.repo),
                    _field(_fields[1], s.files, s.filesRepo),
                  ],
                  values: _model.values,
                  errors: _model.errors,
                  readOnly: !s.canChange || busy,
                  onChanged: _model.set,
                ),
              ),
              for (final (kind, check) in [
                ('issues', _issuesCheck),
                ('files', _filesCheck),
              ])
                if (check != null) ...[
                  const SizedBox(height: DsSpace.sm),
                  _CheckBanner(
                    key: Key('bug-tokens-check-$kind'),
                    label: kind == 'issues'
                        ? 'Токен для повідомлень'
                        : 'Токен для файлів',
                    check: check,
                    onStep: _openStep,
                  ),
                ],
              if (s.canChange) ...[
                const SizedBox(height: DsSpace.lg),
                const Align(
                  alignment: Alignment.centerLeft,
                  child: ActionButtons(),
                ),
              ],
            ],
          ),
        ),
        const SizedBox(height: DsSpace.lg),
        KeyedSubtree(
          key: const Key('bug-tokens-howto'),
          child: TitledCard.expandable(
            // A step link opens the card: a new tile, open from the start.
            key: ValueKey('howto-$_howtoOpen-$_step'),
            initiallyExpanded: _howtoOpen,
            title: 'Як створити токен',
            icon: Icons.help_outline,
            subtitle: 'Покроково: для того, хто має акаунт GitHub',
            child: _Howto(state: s, highlight: _step),
          ),
        ),
      ],
    );
  }

  /// A field with the state of its token in the hint.
  FieldMeta _field(FieldMeta f, BugTokenInfo info, String repo) {
    final now = switch (info.source) {
      TokenSource.user =>
        'Зараз: ваш токен …${info.last4 ?? ''}'
            '${info.login == null ? '' : ', @${info.login}'}'
            '${info.checkedAt == null ? ', не перевірено' : ', перевірено ${Fmt.dateTime(info.checkedAt)}'}',
      TokenSource.builtIn => 'Зараз: вбудований токен програми',
      TokenSource.none => 'Зараз: немає токена',
    };
    return FieldMeta(
      name: f.name,
      label: f.label,
      kind: f.kind,
      semantic: f.semantic,
      masked: f.masked,
      hint: '$now. Репозиторій: $repo',
    );
  }
}

const _fields = [
  FieldMeta(
    name: 'issuesToken',
    label: 'Токен для повідомлень',
    kind: FieldKind.string,
    masked: true,
  ),
  FieldMeta(
    name: 'filesToken',
    label: 'Токен для файлів',
    kind: FieldKind.string,
    masked: true,
  ),
];

/// «Тікети створюються від імені @login» / «Використовуються вбудовані
/// токени програми».
class _Status extends StatelessWidget {
  const _Status({required this.state});

  final BugTokenState state;

  @override
  Widget build(BuildContext context) {
    final s = state;
    final (tone, text) = switch ((s.issues.source, s.author)) {
      (TokenSource.user, final String login) => (
        StatusTone.success,
        'Повідомлення створюються від імені @$login',
      ),
      (TokenSource.user, null) => (
        StatusTone.warning,
        'Ваш токен збережено, але GitHub його ще не підтвердив: натисніть '
            '«Перевірити»',
      ),
      (TokenSource.builtIn, _) => (
        StatusTone.info,
        s.files.source == TokenSource.user
            ? 'Повідомлення створює вбудований токен програми; файли — ваш токен'
            : 'Використовуються вбудовані токени програми',
      ),
      (TokenSource.none, _) => (
        StatusTone.warning,
        'У цій збірці немає токенів: повідомлення чекають на цьому '
            'комп\'ютері, доки ви не вкажете свої',
      ),
    };
    return NoticeBanner(
      key: const Key('bug-tokens-status'),
      tone: tone,
      dense: true,
      text: text,
      details: [
        if (s.issues.checkError case final e?) 'Токен для повідомлень: $e',
        if (s.files.checkError case final e?) 'Токен для файлів: $e',
      ],
    );
  }
}

/// The check result for one token, with the step that fixes it.
class _CheckBanner extends StatelessWidget {
  const _CheckBanner({
    super.key,
    required this.label,
    required this.check,
    required this.onStep,
  });

  final String label;
  final BugTokenCheck check;
  final void Function(int? step) onStep;

  @override
  Widget build(BuildContext context) {
    final step = check.step;
    return NoticeBanner(
      tone: check.ok ? StatusTone.success : StatusTone.error,
      dense: true,
      text: check.ok
          ? '$label: GitHub приймає токен, власник — @${check.login ?? ''}'
          : '$label: ${check.message ?? check.code ?? 'не пройшов перевірку'}',
      actions: [
        if (!check.ok && step != null)
          TextButton(
            key: Key('bug-tokens-step-$step'),
            onPressed: () => onStep(step),
            child: Text('Показати крок $step підказки'),
          ),
      ],
    );
  }
}

/// The numbered steps, the risk, the fine-grained variant, the link to the
/// help.
class _Howto extends StatelessWidget {
  const _Howto({required this.state, this.highlight});

  final BugTokenState state;
  final int? highlight;

  @override
  Widget build(BuildContext context) {
    final steps = bugTokenSteps(context, state);
    final scheme = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (i, (title, text)) in steps.indexed)
          Container(
            key: Key('bug-tokens-howto-step-${i + 1}'),
            margin: const EdgeInsets.only(bottom: DsSpace.sm),
            padding: const EdgeInsets.all(DsSpace.sm),
            decoration: BoxDecoration(
              color: highlight == i + 1 ? scheme.secondaryContainer : null,
              borderRadius: BorderRadius.circular(
                DsShape.of(context).radiusControl,
              ),
            ),
            child: SelectableText.rich(
              TextSpan(
                children: [
                  TextSpan(
                    text: 'Крок ${i + 1}. $title. ',
                    style: const TextStyle(fontWeight: DsFontWeight.strong),
                  ),
                  TextSpan(text: text),
                ],
              ),
              semanticsLabel: 'Крок ${i + 1}. $title. $text',
            ),
          ),
        const SizedBox(height: DsSpace.xs),
        const NoticeBanner(
          key: Key('bug-tokens-risk'),
          tone: StatusTone.warning,
          dense: true,
          text: bugTokenRisk,
        ),
        const SizedBox(height: DsSpace.sm),
        Text(bugTokenFineGrained(state), style: DsText.captionMuted(context)),
        const SizedBox(height: DsSpace.sm),
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton.icon(
            key: const Key('bug-tokens-help'),
            onPressed: () => context.go(
              AppRoutes.help(bugTokenHelpPage, anchor: bugTokenHelpAnchor),
            ),
            icon: const Icon(Icons.menu_book_outlined),
            label: const Text('Ця сама інструкція в «Можливостях програми»'),
          ),
        ),
      ],
    );
  }
}
