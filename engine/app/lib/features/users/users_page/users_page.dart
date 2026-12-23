import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/sections.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/rpc/change_poller.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../auth/auth_api.dart';
import '../../auth/auth_controller.dart';
import '../../auth/password_dialog/password_dialog.dart';
import '../../help/help_link.dart';
import '../../sections/sections_provider.dart';
import '../access_api.dart';
import 'agent_tokens_view.dart';
import '../users_routes.dart';
import 'roles_view/roles_view.dart';
import 'sessions_view.dart';
import 'user_dialog/user_dialog.dart';
import 'user_rights_dialog/user_rights_dialog.dart';
import '../../../core/models/server_enums.g.dart';

/// `user.list` (including disabled users if requested).
final usersListProvider = FutureProvider.autoDispose
    .family<List<UserInfo>, bool>((ref, includeDisabled) {
      reloadAccess(ref);
      return ref
          .watch(authApiProvider)
          .userList(includeDisabled: includeDisabled);
    });

/// `session.list` of the current database, re-read when somebody logs in, logs
/// out or loses a session (the `session` change in the feed) and when the
/// database was replaced (`"*"`). The feed does not carry what people have
/// open, so «Хто працює» re-reads the list on a timer while it is shown
/// ([sessionsRefreshProvider]).
final sessionsListProvider = FutureProvider.autoDispose<List<SessionRow>>((
  ref,
) {
  reloadOnChanges(ref, (c) => c.entity == 'SESSION' || c.entity == '*');
  return ref.watch(authApiProvider).sessions();
});

/// While «Хто працює» is shown, re-reads [sessionsListProvider] at the pace of
/// the change poller, so «Зараз» follows what people open and close: every
/// [ChangePoller.activeInterval] in the foreground, every
/// [ChangePoller.backgroundInterval] behind other windows, and never while the
/// OS has the app put away.
final sessionsRefreshProvider = Provider.autoDispose<void>((ref) {
  final poller = ref.watch(changePollerProvider);
  final backgroundTicks =
      ChangePoller.backgroundInterval.inMilliseconds ~/
      ChangePoller.activeInterval.inMilliseconds;
  var ticks = 0;
  final timer = Timer.periodic(ChangePoller.activeInterval, (_) {
    ticks++;
    final due = switch (poller.pace) {
      PollPace.active => true,
      PollPace.background || PollPace.hidden => ticks >= backgroundTicks,
      PollPace.stopped => false,
    };
    if (!due) return;
    ticks = 0;
    ref.invalidate(sessionsListProvider);
  });
  ref.onDispose(timer.cancel);
});

/// Tabs of «Користувачі» (`/admin/users?tab=…`).
enum UsersTab {
  users('Користувачі'),
  roles('Ролі'),
  sessions('Хто працює'),
  tokens('Токени агентів');

  const UsersTab(this.label);

  final String label;

  static UsersTab parse(String? wire) =>
      UsersTab.values.where((t) => t.name == wire).firstOrNull ?? users;
}

/// The help topic that F1 opens on the tab [tab]: for «Ролі», the section «Ролі
/// й права» of «Користувачі і журнал змін»; for the tokens, «Доступ агентів
/// (LLM)» of «Адміністрування»; for the rest, the users page.
HelpTopic helpTopicOf(UsersTab tab) => switch (tab) {
  UsersTab.roles => usersRolesHelp,
  UsersTab.tokens => const PageHelpTopic('admin', anchor: 'доступ-агентів-llm'),
  UsersTab.users || UsersTab.sessions => const PageHelpTopic('users'),
};

/// The «Користувачі» screen of «Адміністрування»: the server puts it into the
/// menu of whoever may manage users and roles («Користувачі й ролі»). The
/// «Ролі» tab goes with it («Вкладка екрана»), so someone who reaches the page
/// through «Підключити ШІ-агента» does not see roles they cannot read.
const MenuObject usersScreen = (
  kind: MenuItemKind.processor,
  code: 'admin.usersScreen',
);

/// «Адміністрування → Користувачі»: the database's users with their roles,
/// «Ролі», «Хто працює» and «Токени агентів». A user's roles determine what
/// they may do, and the server checks it; the change journal records who did
/// what. An AI agent acts on behalf of the person who issued its token.
///
/// [connect] (`AppRoutes.agentConnect`: «Адміністрування → Підключити
/// ШІ-агента», Ctrl+K) opens «Підключити ШІ-агента» over the page; once it
/// closes, the address loses `connect`, so the same command opens it again.
class UsersPage extends ConsumerStatefulWidget {
  const UsersPage({
    super.key,
    this.initialTab = UsersTab.users,
    this.connect = false,
  });

  final UsersTab initialTab;
  final bool connect;

  @override
  ConsumerState<UsersPage> createState() => _UsersPageState();
}

class _UsersPageState extends ConsumerState<UsersPage> {
  bool _connecting = false;

  @override
  void initState() {
    super.initState();
    _maybeConnect();
  }

  @override
  void didUpdateWidget(UsersPage old) {
    super.didUpdateWidget(old);
    _maybeConnect();
  }

  void _maybeConnect() {
    if (!widget.connect || _connecting) return;
    _connecting = true;
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted) return;
      final outcome = await connectAiAgent(context, ref);
      _connecting = false;
      // «Що може агент…» has gone on to «Опис API».
      if (mounted && !outcome.readMethods) context.go(AppRoutes.agentTokens);
    });
  }

  static Widget _view(UsersTab tab) => HelpTopicScope(
    topic: helpTopicOf(tab),
    child: switch (tab) {
      UsersTab.users => const UsersView(),
      UsersTab.roles => const RolesView(),
      UsersTab.sessions => const SessionsView(),
      UsersTab.tokens => const AgentTokensView(),
    },
  );

  @override
  Widget build(BuildContext context) {
    // The tabs wait for the user's menu, so «Ролі» does not flash for users it
    // is not meant for (menuShowsOf: hidden while the menu loads, everything
    // shown when it cannot be read, and the server still rejects the requests).
    final access = ref.watch(menuAccessProvider);
    final loading = !access.hasValue && !access.hasError;
    final roles = menuShowsOf(access)(usersScreen);
    final tabs = [
      for (final t in UsersTab.values)
        if (t != UsersTab.roles || roles) t,
    ];
    final initial = tabs.indexOf(widget.initialTab);
    return PageFrame(
      title: 'Користувачі',
      subtitle:
          'Хто працює з цією базою і що кожен може: ролі дають права; '
          'ШІ-агент діє від імені людини, що видала йому токен',
      busy: loading,
      child: loading
          ? const SizedBox.shrink()
          : SectionTabs(
              key: ValueKey(tabs.length),
              initialIndex: initial < 0 ? 0 : initial,
              tabs: [
                for (final t in tabs)
                  AppTab(t.label, key: Key('users-tab-${t.name}')),
              ],
              children: [for (final t in tabs) _view(t)],
            ),
    );
  }
}

/// The «Користувачі» tab: Ins creates, Enter / F2 edits (including the roles),
/// «Права користувача…» shows what the user may do and why, and Del disables or
/// enables (a disabled user's agent tokens stop working too).
class UsersView extends ConsumerStatefulWidget {
  const UsersView({super.key});

  @override
  ConsumerState<UsersView> createState() => _UsersViewState();
}

class _UsersViewState extends ConsumerState<UsersView> {
  bool _showDisabled = false;

  /// The table: a dialog of the list returns the keyboard to it, even if a
  /// button opened the dialog («Після закриття форми»).
  final _table = FocusNode(debugLabel: 'users-table');

  @override
  void dispose() {
    _table.dispose();
    super.dispose();
  }

  void _reload() {
    ref
      ..invalidate(usersListProvider(_showDisabled))
      ..invalidate(sessionsListProvider);
  }

  /// Runs [open], an action that opens a dialog: the dialog reports its
  /// own result and errors.
  Future<String?> _dialog(Future<void> Function() open) async {
    await open();
    if (mounted) _table.requestFocus();
    return null;
  }

  Future<void> _create() async {
    final saved = await showAppDialog<UserInfo>(
      context,
      builder: (_) => const UserDialog(),
    );
    if (saved == null || !mounted) return;
    _reload();
    showSnack(context, 'Користувача «${saved.name}» створено');
  }

  Future<void> _edit(UserInfo u) async {
    final saved = await showAppDialog<UserInfo>(
      context,
      builder: (_) => UserDialog(user: u),
    );
    if (saved == null || !mounted) return;
    if (saved.id == ref.read(authProvider).user?.id) {
      ref.read(authProvider.notifier).renamed(saved.name);
    }
    _reload();
  }

  Future<void> _password(UserInfo u) async {
    final changed = await showAppDialog<PasswordOutcome>(
      context,
      builder: (_) => PasswordDialog(
        userId: u.id,
        userName: u.name,
        hasPassword: u.hasPassword,
        self: u.id == ref.read(authProvider).user?.id,
      ),
    );
    if (changed != PasswordOutcome.changed || !mounted) return;
    _reload();
    showSnack(context, 'Пароль користувача «${u.name}» змінено');
  }

  Future<void> _rights(UserInfo u) => showAppDialog<void>(
    context,
    builder: (_) => UserRightsDialog(userId: u.id, userName: u.name),
  );

  Future<String?> _toggle(UserInfo u) async {
    final api = ref.read(authApiProvider);
    if (u.disabled) {
      await api.userEnable(u.id);
    } else {
      await api.userDisable(u.id);
    }
    if (mounted) _reload();
    return 'Користувача «${u.name}» ${u.disabled ? 'увімкнено' : 'вимкнено'}';
  }

  List<AppAction> _actions(UserInfo? u) {
    final editable = u != null && !u.isSystem;
    const system = 'Службового користувача не змінюють';
    return [
      AppAction(
        id: 'create',
        label: 'Створити',
        icon: Icons.person_add_alt,
        shortcut: AppCommands.create,
        primary: true,
        run: () => _dialog(_create),
      ),
      AppAction(
        id: 'open',
        label: 'Змінити',
        shortcut: AppCommands.open,
        enabled: editable,
        disabledReason: u == null ? null : system,
        run: () => _dialog(() => _edit(u!)),
      ),
      AppAction(
        id: 'setPassword',
        label: 'Задати пароль…',
        enabled: editable,
        disabledReason: u == null ? null : system,
        run: () => _dialog(() => _password(u!)),
      ),
      AppAction(
        id: 'rights',
        label: 'Права користувача…',
        icon: Icons.verified_user_outlined,
        enabled: editable,
        disabledReason: u == null ? null : system,
        run: () => _dialog(() => _rights(u!)),
      ),
      connectAiAgentAction(context, ref),
      if (u != null && u.disabled)
        AppAction(
          id: 'markDeletion',
          label: 'Увімкнути',
          shortcut: AppCommands.markDeletion,
          run: () => _toggle(u),
        )
      else
        AppAction(
          id: 'markDeletion',
          label: 'Вимкнути',
          shortcut: AppCommands.markDeletion,
          enabled: editable,
          disabledReason: u == null ? null : system,
          destructive: true,
          confirm:
              'Користувач «${u?.name}» не зможе увійти, його сеанси буде '
              'завершено. Його ім\'я лишиться в журналі змін та історії '
              'версій. Увімкнути знову можна будь-коли.',
          run: () => _toggle(u!),
        ),
      AppAction(
        id: 'history',
        label: 'Історія змін',
        enabled: u != null,
        run: () async {
          // Pushed over the list, so «←» in «Журнал змін» comes back here.
          unawaited(
            context.push<Object?>(
              AppRoutes.auditJournal(
                entity: AuditEntity.user.wire,
                entityId: u!.id,
              ),
            ),
          );
          return null;
        },
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final online = {
      for (final s
          in ref.watch(sessionsListProvider).value ?? const <SessionRow>[])
        s.userId,
    };
    final me = ref.watch(currentUserProvider)?.id;
    // Users' roles are read only by those the roles are meant for: the «Ролі»
    // column is shown together with the «Ролі» tab ([usersScreen]).
    final showRoles = menuShowsOf(ref.watch(menuAccessProvider))(usersScreen);
    final roles = showRoles
        ? ref.watch(userRoleNamesProvider).value ??
              const <String, List<String>>{}
        : const <String, List<String>>{};
    return ListBuilder<UserInfo>(
      id: 'admin.users',
      focusNode: _table,
      value: ref.watch(usersListProvider(_showDisabled)),
      onRetry: _reload,
      rowKey: (u) => u.id,
      actions: _actions,
      emptyText: 'Користувачів ще немає',
      filters: SizedBox(
        width: 220,
        child: DsCheckboxField(
          key: const Key('users-show-disabled'),
          label: 'Показати вимкнених',
          value: _showDisabled,
          onChanged: (v) => setState(() => _showDisabled = v),
        ),
      ),
      rowTextStyle: (context, u) => u.disabled
          ? TextStyle(color: Theme.of(context).colorScheme.outline)
          : null,
      columns: [
        GridColumn(
          id: 'name',
          label: 'Ім\'я',
          flex: 3,
          sortKey: 'name',
          value: (u) => u.id == me ? '${u.name} (ви)' : u.name,
        ),
        GridColumn(
          id: 'kind',
          role: ColumnRole.code,
          label: 'Вид',
          sortKey: 'kind',
          value: (u) => u.isSystem ? 'службовий' : 'людина',
        ),
        GridColumn(
          id: 'position',
          label: 'Посада',
          flex: 3,
          sortKey: 'position',
          value: (u) => u.position,
        ),
        if (showRoles)
          GridColumn(
            id: 'roles',
            label: 'Ролі',
            flex: 3,
            sortKey: 'roles',
            value: (u) => (roles[u.id] ?? const []).join(', '),
          ),
        GridColumn(
          id: 'password',
          role: ColumnRole.code,
          label: 'Пароль',
          sortKey: 'password',
          // «тимчасовий» is a password given by the administrator: the user
          // sets their own at first login.
          value: (u) => !u.hasPassword
              ? 'ні'
              : u.mustChangePassword
              ? 'тимчасовий'
              : 'так',
        ),
        GridColumn(
          id: 'state',
          role: ColumnRole.code,
          label: 'Стан',
          sortKey: 'state',
          value: (u) => u.isSystem
              ? 'службовий'
              : u.disabled
              ? 'вимкнено'
              : 'активний',
        ),
        GridColumn(
          id: 'lastLogin',
          role: ColumnRole.code,
          label: 'Останній вхід',
          sortKey: 'lastLogin',
          value: (u) => Fmt.dateTime(u.lastLoginAt),
          sortValue: (u) => u.lastLoginAt,
        ),
        GridColumn(
          id: 'online',
          role: ColumnRole.code,
          label: 'Зараз у мережі',
          sortKey: 'online',
          value: (u) => online.contains(u.id) ? '•' : '',
        ),
      ],
    );
  }
}
