import '../../core/ui/tab_order.dart';

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../core/ui/actions/action_host/action_host.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui_prefs.dart';
import 'history_models.dart';

/// The version table of a document or a catalog item, with its actions:
/// «Відкрити» (Enter, F2), «Порівняти з поточною», «Порівняти дві…», «Відновити
/// цю версію…», «Усі зміни в журналі». Re-postings without changes are hidden
/// by default ([hidePrefKey]).
class VersionHistoryTable extends ConsumerStatefulWidget {
  const VersionHistoryTable({
    super.key,
    required this.versions,
    required this.currentVersion,
    required this.onOpen,
    required this.onCompare,
    this.onRestore,
    this.restoreBlocked,
    this.onJournal,
    this.hidePrefKey,
    this.tableLabel,
    this.focusNode,
    this.showStatus = false,
  });

  final List<HistoryVersion> versions;

  /// The current version of the object (restoring it makes no sense).
  final int currentVersion;
  final void Function(HistoryVersion v) onOpen;

  /// Compares version [from] with [to] (`null` means the current one).
  final void Function(HistoryVersion from, int? to) onCompare;

  /// `null` hides «Відновити»; [restoreBlocked] tells why it is disabled.
  final void Function(HistoryVersion v)? onRestore;

  /// Why a version cannot be restored now («Спершу запишіть…»); `null` if it
  /// can.
  final String? Function(HistoryVersion v)? restoreBlocked;
  final VoidCallback? onJournal;

  /// `ui.prefs` key of «Приховати перепроведення без змін».
  final String? hidePrefKey;

  /// Label of a table by its code for the «Зміни» column.
  final String Function(String table)? tableLabel;
  final FocusNode? focusNode;

  /// Shows the column «Стан» (documents).
  final bool showStatus;

  @override
  ConsumerState<VersionHistoryTable> createState() =>
      _VersionHistoryTableState();
}

class _VersionHistoryTableState extends ConsumerState<VersionHistoryTable> {
  final _table = GlobalKey<DenseTableState<HistoryVersion>>();
  bool? _hide;

  bool get _hideUnchanged {
    final local = _hide;
    if (local != null) return local;
    final key = widget.hidePrefKey;
    if (key == null) return true;
    final stored = ref.read(layoutPrefsProvider.notifier).get(key);
    return stored is bool ? stored : true;
  }

  void _setHide(bool v) {
    setState(() => _hide = v);
    final key = widget.hidePrefKey;
    if (key != null) ref.read(layoutPrefsProvider.notifier).set(key, v);
  }

  List<HistoryVersion> get _rows {
    final all = [...widget.versions]
      ..sort((a, b) => b.version.compareTo(a.version));
    if (!_hideUnchanged) return all;
    return [
      for (final v in all)
        if (v.contentChanged || v.version == widget.currentVersion) v,
    ];
  }

  HistoryVersion? get _selected => _table.currentState?.selectedRow;

  Future<void> _compareTwo() async {
    final v = _selected;
    if (v == null) return;
    final others = [
      for (final o in widget.versions)
        if (o.version != v.version) o,
    ];
    if (others.isEmpty) return;
    final other = await showAppDialog<int>(
      context,
      builder: (_) => _PickVersionDialog(base: v, versions: others),
    );
    if (other == null) return;
    final (from, to) = other < v.version
        ? (other, v.version)
        : (v.version, other);
    final fromV = widget.versions.firstWhere((x) => x.version == from);
    widget.onCompare(fromV, to);
  }

  List<AppAction> _actions(HistoryVersion? v) {
    final blocked = v == null
        ? 'Немає версій'
        : v.version == widget.currentVersion
        ? 'Це поточна версія'
        : widget.restoreBlocked?.call(v);
    return [
      AppAction(
        id: 'open',
        label: 'Відкрити',
        shortcut: AppCommands.open,
        enabled: v != null,
        disabledReason: 'Немає версій',
        run: () async {
          widget.onOpen(v!);
          return null;
        },
      ),
      AppAction(
        id: 'compareCurrent',
        label: 'Порівняти з поточною',
        enabled: v != null && v.version != widget.currentVersion,
        disabledReason: v == null ? 'Немає версій' : 'Це поточна версія',
        run: () async {
          widget.onCompare(v!, null);
          return null;
        },
      ),
      AppAction(
        id: 'compareTwo',
        label: 'Порівняти дві…',
        enabled: v != null && widget.versions.length >= 2,
        disabledReason: 'Для порівняння потрібні дві версії',
        run: () async {
          await _compareTwo();
          return null;
        },
      ),
      if (widget.onRestore case final restore?)
        AppAction(
          id: 'restore',
          label: 'Відновити цю версію…',
          enabled: blocked == null,
          disabledReason: blocked,
          hint: 'Створити нову версію з цим вмістом',
          run: () async {
            restore(v!);
            return null;
          },
        ),
      if (widget.onJournal case final journal?)
        AppAction(
          id: 'journal',
          label: 'Усі зміни в журналі',
          run: () async {
            journal();
            return null;
          },
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final rows = _rows;
    final v = _selected ?? rows.firstOrNull;
    final outline = Theme.of(context).colorScheme.outline;
    return ActionHost(
      actions: _actions(v),
      child: TabOrder.fieldsFirst(
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: DsSpace.md,
                vertical: DsSpace.xs,
              ),
              child: Wrap(
                spacing: DsSpace.md,
                runSpacing: DsSpace.xs,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  const ActionButtons(),
                  if (widget.hidePrefKey != null)
                    SizedBox(
                      width: 320,
                      child: DsCheckboxField(
                        key: const Key('versions-hide-unchanged'),
                        label: 'Приховати перепроведення без змін',
                        value: _hideUnchanged,
                        onChanged: _setHide,
                      ),
                    ),
                ],
              ),
            ),
            Expanded(
              child: DenseTable<HistoryVersion>(
                semanticsId: 'versions',
                key: _table,
                rows: rows,
                focusNode: widget.focusNode,
                rowKey: (v) => v.version,
                emptyText: 'Історія порожня',
                onActivate: (_, v) => widget.onOpen(v),
                onSelectionChanged: (_, _) => setState(() {}),
                rowTextStyle: (_, v) =>
                    v.contentChanged ? null : TextStyle(color: outline),
                columns: [
                  GridColumn(
                    id: 'version',
                    role: ColumnRole.amount,
                    label: 'Версія',
                    value: (v) => '${v.version}',
                    sortValue: (v) => v.version,
                  ),
                  GridColumn(
                    id: 'label',
                    label: 'Дія',
                    flex: 3,
                    value: (v) => v.label,
                  ),
                  if (widget.showStatus)
                    GridColumn(
                      id: 'statusLabel',
                      label: 'Стан',
                      flex: 2,
                      value: (v) => v.statusLabel ?? '',
                    ),
                  GridColumn(
                    id: 'userName',
                    label: 'Користувач',
                    flex: 3,
                    value: (v) => v.userName,
                  ),
                  GridColumn(
                    id: 'changedAt',
                    role: ColumnRole.code,
                    label: 'Час',
                    value: (v) => Fmt.dateTime(v.changedAt),
                    sortValue: (v) => v.changedAt,
                  ),
                  GridColumn(
                    id: 'summary',
                    label: 'Зміни',
                    flex: 5,
                    value: (v) =>
                        v.summary?.text(tableLabel: widget.tableLabel) ?? '',
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// «Порівняти дві…»: the other version of the pair.
class _PickVersionDialog extends StatefulWidget {
  const _PickVersionDialog({required this.base, required this.versions});

  final HistoryVersion base;
  final List<HistoryVersion> versions;

  @override
  State<_PickVersionDialog> createState() => _PickVersionDialogState();
}

class _PickVersionDialogState extends State<_PickVersionDialog> {
  late int _other = widget.versions
      .reduce(
        (a, b) =>
            (a.version - widget.base.version).abs() <=
                (b.version - widget.base.version).abs()
            ? a
            : b,
      )
      .version;

  @override
  Widget build(BuildContext context) => AppDialog(
    key: const Key('pick-version-dialog'),
    title: 'Порівняти версію ${widget.base.version} з…',
    size: DialogSize.small,
    primary: DialogPrimary.button(
      key: const Key('pick-version-ok'),
      onPressed: () => Navigator.of(context).pop(_other),
      label: const Text('Порівняти'),
    ),
    child: DsDropdownField<int>(
      key: const Key('pick-version'),
      label: 'Друга версія',
      value: _other,
      autofocus: true,
      items: [
        for (final v in widget.versions)
          DropdownMenuItem(
            value: v.version,
            child: Text(
              'Версія ${v.version} · ${v.label} · ${v.userName}',
              overflow: TextOverflow.ellipsis,
            ),
          ),
      ],
      onChanged: (v) {
        if (v != null) setState(() => _other = v);
      },
    ),
  );
}
