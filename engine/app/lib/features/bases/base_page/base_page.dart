import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/formatters.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../auth/auth_controller.dart';
import '../../settings/base_reset_card/base_reset_card.dart';
import '../base_dialogs/base_dialogs.dart';
import '../base_session.dart';
import '../bases_api.dart';
import '../bases_manager/bases_manager.dart';
import '../demo_fill.dart';
import '../offsite_copies.dart';
import '../other_sessions.dart';

/// «Адміністрування → Ця база» (`/admin/base`): the database this client works
/// in. Shows what it is and offers «Перейменувати» (F2), «Копія…», «Резервні
/// копії…», «Відкрити теку», «Дозаповнити демо-дані» (for a demo database with
/// unfinished months), «Вийти й обрати іншу базу» and its reset
/// ([BaseResetCard]). Every action goes by the session in this database
/// (`InBase` of `infobase.*`, the right «Ця база», the brick `admin_bases`).
/// The database list, a new database, and the reset and deletion of any
/// database by the server administrator are on the login screen
/// (`BasesManager`); the program itself has no «Бази».
class BasePage extends ConsumerWidget {
  const BasePage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final registry = ref.watch(basesRegistryProvider);
    final base = ref.watch(currentBaseProvider);
    return PageFrame(
      title: 'Ця база',
      subtitle: ref.watch(currentBaseNameProvider),
      child: registry.when(
        skipLoadingOnReload: true,
        loading: () => const LoadingIndicator(),
        error: (e, _) => ErrorPanel(
          error: e,
          onRetry: () => ref.invalidate(basesRegistryProvider),
        ),
        data: (r) => ListView(
          padding: DsPage.body,
          children: [
            if (r == null)
              const _DevelopmentModeCard()
            else if (base != null)
              _BaseCard(base: base, registry: r),
            const SizedBox(height: DsSpace.lg),
            const BaseResetCard(),
          ],
        ),
      ),
    );
  }
}

/// For `ledgerd serve --db`: one database, no registry.
class _DevelopmentModeCard extends ConsumerWidget {
  const _DevelopmentModeCard();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final info = ref.watch(systemInfoProvider).value;
    final file = info == null || info.dbFileName.isEmpty
        ? ''
        : ' «${info.dbFileName}»';
    return TitledCard(
      key: const Key('base-development-mode'),
      title: 'Одна база',
      child: Text(
        'Сервер запущено в режимі розробки: він працює з однією базою$file. '
        'Перелік баз, копії й резервні копії доступні, коли програму '
        'запущено звичайним способом (файл ledgerd без параметрів).',
      ),
    );
  }
}

/// The open database and its actions.
class _BaseCard extends ConsumerStatefulWidget {
  const _BaseCard({required this.base, required this.registry});

  final BaseInfo base;
  final BaseRegistry registry;

  @override
  ConsumerState<_BaseCard> createState() => _BaseCardState();
}

class _BaseCardState extends ConsumerState<_BaseCard> {
  BaseInfo get _base => widget.base;

  /// Runs [body] against the API, then reloads the registry (the name in the
  /// top bar and here follows it). The registry belongs to the session, so it
  /// is reread even if the page is gone by then.
  Future<String?> _withApi(Future<String?> Function(BasesApi api) body) async {
    final session = ProviderScope.containerOf(context, listen: false);
    final message = await body(ref.read(basesApiProvider));
    session.invalidate(basesRegistryProvider);
    return message;
  }

  Future<String?> _rename() async {
    final b = _base;
    final name = await showBaseNameDialog(
      context,
      title: 'Перейменувати базу',
      initial: b.name,
      action: 'Перейменувати',
      taken: [
        for (final o in widget.registry.bases)
          if (o.id != b.id) o.name,
      ],
    );
    if (name == null || name == b.name || !mounted) return null;
    return _withApi((api) async {
      await api.rename(b.id, name);
      return 'Базу перейменовано';
    });
  }

  Future<String?> _copy() async {
    final b = _base;
    final taken = baseNames(widget.registry);
    final name = await showBaseNameDialog(
      context,
      title: 'Копія бази «${b.name}»',
      initial: uniqueBaseName('${b.name} (копія)', taken),
      action: 'Створити копію',
      taken: taken,
    );
    if (name == null || !mounted) return null;
    return _withApi((api) async {
      await api.copy(b.id, name);
      return 'Копію «$name» створено. Щоб працювати в ній, вийдіть і '
          'оберіть її на екрані входу';
    });
  }

  Future<String?> _backups() async {
    final restored = await showAppDialog<bool>(
      context,
      builder: (_) => _BackupsDialog(base: _base),
    );
    if (restored == true && mounted) {
      reloadClientState(ref);
      context.go(AppRoutes.dashboard);
    }
    return null;
  }

  Future<String?> _reveal() => _withApi((api) async {
    await api.reveal(_base.id);
    return null;
  });

  /// «Дозаповнити демо-дані» fills the demo database's missing months in the
  /// background ([demoFillProvider]); the accountant goes to the Головна and
  /// works while the last days are filled.
  Future<String?> _resumeSeeding() async {
    final b = _base;
    final seeding = b.seeding;
    if (seeding == null || seeding.complete) return null;
    final fill = ref.read(demoFillProvider.notifier);
    final api = ref.read(basesApiProvider);
    // The period first: the filling moves it to its last month only if the
    // accountant keeps it (`DemoFillController.run`).
    await applyWorkingPeriod(ref, seeding.lastMonth);
    unawaited(fill.run(api, id: b.id, name: b.name, first: seeding));
    if (!mounted) return null;
    // The message is shown before leaving the page, or it would disappear with
    // the page.
    showInfoSnack(context, demoFillingMessage(b.name));
    context.go(AppRoutes.dashboard);
    return null;
  }

  List<AppAction> _actions(bool signedIn, bool local) => [
    AppAction(
      id: 'rename',
      label: 'Перейменувати…',
      icon: DsIcons.edit,
      // F2 is the «змінити» key.
      shortcut: AppCommands.open,
      run: _rename,
    ),
    AppAction(id: 'copy', label: 'Копія…', icon: DsIcons.copy, run: _copy),
    AppAction(
      id: 'backups',
      label: 'Резервні копії…',
      icon: DsIcons.history,
      run: _backups,
    ),
    // The folder opens on the computer of the server: only there.
    if (local)
      AppAction(
        id: 'reveal',
        label: 'Відкрити теку',
        icon: DsIcons.folderOpen,
        run: _reveal,
      ),
    if (_base.seedingUnfinished)
      AppAction(
        id: 'demoExtend',
        label: 'Дозаповнити демо-дані',
        icon: DsIcons.listAdd,
        hint: 'Заповнити місяці демо-даних, яких бракує, до вчорашнього дня',
        run: _resumeSeeding,
      ),
    if (signedIn)
      AppAction(
        id: 'leave',
        label: 'Вийти й обрати іншу базу',
        icon: DsIcons.logOut,
        run: () async {
          await leaveToOtherBase(context, ref);
          return null;
        },
      ),
  ];

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final auth = ref.watch(authProvider);
    final b = _base;
    final actions = _actions(auth.signedIn, auth.local);
    final notice = baseUpgradeNotice(
      b,
      whatToDo:
          'Що зробити: перевірте названий місяць і закрийте місяці в '
          '«Закритті періоду».',
    );
    return ActionHost(
      actions: actions,
      // The database keys (F2) work as soon as the page opens.
      child: Focus(
        autofocus: true,
        child: TitledCard(
          key: const Key('base-card'),
          icon: DsIcons.database,
          title: 'Відкрита база',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                b.name,
                key: const Key('base-card-name'),
                style: DsText.strong(context),
              ),
              const SizedBox(height: DsSpace.xs),
              Text(
                describeBase(b),
                key: const Key('base-card-description'),
                style: theme.textTheme.bodySmall,
              ),
              if (notice != null) ...[
                const SizedBox(height: DsSpace.md),
                notice,
              ],
              const SizedBox(height: DsSpace.lg),
              // In the window of a phone the buttons keep one line, the rest
              // go into «⋮».
              const ActionFold(
                key: Key('base-commands'),
                child: ActionButtons(),
              ),
              const SizedBox(height: DsSpace.sm),
              const _ActionBusyBar(),
              const SizedBox(height: DsSpace.md),
              Text(
                [
                  'Інші бази, нова база, скидання й видалення будь-якої бази — '
                      'на екрані входу: «Вийти й обрати іншу базу» → «Керування базами…».',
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

/// `infobase.backup.list` of a database.
final _backupsProvider = FutureProvider.autoDispose.family<BaseBackups, String>(
  (ref, baseId) => ref.watch(basesApiProvider).backups(baseId),
);

/// «Резервні копії»: the backups of [base], with «Створити копію зараз» and
/// «Відновити…» of a backup after the database name is typed. While one of
/// these runs, the others wait ([ActionHost]).
class _BackupsDialog extends ConsumerWidget {
  const _BackupsDialog({required this.base});

  final BaseInfo base;

  Future<String?> _restore(
    BuildContext context,
    WidgetRef ref,
    BackupInfo b,
  ) async {
    final confirm = await showAppDialog<String>(
      context,
      builder: (_) => ConfirmByNameDialog(
        title: 'Відновити базу з копії?',
        name: base.name,
        action: 'Відновити',
        message: [
          'Поточний стан бази «${base.name}» буде замінено копією '
              '«${b.file}».',
          'Перед відновленням програма збереже поточний стан окремою '
              'копією (before-restore).',
        ],
      ),
    );
    if (confirm == null || !context.mounted) return null;
    final api = ref.read(basesApiProvider);
    final done = await runEndingOtherSessions(context, (force) async {
      await api.restore(base.id, b.file, confirm, force: force);
      return true;
    });
    if (done == null || !context.mounted) return null;
    showInfoSnack(context, 'Базу відновлено з копії ${b.file}');
    Navigator.of(context).pop(true);
    return null;
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final theme = Theme.of(context);
    final backups = ref.watch(_backupsProvider(base.id));
    return ActionHost(
      actions: [
        AppAction(
          id: 'backupNow',
          label: 'Створити копію зараз',
          icon: DsIcons.save,
          run: () async {
            await ref.read(basesApiProvider).backup(base.id);
            if (context.mounted) ref.invalidate(_backupsProvider(base.id));
            return 'Резервну копію створено';
          },
        ),
        for (final b in backups.value?.files ?? const <BackupInfo>[])
          AppAction(
            id: 'restore:${b.file}',
            label: 'Відновити…',
            run: () => _restore(context, ref, b),
          ),
      ],
      child: AppDialog(
        key: const Key('backups-dialog'),
        title: 'Резервні копії «${base.name}»',
        size: DialogSize.large,
        dismiss: DialogDismiss.close,
        dismissResult: false,
        actions: const [
          ActionButtons(only: ['backupNow']),
        ],
        child: AsyncView<BaseBackups>(
          value: backups,
          data: (copies) {
            final list = copies.files;
            final offsite = copies.offsite;
            final notice = offsite == null
                ? null
                : baseOffsiteNotice(offsite, newest: list.firstOrNull?.file);
            if (list.isEmpty) {
              return const EmptyState(
                icon: DsIcons.history,
                message:
                    'Копій ще немає. Програма створює їх автоматично щодня, '
                    'а також перед скиданням, відновленням і оновленням.',
              );
            }
            return ListView(
              children: [
                if (notice != null) ...[
                  notice,
                  const SizedBox(height: DsSpace.md),
                ],
                for (final b in list)
                  ListTile(
                    dense: true,
                    title: Text(b.file),
                    subtitle: b.createdAt == null
                        ? null
                        : Text(
                            Fmt.dateTime(b.createdAt!.toIso8601String()),
                            style: theme.textTheme.bodySmall,
                          ),
                    trailing: Builder(
                      builder: (context) {
                        final host = ActionHost.of(context);
                        return TextButton(
                          onPressed: host.busy
                              ? null
                              : () => unawaited(host.run('restore:${b.file}')),
                          child: const Text('Відновити…'),
                        );
                      },
                    ),
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}
