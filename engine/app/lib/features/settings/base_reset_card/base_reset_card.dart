import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../shell/routes.dart';
import '../../bases/base_dialogs/base_dialogs.dart';
import '../../bases/base_session.dart';
import '../../bases/bases_api.dart';
import '../../bases/demo_fill.dart';
import '../../bases/other_sessions.dart';
import '../settings_api.dart';

/// What the reset dialog returned.
class ResetChoice {
  const ResetChoice({
    required this.confirm,
    required this.toTemplate,
    this.template,
    this.year,
    this.volume,
  });

  /// The database name as typed by the user.
  final String confirm;
  final bool toTemplate;
  final String? template;

  /// The demo year; `null` with [volume] `FULL`.
  final int? year;

  /// `FULL` for a demo database with volume, whose months are filled after the
  /// reset; `null` for the story of [year].
  final DemoVolume? volume;

  /// Whether this is a reset to a demo database with volume.
  bool get full => toTemplate && volume == DemoVolume.full;
}

/// The message after a finished reset: what the database became and its backup.
String resetMessage(String name, ResetChoice choice, String? backup) => [
  choice.full
      ? 'Базу «$name» скинуто до демо-підприємства з повним обсягом: '
            'місяці заповнюються у фоні.'
      : choice.toTemplate
      ? 'Базу «$name» скинуто й заповнено демо-даними за ${choice.year} рік.'
      : 'Базу «$name» скинуто: вона порожня.',
  if (backup != null) 'Резервна копія: $backup',
].join(' ');

/// «База даних»: the open database and «Скинути базу…» (the user requirement
/// «дані зберігаються, доки не натиснуто Скинути»). Shown in «Адміністрування →
/// Ця база» (`/admin/base`) and on the «База даних» settings tab (`/settings`).
/// The database list of the login screen (`BasesManager`) resets any database
/// with the same [ResetBaseDialog], using the server administrator's password.
///
/// With the database registry (`ledgerd` in app mode) the reset goes through
/// `infobase.reset` with the name confirmation, after the server makes a
/// backup. A development server without the registry recreates its single
/// database with `system.reset` and asks for the same name confirmation.
class BaseResetCard extends ConsumerStatefulWidget {
  const BaseResetCard({super.key});

  @override
  ConsumerState<BaseResetCard> createState() => _BaseResetCardState();
}

class _BaseResetCardState extends ConsumerState<BaseResetCard> {
  /// «Скинути базу…»: the dialog asks for the name to be typed, then the reset
  /// runs. The snack is shown before moving to the dashboard (this card is gone
  /// by then), so the action itself returns no text.
  Future<String?> _reset(String name, BaseInfo? base) async {
    final info = await ref.read(systemInfoProvider.future);
    if (!mounted) return null;
    final templates = await ref.read(demoTemplatesProvider.future);
    if (!mounted) return null;
    final choice = await showAppDialog<ResetChoice>(
      context,
      builder: (_) => ResetBaseDialog(
        name: name,
        templates: templates,
        defaultYear: info.todayYear - 1,
        // The months of a full database are filled in the background, which is
        // possible only with the registry (`infobase.demo.extend`).
        offerVolume: base != null,
      ),
    );
    if (choice == null || !mounted) return null;
    String? backup;
    BaseSeeding? seeding;
    if (base != null) {
      // If other people are in the database, offers «Завершити їхні сеанси».
      final api = ref.read(basesApiProvider);
      final done = await runEndingOtherSessions(
        context,
        (force) async => (
          result: await api.reset(
            id: base.id,
            confirm: choice.confirm,
            toTemplate: choice.toTemplate,
            template: choice.template,
            year: choice.year,
            volume: choice.volume,
            force: force,
          ),
        ),
      );
      if (done == null) return null;
      backup = done.result.backup;
      seeding = done.result.seeding;
    } else {
      await ref
          .read(settingsApiProvider)
          .reset(
            seedDemo: choice.toTemplate,
            year: choice.year ?? info.todayYear - 1,
          );
    }
    if (!mounted) return null;
    reloadClientState(ref);
    if (base != null && seeding != null && !seeding.complete) {
      // A demo database with volume: its months are filled in the background
      // (as after «Нова база»), and the shell strip shows the progress and has
      // «Зупинити». The working period is set first, then filling starts
      // (`DemoFillController.run`).
      final fill = ref.read(demoFillProvider.notifier);
      final api = ref.read(basesApiProvider);
      showInfoSnack(context, resetMessage(name, choice, backup));
      await applyWorkingPeriod(ref, seeding.lastMonth);
      unawaited(fill.run(api, id: base.id, name: name, first: seeding));
      if (mounted) context.go(AppRoutes.dashboard);
      return null;
    }
    final template = templates
        .where((t) => t.code == choice.template)
        .firstOrNull;
    if (choice.toTemplate && choice.year != null) {
      await applyWorkingPeriod(ref, template?.workingPeriodFor(choice.year!));
    }
    if (!mounted) return null;
    showInfoSnack(context, resetMessage(name, choice, backup));
    context.go(AppRoutes.dashboard);
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final registry = ref.watch(basesRegistryProvider);
    final info = ref.watch(systemInfoProvider).value;
    final base = ref.watch(currentBaseProvider);
    final name =
        base?.name ??
        info?.baseName ??
        ((info?.dbFileName.isEmpty ?? true) ? 'база' : info!.dbFileName);
    return ActionHost(
      actions: [
        // Destructive, but without `confirm`: the dialog asks for the database
        // name to be typed (ResetBaseDialog).
        AppAction(
          id: 'resetBase',
          label: 'Скинути базу…',
          icon: Icons.restart_alt,
          destructive: true,
          enabled: !registry.isLoading,
          run: () => _reset(name, base),
        ),
      ],
      child: TitledCard(
        title: 'База даних',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Відкрита база: «$name»', key: const Key('reset-base-name')),
            if (info?.dataDirRelativePath != null)
              Text(
                'Файл у теці даних: ${info!.dataDirRelativePath}',
                style: theme.textTheme.bodySmall,
              ),
            const SizedBox(height: DsSpace.md),
            Text(
              'Дані зберігаються між перезапусками програми й комп\'ютера. '
              'Скидання видаляє всі документи, довідники, проводки й '
              'налаштування цієї бази; перед ним створюється резервна копія '
              '(«Адміністрування → Ця база → Резервні копії»).',
              style: theme.textTheme.bodySmall,
            ),
            const SizedBox(height: DsSpace.lg),
            const ActionButtons(),
            const SizedBox(height: DsSpace.lg),
            const _ResetProgress(),
          ],
        ),
      ),
    );
  }
}

/// The bar and the note under the buttons while the reset talks to the
/// server (not while its dialog is open).
class _ResetProgress extends StatelessWidget {
  const _ResetProgress();

  @override
  Widget build(BuildContext context) {
    final host = ActionHost.of(context);
    return ValueListenableBuilder<int>(
      valueListenable: DialogHost.openCount,
      builder: (context, _, _) {
        final busy = host.busy && !host.waitsForDialog;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            BusyBar(busy: busy),
            if (busy) ...[
              const SizedBox(height: DsSpace.xs),
              const Text('Скидання бази… Це може тривати до хвилини.'),
            ],
          ],
        );
      },
    );
  }
}

/// The database name typed in [ResetBaseDialog] (as in `ConfirmByNameDialog`).
const _confirmName = FieldMeta(
  name: 'confirmName',
  label: 'Назва бази',
  kind: FieldKind.string,
);

/// The reset dialog: what the database becomes (empty, or a demo company and
/// year) and the database name typed for confirmation.
///
/// The name is a [FormBuilder] on a [FormModel] inside the dialog (as in
/// `ConfirmByNameDialog`): «Скинути» responds to every typed character, Enter
/// in the field moves on to it, and Ctrl+Enter resets from the field.
class ResetBaseDialog extends StatefulWidget {
  const ResetBaseDialog({
    super.key,
    required this.name,
    required this.templates,
    required this.defaultYear,
    this.offerVolume = false,
  });

  final String name;
  final List<DemoTemplate> templates;
  final int defaultYear;

  /// Whether to offer «Обсяг даних» for a template that offers a database with
  /// volume. This needs the database registry and a session in the database,
  /// since its months are filled in the background after the reset.
  final bool offerVolume;

  @override
  State<ResetBaseDialog> createState() => _ResetBaseDialogState();
}

class _ResetBaseDialogState extends State<ResetBaseDialog> {
  final _model = FormModel(fields: const [_confirmName]);
  final _form = GlobalKey<FormBuilderState>();
  bool _toTemplate = false;
  String? _template;
  int? _year;

  /// «Короткий приклад» by default: a reset seeds the months of a full database
  /// live, without the prebuilt database that makes «Нова база» quick.
  DemoVolume _volume = DemoVolume.off;

  DemoTemplate? get _chosen =>
      widget.templates.where((t) => t.code == _template).firstOrNull;

  /// The volume passed to the reset: `FULL` only where it is offered.
  DemoVolume get _effectiveVolume => widget.offerVolume
      ? DemoTemplatePicker.effectiveVolume(_chosen, _volume)
      : DemoVolume.off;

  @override
  void initState() {
    super.initState();
    final first = widget.templates.where((t) => t.available).firstOrNull;
    _template = first?.code;
    // Picks the template's default year (the last finished one) first, then the
    // year the caller suggests, then the last one offered.
    _year = first == null || first.years.isEmpty
        ? null
        : (first.defaultYear != null && first.years.contains(first.defaultYear)
              ? first.defaultYear
              : (first.years.contains(widget.defaultYear)
                    ? widget.defaultYear
                    : first.years.last));
  }

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  String get _typed => _model.values[_confirmName.name]?.toString() ?? '';

  bool get _valid =>
      confirmMatchesName(_typed, widget.name) &&
      (!_toTemplate ||
          (_template != null &&
              (_year != null || _effectiveVolume == DemoVolume.full)));

  void _submit() {
    if (!_valid) return;
    final full = _toTemplate && _effectiveVolume == DemoVolume.full;
    Navigator.of(context).pop(
      ResetChoice(
        confirm: _typed,
        toTemplate: _toTemplate,
        template: _toTemplate ? _template : null,
        year: _toTemplate && !full ? _year : null,
        volume: full ? DemoVolume.full : null,
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _model,
    // Focus goes through the body first (the mode, template and name), then
    // «Скинути», so Enter in the name moves to the button.
    builder: (context, _) => FocusTraversalGroup(
      policy: OrderedTraversalPolicy(),
      child: AppDialog(
        key: const Key('reset-base-dialog'),
        title: 'Скинути базу «${widget.name}»?',
        icon: Icons.warning_amber_rounded,
        iconTone: StatusTone.error,
        primary: DialogPrimary.dangerous(
          order: 2,
          typedConfirmation: true,
          key: const Key('confirm-action'),
          onPressed: _valid ? _submit : null,
          label: const Text('Скинути'),
        ),
        child: FocusTraversalOrder(
          order: const NumericFocusOrder(1),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'Усі документи, довідники, проводки й налаштування цієї бази '
                'буде видалено.',
              ),
              const SizedBox(height: DsSpace.xs),
              const Text(
                'Перед скиданням буде створено резервну копію (Адміністрування '
                '→ Ця база → Резервні копії).',
              ),
              const SizedBox(height: DsSpace.lg),
              const Text('Після скидання база стане:'),
              RadioGroup<bool>(
                groupValue: _toTemplate,
                onChanged: (v) => setState(() => _toTemplate = v ?? false),
                child: const Column(
                  children: [
                    RadioListTile<bool>(
                      key: Key('reset-mode-empty'),
                      value: false,
                      contentPadding: EdgeInsets.zero,
                      title: Text('порожньою (лише план рахунків і довідники)'),
                    ),
                    RadioListTile<bool>(
                      key: Key('reset-mode-template'),
                      value: true,
                      contentPadding: EdgeInsets.zero,
                      title: Text('демо-підприємством'),
                    ),
                  ],
                ),
              ),
              if (_toTemplate)
                DemoTemplatePicker(
                  templates: widget.templates,
                  template: _template,
                  year: _year,
                  volume: widget.offerVolume ? _volume : null,
                  onVolumeChanged: (v) => setState(() => _volume = v),
                  // The reset seeds live, so no prebuilt database is copied.
                  useImage: false,
                  onChanged: (t, y) => setState(() {
                    _template = t;
                    _year = y;
                  }),
                ),
              const SizedBox(height: DsSpace.lg),
              // After the name field in Tab order: «Копіювати» puts the name
              // into the clipboard and returns focus to the field.
              FocusTraversalOrder(
                order: const NumericFocusOrder(1.5),
                child: confirmBaseNamePhrase(
                  widget.name,
                  onCopied: () =>
                      _form.currentState?.focusField(_confirmName.name),
                ),
              ),
              const SizedBox(height: DsSpace.md),
              FormBuilder(
                key: _form,
                fields: const [_confirmName],
                values: _model.values,
                autofocus: _confirmName.name,
                onChanged: _model.set,
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
