import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../sections/sections_provider.dart';
import '../diia_city_api.dart';
import '../diia_city_status_dialog/diia_city_status_dialog.dart';

/// The record in force on [today] among [history] (oldest first).
DiiaCityStatus? statusOn(List<DiiaCityStatus> history, String today) {
  DiiaCityStatus? out;
  for (final r in history) {
    if ((r.validFrom ?? '').compareTo(today) <= 0) out = r;
  }
  return out;
}

/// The status in one line: «Резидент з 14.03.2025 — особливі умови (ПнВК)».
String statusLine(DiiaCityStatus? s, String today) {
  if (s == null || s.validFrom == null) return 'Не резидент Дія Сіті';
  if (!s.resident) return 'Не резидент з ${Fmt.date(s.validFrom!)}';
  final date = s.statusDate ?? s.validFrom!;
  final regime = s.special
      ? 'особливі умови (податок на виведений капітал)'
      : 'загальні умови оподаткування прибутку';
  if (date.compareTo(today) > 0) {
    return 'Резидент з ${Fmt.date(date)} (ще не набуто) — $regime';
  }
  return 'Резидент з ${Fmt.date(date)} — $regime';
}

/// «Дія Сіті» in an organization's card: the status in force, the history of
/// `diia_city_status` records with their dates, and a new record (набуття
/// статусу, зміна режиму, втрата статусу). Ins — новий запис, Enter / F2 —
/// змінити запис (те саме «Діє з»), F9 — новий запис на основі поточного.
class DiiaCityStatusPanel extends ConsumerStatefulWidget {
  const DiiaCityStatusPanel({super.key, required this.org});

  final String org;

  @override
  ConsumerState<DiiaCityStatusPanel> createState() =>
      _DiiaCityStatusPanelState();
}

class _DiiaCityStatusPanelState extends ConsumerState<DiiaCityStatusPanel> {
  final _host = GlobalKey<ActionHostState>();

  /// The selected record of the history (the last one until the selection
  /// moves).
  int? _selected;

  /// The records currently shown in the table.
  List<DiiaCityStatus> _rows = const [];

  String get _today =>
      ref.read(systemInfoProvider).value?.today ??
      DateTime.now().toIso8601String().substring(0, 10);

  /// The record under the cursor of [list].
  DiiaCityStatus? _selectedIn(List<DiiaCityStatus> list) => list.isEmpty
      ? null
      : list[(_selected ?? list.length - 1).clamp(0, list.length - 1)];

  /// Ins adds a record, Enter / F2 changes the selected one, F9 creates a new
  /// record from it. Only «Новий запис» is a button.
  ///
  /// All of them write the status (`org.diiaCityStatus.set`), so without the
  /// right they are disabled with the server's reason.
  List<AppAction> _actions(List<DiiaCityStatus> list) {
    final record = _selectedIn(list);
    final write = methodPermit(ref, diiaCityStatusSetMethod);
    const noRecord = 'Записів немає';
    return [
      AppAction(
        id: 'create',
        label: 'Новий запис',
        icon: Icons.add,
        shortcut: AppCommands.create,
        enabled: write.isAllowed,
        disabledReason: write.reason,
        run: _edit,
      ),
      AppAction(
        id: 'open',
        label: 'Змінити запис',
        shortcut: AppCommands.open,
        enabled: write.isAllowed && record != null,
        disabledReason: write.reason ?? noRecord,
        // Takes the record under the cursor at the moment of the key press,
        // because a key pressed right after the cursor moves arrives before the
        // rebuild.
        run: () => _edit(record: _selectedIn(_rows)),
      ),
      AppAction(
        id: 'copy',
        label: 'Новий запис на основі поточного',
        shortcut: AppCommands.copy,
        enabled: write.isAllowed && record != null,
        disabledReason: write.reason ?? noRecord,
        run: () => _edit(record: _selectedIn(_rows), copy: true),
      ),
    ];
  }

  Future<String?> _edit({DiiaCityStatus? record, bool copy = false}) async {
    final history =
        ref.read(diiaCityHistoryProvider(widget.org)).value ?? const [];
    final today = _today;
    DiiaCityStatus? current = statusOn(history, today) ?? history.lastOrNull;
    if (record != null && !copy) {
      // The record before the edited one decides how it reads.
      final i = history.indexOf(record);
      current = i > 0 ? history[i - 1] : null;
    } else if (record != null && copy) {
      current = record;
    }
    final saved = await showDiiaCityStatusDialog(
      context,
      org: widget.org,
      current: current,
      record: copy ? null : record,
      today: today,
    );
    if (!saved || !mounted) return null;
    ref
      ..invalidate(diiaCityHistoryProvider(widget.org))
      // The Дія Сіті items of the menu follow the status.
      ..invalidate(sectionsProvider);
    showSnack(
      context,
      'Запис статусу резидента Дія Сіті збережено',
      tone: StatusTone.success,
    );
    return null;
  }

  /// Text for an empty history: what creates the first record, Ins on a
  /// keyboard and the «Новий запис» button for a finger (a finger has no Ins).
  static String _emptyText(BuildContext context) {
    const none = 'Записів немає: організація не є резидентом Дія Сіті.';
    return AppCommands.byInput(
      context,
      keys: '$none ${AppCommands.createKey} — запис про набуття статусу.',
      touch: '$none Кнопка «Новий запис» — запис про набуття статусу.',
    );
  }

  @override
  Widget build(BuildContext context) {
    final history = ref.watch(diiaCityHistoryProvider(widget.org));
    final model = ref.watch(diiaCityStatusFieldsProvider).value ?? const [];
    final today = ref.watch(systemInfoProvider).value?.today ?? _today;
    final rows = _rows = history.value ?? const <DiiaCityStatus>[];
    final current = statusOn(rows, today);
    return ActionHost(
      key: _host,
      actions: _actions(rows),
      child: Column(
        key: const Key('diia-status-panel'),
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(
              DsSpace.lg,
              DsSpace.sm,
              DsSpace.lg,
              DsSpace.xs,
            ),
            child: Row(
              children: [
                Text('Дія Сіті', style: SectionTitle.styleOf(context)),
                const SizedBox(width: DsSpace.md),
                Flexible(
                  child: StatusBadge(
                    key: const Key('diia-status-current'),
                    tone: current != null && current.resident
                        ? StatusTone.success
                        : StatusTone.neutral,
                    icon: current != null && current.resident
                        ? Icons.verified_outlined
                        : Icons.remove_circle_outline,
                    label: statusLine(current, today),
                  ),
                ),
                const Spacer(),
                const ActionButtons(only: ['create']),
                // «⋮»: «Змінити запис» (F2) and «Новий запис на основі
                // поточного» (F9) for a finger
                const ActionMoreButton(),
              ],
            ),
          ),
          Expanded(
            child: AsyncView<List<DiiaCityStatus>>(
              value: history,
              onRetry: () =>
                  ref.invalidate(diiaCityHistoryProvider(widget.org)),
              data: (list) => DenseTable<DiiaCityStatus>(
                key: const Key('diia-status-history'),
                rows: list,
                sortPrefsId: 'organizationCard.diiaCity',
                rowKey: (r) => r.validFrom,
                initialSelected: list.isEmpty ? 0 : list.length - 1,
                emptyText: _emptyText(context),
                onSelectionChanged: (i, _) => setState(() => _selected = i),
                onActivate: (i, _) {
                  setState(() => _selected = i);
                  unawaited(_host.currentState?.run('open'));
                },
                columns: [
                  GridColumn(
                    id: 'validFrom',
                    role: ColumnRole.code,
                    label: 'Діє з',
                    value: (r) => Fmt.date(r.validFrom ?? ''),
                    sortValue: (r) => r.validFrom ?? '',
                  ),
                  GridColumn(
                    id: 'event',
                    label: 'Подія',
                    value: (r) {
                      final i = list.indexOf(r);
                      return DiiaCityEvent.of(
                        r,
                        i > 0 ? list[i - 1] : null,
                      ).label;
                    },
                  ),
                  // The date of the entry in the register belongs to acquiring
                  // the status: a change of regime keeps it, and showing it
                  // there would read as the date of the change («Зміна режиму»
                  // from 01.01.2025 with «Внесено до реєстру 01.03.2024»).
                  GridColumn(
                    id: 'registered',
                    role: ColumnRole.code,
                    label: 'Внесено до реєстру',
                    value: (r) {
                      final i = list.indexOf(r);
                      final event = DiiaCityEvent.of(
                        r,
                        i > 0 ? list[i - 1] : null,
                      );
                      return event == DiiaCityEvent.acquire
                          ? Fmt.date(r.statusDate ?? '')
                          : '';
                    },
                    tooltip: (r) => r.resident && r.statusDate != null
                        ? 'Статус резидента набуто ${Fmt.date(r.statusDate!)} '
                              '(дата внесення до реєстру)'
                        : '',
                    sortValue: (r) => r.statusDate ?? '',
                  ),
                  GridColumn(
                    id: 'profitRegime',
                    label: 'Режим податку на прибуток',
                    value: (r) => r.resident
                        ? enumLabelOf(model, 'profitRegime', r.profitRegime)
                        : '',
                    tooltip: (r) =>
                        enumLabelOf(model, 'profitRegime', r.profitRegime),
                    flex: 3,
                  ),
                  GridColumn(
                    id: 'qualifiedIncomeOk',
                    label: 'Кваліфіковані доходи',
                    value: (r) => !r.resident
                        ? ''
                        : r.qualifiedIncomeOk
                        ? 'дотримано'
                        : 'не дотримано',
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}
