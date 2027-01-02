import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/server_enums.g.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/url_opener.dart';
import '../../../core/ui/input_mode/finger_long_press/finger_long_press.dart';
import '../../../core/ui/input_mode/input_mode.dart';
import '../../../shell/routes.dart';
import '../../auth/auth_controller.dart';
import '../../auth/auth_models.dart';
import '../../auth/server_admin.dart';
import '../../auth/server_admin_password_dialog/server_admin_password_dialog.dart';
import '../../settings/base_reset_card/base_reset_card.dart';
import '../base_dialogs/base_dialogs.dart';
import '../bases_api.dart';
import '../demo_fill.dart';
import '../offsite_copies.dart';
import '../other_sessions.dart';
import '../server_journal_dialog/server_journal_dialog.dart';

/// «Керування базами» on the login screen (databases are managed there, the
/// program itself has no «Бази»; the counterpart of «Запуск 1С:Підприємства»):
/// the server's database list, «Увійти» into the selected one (Enter: back to
/// the login form with it), «Створити базу…» (Ins), «Скопіювати посилання для
/// входу» (on a server that asks for the names), «Скинути…» and «Видалити…»
/// (Del) for any database, and the «Адміністратор програми» card, where its
/// password is changed.
///
/// Nobody is signed in here, so every action on a database is a server action:
/// reset and deletion require the server administrator password
/// (`infobase.reset` / `infobase.delete {serverPassword}`,
/// `InBaseOrServerAdmin`), and so does a new database (`infobase.create`,
/// `ServerAdmin`). On a server whose operator has not set the password
/// (`serve --data-dir` without it, the stand) these actions are disabled, with
/// the reason shown: the list opens nothing that needed no password before. The
/// open database is renamed, copied, backed up and reset by its own session in
/// «Адміністрування → Ця база» (`BasePage`).
class BasesManager extends ConsumerStatefulWidget {
  const BasesManager({
    super.key,
    required this.registry,
    this.selected,
    required this.onChoose,
    required this.onNewBase,
    required this.onBack,
    this.onChanged,
  });

  final BaseRegistry registry;

  /// The database of the login form: the list opens on it and marks it.
  final String? selected;

  /// «Увійти» (Enter, a double click or a finger tap): opens the database's
  /// login form.
  final ValueChanged<String> onChoose;

  /// «Створити базу…» (Ins): the steps of the first start.
  final VoidCallback onNewBase;

  /// «Назад до входу» (Esc).
  final VoidCallback onBack;

  /// Called when a database is reset or deleted, so that the login screen
  /// rereads what it loaded from it (its people).
  final ValueChanged<String>? onChanged;

  @override
  ConsumerState<BasesManager> createState() => _BasesManagerState();
}

/// The pause before the list asks the server again while the server upgrades a
/// database or re-closes its months after a program update (so the list does
/// not stay in the state it had when opened).
const basesUpgradePollPause = Duration(seconds: 3);

class _BasesManagerState extends ConsumerState<BasesManager> {
  final _focus = FocusNode(debugLabel: 'bases');
  final _host = GlobalKey<ActionHostState>();

  /// Timer for the next `infobase.list` while the server works on a database
  /// after starting ([_watchUpgrades]).
  Timer? _poll;
  late String? _selected = widget.selected;

  List<BaseInfo> get _bases => widget.registry.bases;

  BaseInfo? get _base =>
      _bases.where((b) => b.id == _selected).firstOrNull ??
      (_bases.isEmpty ? null : _bases.first);

  @override
  void initState() {
    super.initState();
    _watchUpgrades();
    // Moves keyboard focus to the list even if it was on a button of the frame
    // that stays (`autofocus` yields to any existing focus in the scope).
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void didUpdateWidget(covariant BasesManager old) {
    super.didUpdateWidget(old);
    _watchUpgrades();
  }

  @override
  void dispose() {
    _poll?.cancel();
    _focus.dispose();
    super.dispose();
  }

  /// While the server upgrades a database or re-closes its months after a
  /// program update, the list asks again after [basesUpgradePollPause]; each
  /// new list decides afresh, so polling stops once the server is done.
  void _watchUpgrades() {
    _poll?.cancel();
    _poll = null;
    if (!_bases.any((b) => b.upgradeRunning)) return;
    _poll = Timer(basesUpgradePollPause, () {
      if (mounted) ref.invalidate(basesRegistryProvider);
    });
  }

  /// Runs [body] against the API, then reloads the registry. The registry
  /// belongs to the session (no autoDispose), so it is reread even if the list
  /// is gone while the server is responding, through the container taken before
  /// the async gap.
  Future<String?> _withApi(Future<String?> Function(BasesApi api) body) async {
    final session = ProviderScope.containerOf(context, listen: false);
    final message = await body(ref.read(basesApiProvider));
    session.invalidate(basesRegistryProvider);
    return message;
  }

  Future<String?> _choose() async {
    final b = _base;
    if (b != null) widget.onChoose(b.id);
    return null;
  }

  /// «Видалити…» asks for the database name, then the server administrator
  /// password. A database nobody can enter (an older format, a damaged file, a
  /// database without people) is deleted the same way.
  Future<String?> _delete() async {
    final b = _base;
    if (b == null) return null;
    final confirm = await showAppDialog<String>(
      context,
      builder: (_) => ConfirmByNameDialog(
        title: 'Видалити базу «${b.name}»?',
        name: b.name,
        action: 'Видалити',
        message: const [
          'Базу буде перенесено до кошика в теці даних. Відновити її '
              'можна вручну з теки trash.',
        ],
      ),
    );
    if (confirm == null || !mounted) return null;
    final changed = widget.onChanged;
    return _withApi((api) async {
      final message = await withServerPassword<String?>(
        context,
        ref,
        action: 'Видалити базу',
        call: (password) => runEndingOtherSessions(context, (force) async {
          await api.delete(
            b.id,
            confirm,
            force: force,
            serverPassword: password,
          );
          return 'Базу «${b.name}» видалено';
        }),
      );
      if (message != null) {
        if (mounted) {
          await ref.read(authProvider.notifier).forgetRecentBase(b.id);
        }
        changed?.call(b.id);
      }
      return message;
    });
  }

  /// «Скинути…»: after its name is typed, the selected database becomes empty
  /// or a demo company of one year; the server backs it up first. Here the
  /// server administrator does this with their password. Nobody is signed in,
  /// so the months of a demo database with volume are not filled from here
  /// (`infobase.demo.extend` needs a session); resetting to «Повний» is in
  /// «Адміністрування → Ця база».
  Future<String?> _reset() async {
    final b = _base;
    if (b == null) return null;
    final info = await ref.read(systemInfoProvider.future);
    if (!mounted) return null;
    final templates = await ref.read(demoTemplatesProvider.future);
    if (!mounted) return null;
    final choice = await showAppDialog<ResetChoice>(
      context,
      builder: (_) => ResetBaseDialog(
        name: b.name,
        templates: templates,
        defaultYear: info.todayYear - 1,
      ),
    );
    if (choice == null || !mounted) return null;
    final changed = widget.onChanged;
    return _withApi((api) async {
      // If others are in the database, their names are shown with «Завершити
      // їхні сеанси».
      final done = await withServerPassword(
        context,
        ref,
        action: 'Скинути базу',
        call: (serverPassword) => runEndingOtherSessions(
          context,
          (force) async => (
            result: await api.reset(
              id: b.id,
              confirm: choice.confirm,
              toTemplate: choice.toTemplate,
              template: choice.template,
              year: choice.year,
              force: force,
              serverPassword: serverPassword,
            ),
          ),
        ),
      );
      if (done == null) return null;
      changed?.call(b.id);
      return resetMessage(b.name, choice, done.result.backup);
    });
  }

  /// «Змінити пароль…» (`server.adminPassword.set`), «Задати пароль…» while
  /// there is none and this client may set the first one. The new one is what
  /// the program keeps while the databases are open.
  Future<String?> _changePassword() async {
    final status = ref.read(serverAdminStatusProvider);
    if (status == null) return null;
    final done = await showAppDialog<ServerAdminPasswordOutcome>(
      context,
      builder: (_) => ServerAdminPasswordDialog(first: !status.passwordSet),
    );
    return done == null ? null : 'Пароль адміністратора програми збережено';
  }

  /// «Увійти як адміністратор програми»: the password is checked and kept in
  /// memory while the user works with the databases, so the actions of the
  /// server ask no more.
  Future<String?> _enterServerAdmin() async {
    final password = await serverPasswordFor(
      context,
      ref,
      action: 'Вхід адміністратора програми',
    );
    if (password == null) return null;
    return 'Ви ввійшли як адміністратор програми';
  }

  /// Opens «Журнал серверних дій» with the server administrator password.
  Future<String?> _serverJournal() async {
    final password = await serverPasswordFor(
      context,
      ref,
      action: 'Журнал серверних дій',
    );
    if (password == null || !mounted) return null;
    await showAppDialog<void>(
      context,
      builder: (_) => ServerJournalDialog(password: password),
    );
    return null;
  }

  /// «Скопіювати посилання для входу»: an address that opens the login form
  /// with the name of this database filled in.
  Future<String?> _copyLink() async {
    final base = _base;
    if (base == null) return null;
    final Uri client = currentPageUri() ?? ref.read(serverUrlProvider);
    await Clipboard.setData(
      ClipboardData(text: AppRoutes.loginLink(client, base.name)),
    );
    return 'Скопійовано посилання для входу в базу «${base.name}»';
  }

  void _move(int delta) {
    if (_bases.isEmpty) return;
    final i = _bases.indexWhere((b) => b.id == _base?.id);
    final next = (i + delta).clamp(0, _bases.length - 1);
    setState(() => _selected = _bases[next].id);
  }

  /// A double click (a tap of a finger) on [b]: selects it, then «Увійти»
  /// runs for it once the actions are built for the new selection.
  void _openRow(BaseInfo b) {
    setState(() => _selected = b.id);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_host.currentState?.run('choose'));
    });
  }

  /// The actions of the «Адміністратор програми» card.
  static const _serverActions = {
    'serverJournal',
    'serverAdminEnter',
    'serverAdminLeave',
    'serverAdminPassword',
  };

  List<AppAction> _actions(
    BaseInfo? base,
    ServerAdminStatus? admin,
    String? serverRefusal,
  ) => [
    AppAction(
      id: 'choose',
      label: 'Увійти',
      icon: DsIcons.logIn,
      shortcut: const SingleActivator(LogicalKeyboardKey.enter),
      primary: true,
      enabled: base != null,
      run: _choose,
    ),
    AppAction(
      id: 'create',
      label: 'Створити базу…',
      icon: DsIcons.add,
      shortcut: AppCommands.create,
      // A server action: without its password, nobody here can create a
      // database.
      enabled: serverRefusal == null,
      disabledReason: serverRefusal,
      run: () async {
        widget.onNewBase();
        return null;
      },
    ),
    // Only where the login asks for the name of the database: elsewhere it is
    // chosen from the list.
    if (ref.read(authProvider).status?.loginByName ?? false)
      AppAction(
        id: 'copyLink',
        label: 'Скопіювати посилання для входу',
        icon: DsIcons.link,
        hint: 'Людині лишиться ввести ім\'я та пароль',
        enabled: base != null,
        run: _copyLink,
      ),
    // Destructive but without `confirm`: both ask for the database name to be
    // typed in their own dialogs (`ConfirmByNameDialog`, `ResetBaseDialog`).
    AppAction(
      id: 'reset',
      label: 'Скинути…',
      icon: DsIcons.reset,
      destructive: true,
      enabled: base != null && serverRefusal == null,
      disabledReason: serverRefusal,
      run: _reset,
    ),
    AppAction(
      id: 'markDeletion',
      label: 'Видалити…',
      icon: DsIcons.delete,
      shortcut: AppCommands.markDeletion,
      destructive: true,
      enabled: base != null && serverRefusal == null,
      disabledReason: serverRefusal,
      run: _delete,
    ),
    AppAction(
      id: 'back',
      label: 'Назад до входу',
      icon: DsIcons.arrowLeft,
      shortcut: const SingleActivator(LogicalKeyboardKey.escape),
      run: () async {
        widget.onBack();
        return null;
      },
    ),
    AppAction(
      id: 'serverJournal',
      label: 'Журнал серверних дій',
      icon: DsIcons.server,
      hint: 'Що робив сервер: бази, мережевий доступ, пароль адміністратора',
      enabled: serverRefusal == null,
      disabledReason: serverRefusal,
      run: _serverJournal,
    ),
    AppAction(
      id: 'serverAdminEnter',
      label: 'Увійти як адміністратор програми',
      icon: DsIcons.shield,
      enabled: serverRefusal == null,
      disabledReason: serverRefusal,
      run: _enterServerAdmin,
    ),
    AppAction(
      id: 'serverAdminPassword',
      label: admin?.passwordSet ?? true ? 'Змінити пароль…' : 'Задати пароль…',
      icon: DsIcons.password,
      enabled: serverRefusal == null && !(admin?.fixedByEnvironment ?? false),
      disabledReason:
          serverRefusal ??
          (admin?.fixedByEnvironment ?? false
              ? 'Пароль задано змінною оточення OBLIK_SERVER_ADMIN_PASSWORD: '
                    'змінити його можна лише там'
              : null),
      run: _changePassword,
    ),
    AppAction(
      id: 'serverAdminLeave',
      label: 'Вийти з режиму адміністратора',
      icon: DsIcons.logOut,
      run: () async {
        ref.read(serverAdminProvider.notifier).leave();
        return 'Пароль адміністратора програми програма більше не пам\'ятає';
      },
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final base = _base;
    final admin = ref.watch(serverAdminStatusProvider);
    final serverRefusal = ref.watch(serverActionRefusalProvider);
    final entered = ref.watch(serverAdminProvider) != null;
    final actions = _actions(base, admin, serverRefusal);
    return ActionHost(
      key: _host,
      actions: actions,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.arrowDown): () => _move(1),
          const SingleActivator(LogicalKeyboardKey.arrowUp): () => _move(-1),
        },
        child: Focus(
          focusNode: _focus,
          autofocus: true,
          child: Column(
            key: const Key('bases-manager'),
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              // On a phone the title and «Назад до входу» may take two lines.
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: DsSpace.md,
                runSpacing: DsSpace.sm,
                children: [
                  Text(
                    'Керування базами',
                    style: theme.textTheme.headlineSmall,
                  ),
                  const ActionButtons(only: ['back']),
                ],
              ),
              const SizedBox(height: DsSpace.md),
              DsCard(
                margin: EdgeInsets.zero,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final b in _bases)
                      _BaseRow(
                        base: b,
                        current: b.id == widget.selected,
                        selected: b.id == base?.id,
                        onTap: () {
                          setState(() => _selected = b.id);
                          _focus.requestFocus();
                        },
                        onOpen: () => _openRow(b),
                      ),
                  ],
                ),
              ),
              if ((base == null ? null : _upgradeNotice(base))
                  case final notice?) ...[
                const SizedBox(height: DsSpace.md),
                notice,
              ],
              const SizedBox(height: DsSpace.md),
              // In a phone window the buttons stay on one line: «Увійти»
              // remains a button and the others go into «⋮» beside it, with the
              // same `action:<id>` ids.
              ActionFold(
                key: const Key('bases-commands'),
                child: ActionButtons(
                  only: [
                    for (final a in actions)
                      if (!_serverActions.contains(a.id) && a.id != 'back')
                        a.id,
                  ],
                ),
              ),
              const SizedBox(height: DsSpace.sm),
              const _ActionBusyBar(),
              const SizedBox(height: DsSpace.lg),
              if (admin != null) ...[
                _ServerAdminBar(entered: entered, refusal: serverRefusal),
                const SizedBox(height: DsSpace.lg),
              ],
              if (widget.registry.offsite case final offsite?) ...[
                offsiteNotice(offsite),
                const SizedBox(height: DsSpace.lg),
              ],
              Text(
                [
                  'Перед скиданням бази програма створить її резервну '
                      'копію. Перейменувати, скопіювати чи скинути відкриту '
                      'базу можна й у ній: «Адміністрування → Ця база».',
                  if (widget.registry.dataDir != null)
                    'Дані зберігаються у: ${widget.registry.dataDir}',
                ].join('\n'),
                style: theme.textTheme.bodySmall,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// What the server is doing or did with the database [b] after a program
/// update: the progress of its upgrade or re-closing, or the months it left for
/// the accountant (which month, why and what to do, since the list alone says
/// only «не дозаповнено»). `null` if there is nothing to say.
Widget? baseUpgradeNotice(BaseInfo b, {required String whatToDo}) {
  if (b.upgradeRunning) {
    return NoticeBanner(
      key: const Key('base-upgrade-notice'),
      tone: StatusTone.info,
      icon: DsIcons.sync,
      text: b.upgradeMessage?.isNotEmpty ?? false
          ? b.upgradeMessage!
          : 'Програма оновлює базу після оновлення програми',
      details: const [
        'Стан оновлюється сам. Працювати в інших базах можна вже зараз.',
      ],
    );
  }
  if (!b.monthsLeft) return null;
  return NoticeBanner(
    key: const Key('base-upgrade-notice'),
    tone: StatusTone.warning,
    icon: DsIcons.calendarOff,
    text:
        'Після оновлення програми частину місяців лишено бухгалтерові: '
        'програма не перезакриває місяці, дані чи норми яких міг змінити '
        'бухгалтер',
    details: [
      ...b.upgradeLeft,
      if (b.seedingUnfinished)
        'Демо-база: «Дозаповнити демо-дані» в «Адміністрування → Ця база» '
            'закриє ці місяці сама.'
      else
        whatToDo,
    ],
  );
}

Widget? _upgradeNotice(BaseInfo b) => baseUpgradeNotice(
  b,
  whatToDo:
      'Що зробити: увійдіть у базу, перевірте названий місяць і закрийте '
      'місяці в «Закритті періоду».',
);

/// «Адміністратор програми»: the administrator's password, the server journal,
/// and whether the program is holding the password now. If the password is not
/// set (a server run by an operator), it says why none of this can be done.
class _ServerAdminBar extends StatelessWidget {
  const _ServerAdminBar({required this.entered, required this.refusal});

  /// The password was entered and is kept in memory.
  final bool entered;

  /// Why no server action can be done here.
  final String? refusal;

  @override
  Widget build(BuildContext context) => TitledCard(
    key: const Key('server-admin-bar'),
    icon: DsIcons.shield,
    title: 'Адміністратор програми',
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(switch ((refusal, entered)) {
          (final r?, _) => r,
          (null, true) =>
            'Ви ввійшли як адміністратор програми: доки ви працюєте з '
                'базами, програма не питатиме його пароль.',
          (null, false) =>
            'Створити, скинути чи видалити базу можна з паролем '
                'адміністратора програми: тим, що задали, коли встановлювали '
                'програму. Для входу в базу він не потрібен.',
        }),
        const SizedBox(height: DsSpace.md),
        ActionButtons(
          only: [
            'serverAdminPassword',
            'serverJournal',
            if (entered) 'serverAdminLeave' else 'serverAdminEnter',
          ],
        ),
      ],
    ),
  );
}

/// The bar under the buttons while an action of the nearest [ActionHost]
/// talks to the server (not while it waits for its dialog).
class _ActionBusyBar extends StatelessWidget {
  const _ActionBusyBar();

  @override
  Widget build(BuildContext context) {
    final host = ActionHost.of(context);
    return ValueListenableBuilder<int>(
      valueListenable: DialogHost.openCount,
      builder: (context, _, _) =>
          BusyBar(busy: host.busy && !host.waitsForDialog),
    );
  }
}

/// A row of the database list. With a mouse, a click selects and a double click
/// opens (Enter is «Увійти»); with a finger, a tap opens and a long press
/// selects (as in every list). On a phone the description goes under the name:
/// beside it, the name would get only a few pixels and break one letter per
/// line.
class _BaseRow extends ConsumerWidget {
  const _BaseRow({
    required this.base,
    required this.current,
    required this.selected,
    required this.onTap,
    required this.onOpen,
  });

  final BaseInfo base;

  /// The database of the login form.
  final bool current;
  final bool selected;
  final VoidCallback onTap;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final filling = ref.watch(
      demoFillProvider.select(
        (f) => f?.running == true && f?.baseId == base.id,
      ),
    );
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    bool touch() => InputModeScope.of(context) == InputMode.touch;
    final name = Text(
      key: Key('base-name-${base.id}'),
      base.name,
      style: TextStyle(fontWeight: current ? DsFontWeight.strong : null),
    );
    Widget description({TextAlign? align}) => Text(
      key: Key('base-description-${base.id}'),
      describeBase(base, filling: filling),
      style: theme.textTheme.bodySmall,
      textAlign: align,
    );
    return Material(
      color: selected ? scheme.primaryContainer : Colors.transparent,
      child: InkWell(
        key: Key('base-row-${base.id}'),
        // Selects immediately (a plain onTap waits for the double-tap timeout).
        onTapDown: (_) {
          if (!touch()) onTap();
        },
        onTap: () {
          if (touch()) onOpen();
        },
        // A finger tap opens immediately, without waiting for a second tap.
        onDoubleTap: touch() ? null : onOpen,
        // A finger held selects without opening; the mouse held down is
        // still a click.
        child: FingerLongPress(
          onLongPressStart: (_) => onTap(),
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: DsSpace.xl,
              vertical: DsSpace.md,
            ),
            child: Row(
              children: [
                SizedBox(
                  width: DsSize.iconLg,
                  child: current
                      ? Icon(
                          key: const Key('base-current'),
                          DsIcons.disc,
                          size: DsSpace.md,
                          color: scheme.primary,
                        )
                      : null,
                ),
                Expanded(
                  child: LayoutBuilder(
                    // On a phone the description goes under the name. On wider
                    // screens they share the row: a long description wraps at
                    // the end and leaves the name at least half of the row, so
                    // a long name wraps by words, not one letter per line; a
                    // short description stays at the right edge.
                    builder: (context, constraints) =>
                        DsBreakpoint.isPhone(constraints.maxWidth)
                        ? Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [name, description()],
                          )
                        : Row(
                            mainAxisAlignment: MainAxisAlignment.spaceBetween,
                            children: [
                              Expanded(child: name),
                              const SizedBox(width: DsSpace.lg),
                              Flexible(
                                child: description(align: TextAlign.end),
                              ),
                            ],
                          ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// «демо 2025 · відкрито сьогодні · 12,4 МБ».
///
/// [filling]: this window is currently adding months of demo data to the database.
String describeBase(BaseInfo b, {DateTime? now, bool filling = false}) {
  final seeding = b.seeding;
  final parts = <String>[
    if (seeding != null)
      seeding.volume == DemoVolume.smoke.wire
          ? 'демо, малий обсяг'
          : 'демо, повний обсяг'
    else if (b.isDemo)
      b.templateYear == null ? 'демо' : 'демо ${b.templateYear}'
    else
      'власна',
    if (b.upgrading)
      'оновлюється після оновлення програми'
    else if (b.upgradeState == UpgradeState.reclosing)
      'перезакриває місяці після оновлення'
    else if (b.monthsLeft)
      'місяці лишено бухгалтерові'
    else if (seeding != null && !seeding.complete)
      filling ? 'ще заповнюється' : 'не дозаповнено',
  ];
  // The day of the user, not of UTC: a database closed at half past midnight
  // was «відкрито вчора» a minute later.
  final opened = b.lastOpenedAt?.toLocal();
  if (opened != null) {
    final today = now ?? DateTime.now();
    final days = DateTime(
      today.year,
      today.month,
      today.day,
    ).difference(DateTime(opened.year, opened.month, opened.day)).inDays;
    parts.add(switch (days) {
      <= 0 => 'відкрито сьогодні',
      1 => 'відкрито вчора',
      _ => 'відкрито ${Fmt.date(Fmt.iso(opened))}',
    });
  }
  final size = b.sizeBytes;
  if (size != null && size > 0) {
    final mb = size / (1024 * 1024);
    parts.add('${mb.toStringAsFixed(1).replaceAll('.', ',')} МБ');
  }
  return parts.join(' · ');
}
