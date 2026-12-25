import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../auth/auth_api.dart';
import '../../auth/server_admin.dart';

/// How many rows a page of the journal brings.
const serverJournalPageSize = 100;

/// The journal of the server read with a password, page after page: the
/// newest first; [ServerJournal.older] appends the next (older) page.
class ServerJournal extends AsyncNotifier<ServerJournalPage> {
  ServerJournal(this.password);

  /// The server administrator password the journal is read with.
  final String password;

  Future<ServerJournalPage> _page(int? before) async {
    try {
      return await ref
          .read(authApiProvider)
          .serverJournal(
            serverPassword: password,
            limit: serverJournalPageSize,
            before: before,
          );
    } on Object catch (e) {
      // The password was changed meanwhile, so it is asked for again next time.
      if (isServerPasswordRefusal(e)) {
        ref.read(serverAdminProvider.notifier).leave();
      }
      rethrow;
    }
  }

  @override
  Future<ServerJournalPage> build() => _page(null);

  /// «Старіші»: the next page after the rows shown.
  Future<void> older() async {
    final shown = state.value;
    final before = shown?.nextBefore;
    if (shown == null || before == null) return;
    final next = await _page(before);
    state = AsyncData(
      ServerJournalPage(
        items: [...shown.items, ...next.items],
        nextBefore: next.nextBefore,
      ),
    );
  }
}

/// [ServerJournal] of a password.
final serverJournalProvider = AsyncNotifierProvider.autoDispose
    .family<ServerJournal, ServerJournalPage, String>(ServerJournal.new);

/// «Журнал серверних дій»: what the server did, newest first: databases
/// created, copied, deleted, reset and restored; the first users; network
/// access; the server administrator password being set; rejected attempts with
/// a wrong password. It is data of the server, not of a database, so it is read
/// with the server administrator password ([password]) the dialog was opened
/// with. «Старіші» loads the next page; ↑ ↓ move between rows, Ctrl+Shift+F5
/// reloads, Esc closes.
class ServerJournalDialog extends ConsumerStatefulWidget {
  const ServerJournalDialog({super.key, required this.password});

  /// The server administrator password the journal is read with.
  final String password;

  @override
  ConsumerState<ServerJournalDialog> createState() =>
      _ServerJournalDialogState();
}

/// The tone of the result of [r]: months left for the accountant after an
/// update are a warning, not an error.
StatusTone serverJournalTone(ServerJournalRow r) => r.monthsLeft
    ? StatusTone.warning
    : r.refused
    ? StatusTone.error
    : StatusTone.success;

class _ServerJournalDialogState extends ConsumerState<ServerJournalDialog> {
  /// The id of the row whose full text is shown under the table (`null` means
  /// the first row).
  int? _selected;

  static final _columns = <GridColumn<ServerJournalRow>>[
    GridColumn(
      role: ColumnRole.code,
      id: 'at',
      label: 'Час',
      value: (r) => Fmt.dateTime(r.at),
      sortValue: (r) => r.id,
    ),
    GridColumn(
      id: 'action',
      label: 'Дія',
      flex: 3,
      value: (r) => r.actionLabel,
    ),
    GridColumn(
      role: ColumnRole.code,
      id: 'outcome',
      label: 'Результат',
      value: (r) => r.outcomeLabel,
      builder: (context, r) => Align(
        alignment: AlignmentDirectional.centerStart,
        child: StatusPill(label: r.outcomeLabel, tone: serverJournalTone(r)),
      ),
    ),
    GridColumn(
      id: 'base',
      label: 'База',
      flex: 2,
      value: (r) => r.baseName ?? r.baseId ?? '',
    ),
    GridColumn(id: 'who', label: 'Хто й звідки', flex: 2, value: (r) => r.who),
  ];

  /// The whole text of the selected row [r]: the column «Дія» of a long
  /// action (the months left after an update with their reason) is cut by
  /// its width, here it wraps.
  Widget _details(ServerJournalRow r) => withSemanticsId(
    'status:server-journal-details',
    NoticeBanner(
      key: const Key('server-journal-details'),
      tone: serverJournalTone(r),
      dense: true,
      text: r.actionLabel,
      details: [
        [
          Fmt.dateTime(r.at),
          r.outcomeLabel,
          if ((r.baseName ?? r.baseId) case final base?) 'база «$base»',
          r.who,
        ].join(' · '),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final password = widget.password;
    final provider = serverJournalProvider(password);
    final journal = ref.watch(provider);
    return ActionHost(
      actions: [
        AppAction(
          id: 'serverJournalRefresh',
          label: 'Оновити',
          icon: DsIcons.refresh,
          shortcut: AppCommands.refresh,
          run: () async {
            ref.invalidate(provider);
            return null;
          },
        ),
        AppAction(
          id: 'serverJournalOlder',
          label: 'Старіші',
          icon: DsIcons.chevronDown,
          enabled: journal.value?.nextBefore != null,
          disabledReason: 'Показано весь журнал',
          run: () async {
            await ref.read(provider.notifier).older();
            return null;
          },
        ),
      ],
      child: AppDialog(
        key: const Key('server-journal-dialog'),
        title: 'Журнал серверних дій',
        icon: DsIcons.server,
        size: DialogSize.large,
        dismiss: DialogDismiss.close,
        // ↑ ↓ move between rows immediately; Esc closes.
        dismissAutofocus: false,
        actions: const [
          ActionButtons(only: ['serverJournalRefresh', 'serverJournalOlder']),
        ],
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Text(
              'Що робив сервер: бази створено, скопійовано, скинуто, '
              'видалено; перші користувачі баз; мережевий доступ; пароль '
              'адміністратора програми; спроби з неправильним паролем. '
              'Новіші — зверху. Пароль сюди не пишеться ніколи.',
            ),
            const SizedBox(height: DsSpace.md),
            Expanded(
              child: AsyncView<ServerJournalPage>(
                value: journal,
                onRetry: () => ref.invalidate(provider),
                data: (page) {
                  final shown =
                      page.items.where((r) => r.id == _selected).firstOrNull ??
                      page.items.firstOrNull;
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Expanded(
                        child: DenseTable<ServerJournalRow>(
                          semanticsId: 'server-journal',
                          columns: _columns,
                          rows: page.items,
                          autofocus: true,
                          rowKey: (r) => r.id,
                          emptyText: 'Журнал серверних дій порожній',
                          onSelectionChanged: (_, r) =>
                              setState(() => _selected = r.id),
                        ),
                      ),
                      if (shown != null) ...[
                        const SizedBox(height: DsSpace.sm),
                        _details(shown),
                      ],
                    ],
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
  }
}
