import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../auth/auth_api.dart';
import 'users_page.dart';

/// «Хто працює» (`session.list`): the sessions of this database and what each
/// has open («Зараз»: «редагує …», «виконує …»). Del or «Завершити сеанс» ends
/// another user's session after a confirmation; Ctrl+Shift+F5 refreshes. The
/// list updates on its own: on anyone's login, logout or ended session (the
/// `session` change in the feed), and for what people open and close (re-read
/// on the poller's timer).
class SessionsView extends ConsumerWidget {
  const SessionsView({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    void reload() => ref.invalidate(sessionsListProvider);
    // «Зараз» follows what people open and close: the list is read again on the
    // timer of the poller while it is shown
    ref.watch(sessionsRefreshProvider);
    final sessions = ref.watch(sessionsListProvider);

    List<AppAction> actions(SessionRow? s) => [
      AppAction(
        id: 'endSession',
        label: 'Завершити сеанс',
        shortcut: AppCommands.markDeletion,
        enabled: s != null && !s.self,
        disabledReason: s != null && s.self
            ? 'Щоб вийти самому, натисніть «Вийти» в меню користувача'
            : null,
        destructive: true,
        confirm:
            'Завершити сеанс користувача «${s?.userName}» (${s?.computer})? '
            'Незаписані зміни в його відкритих формах буде втрачено.',
        run: () async {
          await ref.read(authApiProvider).endSession(s!.id);
          if (context.mounted) reload();
          return 'Сеанс користувача «${s.userName}» завершено';
        },
      ),
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        icon: DsIcons.refresh,
        shortcut: AppCommands.refresh,
        run: () async {
          reload();
          return null;
        },
      ),
    ];

    return ListBuilder<SessionRow>(
      id: 'admin.sessions',
      value: sessions,
      onRetry: reload,
      rowKey: (s) => s.id,
      actions: actions,
      emptyText: 'Зараз ніхто не працює',
      columns: [
        GridColumn(
          id: 'userName',
          label: 'Користувач',
          flex: 3,
          value: (s) => s.self ? '${s.userName} (ви)' : s.userName,
        ),
        GridColumn(
          id: 'since',
          role: ColumnRole.date,
          label: 'З',
          value: (s) => Fmt.dateTime(s.since),
          sortValue: (s) => s.since,
        ),
        GridColumn(
          id: 'lastSeenAt',
          role: ColumnRole.code,
          label: 'Остання активність',
          value: (s) => Fmt.dateTime(s.lastSeenAt),
          sortValue: (s) => s.lastSeenAt,
        ),
        GridColumn(
          id: 'computer',
          label: 'Комп\'ютер',
          flex: 2,
          value: (s) => s.computer,
        ),
        GridColumn(
          id: 'agent',
          label: 'Програма',
          flex: 2,
          value: (s) => s.agent,
        ),
        GridColumn(id: 'now', label: 'Зараз', flex: 4, value: (s) => s.now),
      ],
    );
  }
}
