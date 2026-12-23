import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../../core/format/formatters.dart';
import '../../../../../core/models/models.dart';
import '../../../../../core/reload_on_changes.dart';
import '../../../../../core/ui/actions/app_action.dart';
import '../../../../../core/ui/actions/app_commands.dart';
import '../../../../../core/ui/app_dialog/app_dialog.dart';
import '../../../../../core/ui/page_frame/page_frame.dart';
import '../../../../../core/ui/async_view/async_view.dart';
import '../../../../../core/ui/dense_table/dense_table.dart';
import '../../../../../core/ui/ds/ds.dart';
import '../../../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../../../core/ui/list_builder/list_builder.dart';
import '../../../../../core/ui/outcome_tone.dart';
import '../../../../../core/ui/overflow_text/overflow_text.dart';
import '../../../../../core/ui_prefs.dart';
import '../../../../history/history_api.dart';
import '../../../../../shell/routes.dart';
import '../../../settings_api.dart';
import '../norm_closed_months_dialog/norm_closed_months_dialog.dart';
import '../norm_compare_dialog/norm_compare_dialog.dart';
import '../norm_version_dialog/norm_version_dialog.dart';
import '../../../../../core/ui/error_view/error_view.dart';

/// The change history of a norm's versions (`audit.entry.list` of the `NORM`
/// entity): who, when and what.
final normJournalProvider = FutureProvider.autoDispose
    .family<List<AuditEntry>, String>((ref, code) async {
      reloadOnChanges(ref, (c) => c.kind == AuditEntity.norms);
      final page = await ref
          .watch(historyApiProvider)
          .auditEntityHistory(AuditEntity.norm.wire, code);
      return page.entries ?? const [];
    });

/// The card of a legal norm: a shell page at `/settings/norms/<code>?date=`
/// ([AppRoutes.norm]), with the side menu and «←» back to the list it was
/// opened from (a screen that shows data is a page, not a dialog over the whole
/// window). It shows what the norm is and which calculations read it; for «На
/// дату», the «звідки значення» line of that date and, in bold, the version in
/// force on it; the history of the versions of both layers with their state on
/// that date, the intervals of a version that a temporary one interrupts, the
/// layer and the basis; for a list, the rows of the redaction in force and
/// «Порівняти з попередньою»; on the «Журнал» tab, the changes. «Нова версія»
/// and the comparison remain dialogs: a short input and a side look.
///
/// History keys: Ins for «Нова версія», F2 / Enter for a new version from the
/// selected one, Del for «Вилучити свою» (accountant's versions only); Esc and
/// Alt+← go back to the list. The server says what the caller may do
/// (`availableActions`): an action that does not apply to the row is absent,
/// and one the caller has no right to is disabled with the reason.
///
/// The norm itself comes from `norms.list` of [date] (the list that opened the
/// page already has it). For a [code] the server does not know, the page says
/// there is no such norm.
class NormCardPage extends ConsumerStatefulWidget {
  const NormCardPage({super.key, required this.code, this.date});

  /// The code of the norm (`min_wage`).
  final String code;

  /// The «На дату» date the card opens on: the list's date, or a document's
  /// date from an explanation card; `null` means the business date.
  final String? date;

  @override
  ConsumerState<NormCardPage> createState() => _NormCardPageState();
}

class _NormCardPageState extends ConsumerState<NormCardPage> {
  /// The `norms.list` date the norm is read from: the address date, fixed for
  /// the page (the list under it has the same).
  late final String _listDate = widget.date ?? ref.read(settingsTodayProvider);

  late String _date = _listDate;

  /// The history handles the card keys (Ins, F2, Del), so it takes focus when
  /// it first appears.
  final _history = FocusNode(debugLabel: 'norm-history');
  bool _focused = false;

  /// The norm of the page once `norms.list` came (for the actions).
  NormInfo? _info;

  @override
  void dispose() {
    _history.dispose();
    super.dispose();
  }

  NormInfo get _norm => _info!;

  ({String code, String asOf}) get _versionsKey =>
      (code: widget.code, asOf: _date);

  void _reload() {
    ref
      ..invalidate(normVersionsProvider)
      ..invalidate(normOnDateProvider)
      ..invalidate(normsProvider)
      ..invalidate(normJournalProvider);
  }

  String _what(NormVersion v) =>
      '«${_norm.label}» з ${Fmt.date(v.validFrom)}: ${v.display}';

  static String _reclose(NormWriteResult? r) =>
      r != null && r.closedMonths.any((o) => o.periods.isNotEmpty)
      ? ' Закриті місяці потребують перезакриття.'
      : '';

  Future<String?> _newVersion(NormVersion? base) async {
    final history =
        ref.read(normVersionsProvider(_versionsKey)).value ??
        const <NormVersion>[];
    final api = ref.read(settingsApiProvider);
    final saved = await showAppDialog<NormVersion>(
      context,
      builder: (_) => NormVersionDialog(
        norm: _norm,
        history: history,
        base: base,
        write: (v, {required trial, required confirm}) =>
            api.setNormVersion(v, trial: trial, confirm: confirm),
      ),
    );
    if (saved == null || !mounted) return null;
    _reload();
    return 'Версію «${_norm.label}» з ${Fmt.date(saved.validFrom)} '
        'збережено';
  }

  Future<String?> _withdraw(NormVersion v) async {
    final api = ref.read(settingsApiProvider);
    final done = await writeNormChange(
      context,
      title: 'Вилучити свою версію?',
      what:
          '${_what(v)}. Версія лишиться в історії з позначкою «Вилучена», '
          'розрахунки її не братимуть.',
      confirmLabel: 'Вилучити',
      ask: true,
      destructive: true,
      call: ({required trial, required confirm}) =>
          api.withdrawNormVersion(v, trial: trial, confirm: confirm),
    );
    if (done == null || !mounted) return null;
    _reload();
    return 'Вашу версію з ${Fmt.date(v.validFrom)} вилучено.'
        '${_reclose(done)}';
  }

  Future<String?> _acceptBuiltin(NormVersion v) async {
    final api = ref.read(settingsApiProvider);
    final done = await writeNormChange(
      context,
      title: 'Прийняти вбудовану версію?',
      what:
          'З ${Fmt.date(v.validFrom)} діятиме вбудована версія «${_norm.label}» '
          '(${v.display}); ваша версія цієї дати лишиться в історії з '
          'позначкою «Вилучена».',
      confirmLabel: 'Прийняти вбудовану',
      ask: true,
      call: ({required trial, required confirm}) =>
          api.acceptBuiltinNorm(v, trial: trial, confirm: confirm),
    );
    if (done == null || !mounted) return null;
    _reload();
    return 'Прийнято вбудовану версію з ${Fmt.date(v.validFrom)}.'
        '${_reclose(done)}';
  }

  Future<String?> _compare(NormVersion v) async {
    await showAppDialog<void>(
      context,
      builder: (_) => NormCompareDialog(version: v),
    );
    return null;
  }

  List<AppAction> _actions(NormVersion? selected) {
    final withdraw = selected?.actions['withdraw'];
    final accept = selected?.actions['acceptBuiltin'];
    return [
      AppAction(
        id: 'create',
        label: 'Нова версія',
        icon: Icons.add,
        shortcut: AppCommands.create,
        primary: true,
        enabled: _norm.canSet,
        disabledReason: _norm.setRefusal,
        run: () => _newVersion(null),
      ),
      AppAction(
        id: 'open',
        label: 'Нова версія на основі обраної',
        shortcut: AppCommands.open,
        enabled: selected != null && _norm.canSet,
        disabledReason: selected == null ? null : _norm.setRefusal,
        run: () => _newVersion(selected),
      ),
      if (withdraw != null)
        AppAction(
          id: 'withdraw',
          label: 'Вилучити свою',
          icon: Icons.delete_outline,
          shortcut: AppCommands.markDeletion,
          destructive: true,
          enabled: withdraw.enabled,
          disabledReason: withdraw.reason,
          run: () => _withdraw(selected!),
        ),
      if (accept != null)
        AppAction(
          id: 'acceptBuiltin',
          label: 'Прийняти вбудовану',
          icon: Icons.restore,
          enabled: accept.enabled,
          disabledReason: accept.reason,
          run: () => _acceptBuiltin(selected!),
        ),
      if (_norm.isList && selected != null && !selected.withdrawn)
        AppAction(
          id: 'compare',
          label: 'Порівняти з попередньою',
          icon: Icons.compare_arrows,
          run: () => _compare(selected),
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final norms = ref.watch(normsProvider(_listDate));
    final found = norms.value?.where((n) => n.code == widget.code).firstOrNull;
    _info = found ?? _info;
    final norm = _info;
    if (norm == null) {
      return PageFrame(
        key: const Key('norm-card'),
        title: 'Норма законодавства',
        child: AsyncView<List<NormInfo>>(
          value: norms,
          onRetry: () => ref.invalidate(normsProvider(_listDate)),
          data: (_) => const EmptyState(
            key: Key('norm-card-missing'),
            message: 'Такої норми в програмі немає',
            icon: Icons.search_off,
          ),
        ),
      );
    }
    return _cardOf(norm);
  }

  Widget _cardOf(NormInfo norm) {
    final theme = Theme.of(context);
    final onDate = ref.watch(
      normOnDateProvider((code: norm.code, date: _date)),
    );
    final versions = ref.watch(normVersionsProvider(_versionsKey));
    if (versions.hasValue && !_focused) {
      _focused = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _history.requestFocus();
      });
    }
    // The service code only in the developer view.
    final showCodes = ref.watch(
      interfacePrefsProvider.select((p) => p.showTechCodes),
    );
    final facts = [
      if (showCodes) 'Код: ${norm.code}',
      if (norm.groupLabel.isNotEmpty) 'Ділянка: ${norm.groupLabel}',
      if (norm.unitLabel case final unit?) 'Одиниця: $unit',
      if (norm.readBy.isNotEmpty)
        'Читають розрахунки: ${norm.readBy.map((r) => r.label).join(', ')}',
    ];
    return PageFrame(
      key: const Key('norm-card'),
      title: norm.label,
      // What the norm is: it tells, it is not a text to copy.
      subtitle: facts.isEmpty ? null : facts.join(' · '),
      copySubtitle: false,
      toolbar: Wrap(
        spacing: DsSpace.lg,
        runSpacing: DsSpace.sm,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          SizedBox(
            width: DsForm.track,
            child: FieldEditor(
              meta: const FieldMeta(
                name: 'asOf',
                label: 'На дату',
                kind: FieldKind.date,
                required: true,
              ),
              value: _date,
              onChanged: (value, _, {required commit}) {
                if (commit && value is String && value.isNotEmpty) {
                  setState(() => _date = value);
                }
              },
            ),
          ),
          switch (onDate) {
            AsyncData(:final value) => Text(
              value.label,
              key: const Key('norm-card-source'),
              style: theme.textTheme.bodyLarge?.copyWith(
                fontWeight: DsFontWeight.strong,
              ),
            ),
            AsyncError(:final error) => Text(
              describeError(error),
              key: const Key('norm-card-source'),
            ),
            _ => const SizedBox.shrink(),
          },
        ],
      ),
      child: AppTabController(
        length: 2,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            AppTabBar(
              tabs: [
                AppTab(
                  'Історія версій',
                  key: const Key('norm-card-tab-history'),
                ),
                AppTab('Журнал', key: const Key('norm-card-tab-journal')),
              ],
            ),
            Expanded(
              child: AppTabView(
                children: [
                  _historyOf(versions),
                  _NormJournal(code: norm.code),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _historyOf(AsyncValue<List<NormVersion>> versions) {
    final scheme = Theme.of(context).colorScheme;
    final list = ListBuilder<NormVersion>(
      id: 'settings.norm-history',
      value: versions,
      onRetry: () => ref.invalidate(normVersionsProvider(_versionsKey)),
      rowKey: (v) => (v.validFrom, v.origin, v.status),
      focusNode: _history,
      actions: _actions,
      emptyText: 'Версій ще немає',
      rowTextStyle: (context, v) => v.inForce
          ? const TextStyle(fontWeight: DsFontWeight.strong)
          : v.withdrawn || v.status == BasisKind.proposed
          ? TextStyle(
              color: scheme.onSurfaceVariant,
              fontStyle: FontStyle.italic,
            )
          : null,
      columns: [
        GridColumn(
          id: 'validFrom',
          role: ColumnRole.code,
          label: 'Діє з',
          value: (v) => Fmt.date(v.validFrom),
          sortValue: (v) => v.validFrom,
        ),
        GridColumn(
          id: 'validToLabel',
          label: 'Діє по',
          value: (v) => v.validToLabel,
          tooltip: (v) => v.intervals.length > 1
              ? 'Діє ${v.intervals.map((i) => i.label).join(', ')}: між ними — '
                    'інша версія'
              : v.validToLabel,
        ),
        GridColumn(
          id: 'display',
          role: !_norm.isList && _norm.choices.isEmpty
              ? ColumnRole.amount
              : ColumnRole.code,
          label: 'Значення',
          value: (v) => v.display,
        ),
        GridColumn(
          id: 'origin',
          role: ColumnRole.code,
          label: 'Шар',
          value: (v) => v.origin.label,
        ),
        GridColumn(
          id: 'effect',
          label: 'Стан',
          value: (v) => v.effect?.label ?? '',
          sortValue: (v) =>
              '${v.effectCode?.index ?? NormEffect.values.length}'
              '${v.validFrom}',
          builder: (context, v) => _StateCell(state: v.effect),
        ),
        GridColumn(
          id: 'status',
          role: ColumnRole.code,
          label: 'Підстава',
          value: (v) => v.basis?.label ?? v.status.label,
          builder: (context, v) => _StateCell(state: v.basis),
        ),
        GridColumn(id: 'act', label: 'Акт', value: (v) => v.act, flex: 3),
        GridColumn(
          id: 'legalRef',
          label: 'Стаття',
          value: (v) => v.legalRef,
          flex: 3,
        ),
        GridColumn(
          id: 'redaction',
          role: ColumnRole.code,
          label: 'Редакція',
          value: (v) => Fmt.date(v.redaction),
        ),
      ],
    );
    if (!_norm.isList) return list;
    final inForce = versions.value?.where((v) => v.inForce).firstOrNull;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(flex: 3, child: list),
        const Divider(height: 1),
        Padding(
          padding: const EdgeInsets.fromLTRB(
            DsSpace.xl,
            DsSpace.md,
            DsSpace.xl,
            DsSpace.sm,
          ),
          child: SectionTitle.minor(
            inForce == null
                ? 'На ${Fmt.date(_date)} перелік не діє'
                : 'Рядки редакції з ${Fmt.date(inForce.validFrom)}, що діє на '
                      '${Fmt.date(_date)}',
            key: const Key('norm-card-rows-title'),
          ),
        ),
        Expanded(
          flex: 2,
          child: DenseTable<Map<String, Object?>>(
            semanticsId: 'norms.rows.${_norm.code}',
            key: const Key('norm-card-rows'),
            rows: inForce == null ? const [] : normRows(inForce.value),
            emptyText: 'Рядків немає',
            columns: [
              for (final c in _norm.columns)
                GridColumn(
                  id: c.name,
                  role: !c.isText && !c.isFlag
                      ? ColumnRole.amount
                      : ColumnRole.text,
                  label: c.label,
                  value: (r) => c.cell(r[c.name]),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

/// The card's «Журнал»: changes to the norm's versions.
class _NormJournal extends ConsumerWidget {
  const _NormJournal({required this.code});

  final String code;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final entries = ref.watch(normJournalProvider(code));
    return AsyncView<List<AuditEntry>>(
      value: entries,
      onRetry: () => ref.invalidate(normJournalProvider(code)),
      data: (list) => DenseTable<AuditEntry>(
        semanticsId: 'norms.journal',
        key: const Key('norm-card-journal'),
        rows: list,
        emptyText: 'Змін версій ще не було',
        columns: [
          GridColumn(
            id: 'at',
            role: ColumnRole.code,
            label: 'Коли',
            value: (e) => Fmt.dateTime(e.at),
          ),
          GridColumn(
            id: 'user',
            label: 'Хто',
            value: (e) => e.user?.display ?? '',
            flex: 2,
          ),
          GridColumn(
            id: 'actionLabel',
            label: 'Дія',
            value: (e) => e.actionLabel,
            flex: 2,
          ),
          GridColumn(
            id: 'details',
            role: ColumnRole.code,
            label: 'Версія з',
            value: (e) => Fmt.date(e.details?['validFrom']?.toString()),
          ),
          GridColumn(
            id: 'value',
            label: 'Значення',
            value: (e) => _change(e),
            flex: 3,
          ),
        ],
      ),
    );
  }

  /// «8647.00 → 9000.00» of a write, the value of a withdrawal.
  static String _change(AuditEntry e) {
    final d = e.details;
    if (d == null) return '';
    final before = d['before'];
    final after = d['after'] ?? d['value'];
    if (before == null) return after?.toString() ?? '';
    return '$before → ${after ?? ''}';
  }
}

/// A server state (`effect`, `basis`) in a cell: a neutral one is plain text,
/// any other a badge in the tone of its outcome; the server's hint shows on
/// hover.
class _StateCell extends StatelessWidget {
  const _StateCell({required this.state});

  final BusinessState? state;

  @override
  Widget build(BuildContext context) {
    final s = state;
    if (s == null) return const SizedBox.shrink();
    if (s.outcome == ValueOutcome.neutral) {
      return OverflowText(s.label, tooltip: s.hint);
    }
    final tone = toneOfOutcome(s.outcome);
    return StatusBadge(
      tone: tone,
      icon: noticeIconOf(tone),
      label: s.label,
      tooltip: s.hint,
      emphasis: s.outcome == ValueOutcome.done,
    );
  }
}
