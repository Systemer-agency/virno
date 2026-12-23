import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/json.dart';
import '../../../../core/models/server_enums.g.dart';
import '../../../../core/providers.dart';
import '../../../../core/reload_on_changes.dart';
import '../../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../../core/ui/actions/action_host/action_host.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/async_view/async_view.dart';
import '../../../../core/ui/dense_table/dense_table.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../auth/server_admin.dart';
import '../../../bases/bases_api.dart';

/// A reference data pack on the server (`referenceData.list`, `packs`):
/// `READY`, `NEEDS_PROGRAM` (newer than the program) or `REFUSED` (a damaged or
/// foreign file, see [reason]).
class ReferencePack {
  const ReferencePack({
    required this.file,
    required this.state,
    this.title,
    this.version,
    this.checkedThrough,
    this.signedBy,
    this.reason,
  });

  factory ReferencePack.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ReferencePack(
      file: r.requireString('file'),
      // saturate: a state of a newer server reads as not taken
      state:
          ReferencePackState.parse(r.requireString('state')) ??
          ReferencePackState.refused,
      title: r.optString('title'),
      version: r.optString('version'),
      checkedThrough: r.optString('checkedThrough'),
      signedBy: r.optString('signedBy'),
      reason: r.optString('reason'),
    );
  }

  final String file;
  final ReferencePackState state;
  final String? title;
  final String? version;
  final String? checkedThrough;
  final String? signedBy;
  final String? reason;
}

/// A program reference data set (`referenceData.list`, `sets`): its version in
/// the database and in the server's store.
class ReferenceSet {
  const ReferenceSet({
    required this.code,
    required this.label,
    required this.pending,
    this.baseVersion,
    this.baseRows,
    this.appliedAt,
    this.storeVersion,
    this.storeRows,
    this.refused,
  });

  factory ReferenceSet.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ReferenceSet(
      code: r.requireString('code'),
      label: r.requireString('label'),
      pending: r.boolOr('pending', false),
      baseVersion: r.optString('baseVersion'),
      baseRows: r.optInt('baseRows'),
      appliedAt: r.optString('appliedAt'),
      storeVersion: r.optString('storeVersion'),
      storeRows: r.optInt('storeRows'),
      refused: r.optString('refused'),
    );
  }

  final String code;
  final String label;

  /// Whether the store has a newer version than the database, which
  /// «Застосувати» brings in.
  final bool pending;
  final String? baseVersion;
  final int? baseRows;
  final String? appliedAt;
  final String? storeVersion;
  final int? storeRows;

  /// Why the set of the store is not taken (its rows break the rules of the
  /// program).
  final String? refused;
}

/// `referenceData.list`.
class ReferenceData {
  const ReferenceData({required this.packs, required this.sets});

  factory ReferenceData.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ReferenceData(
      packs: [for (final p in r.mapList('packs')) ReferencePack.fromJson(p)],
      sets: [for (final s in r.mapList('sets')) ReferenceSet.fromJson(s)],
    );
  }

  final List<ReferencePack> packs;
  final List<ReferenceSet> sets;

  bool get pending => sets.any((s) => s.pending);
}

/// What applying a set changes (`referenceData.diff` / `referenceData.apply`,
/// `sets`).
class ReferenceSetChange {
  const ReferenceSetChange({
    required this.label,
    required this.to,
    required this.added,
    required this.changed,
    required this.closed,
    required this.kept,
    required this.warnings,
    this.from,
  });

  factory ReferenceSetChange.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ReferenceSetChange(
      label: r.requireString('label'),
      from: r.optString('from'),
      to: r.requireString('to'),
      added: r.intOr('added', 0),
      changed: r.intOr('changed', 0),
      closed: r.intOr('closed', 0),
      kept: r.intOr('kept', 0),
      warnings: r.stringList('warnings'),
    );
  }

  final String label;
  final String? from;
  final String to;
  final int added;
  final int changed;
  final int closed;
  final int kept;
  final List<String> warnings;

  /// «КВЕД: 2026.11.1 → 2026.12.1; нових 3, змінено 1, закрито 2».
  String get line {
    final parts = [
      if (added > 0) 'нових $added',
      if (changed > 0) 'змінено $changed',
      if (closed > 0) 'закрито $closed',
      if (kept > 0) 'залишено записів бухгалтера $kept',
    ];
    final version = from == null ? to : '$from → $to';
    return '$label: $version'
        '${parts.isEmpty ? '' : '; ${parts.join(', ')}'}';
  }
}

List<ReferenceSetChange> referenceChanges(Object? result, String method) => [
  for (final s in JsonReader(asJsonMap(result, method)).mapList('sets'))
    ReferenceSetChange.fromJson(s),
];

/// `referenceData.list`, re-read when the database's reference data change
/// (`reference` in the change feed).
final referenceDataProvider = FutureProvider.autoDispose<ReferenceData>((
  ref,
) async {
  reloadOnChanges(ref, (c) => c.kind == AuditEntity.reference);
  final result = await ref.read(rpcProvider).call('referenceData.list', {});
  return ReferenceData.fromJson(asJsonMap(result, 'referenceData.list'));
});

/// Picks a file of a pack of reference data (`*.oblikdata`). Overridden in
/// tests.
typedef ReferencePackPicker =
    Future<({String name, Uint8List bytes})?> Function();

Future<({String name, Uint8List bytes})?> pickReferencePack() async {
  final file = await openFile(
    acceptedTypeGroups: const [
      XTypeGroup(
        label: 'Пакет довідкових даних (oblikdata)',
        extensions: ['oblikdata', 'OBLIKDATA'],
      ),
    ],
    confirmButtonText: 'Відкрити',
  );
  if (file == null) return null;
  return (name: file.name, bytes: await file.readAsBytes());
}

final referencePackPickerProvider = Provider<ReferencePackPicker>(
  (ref) => pickReferencePack,
);

String packStateLabel(ReferencePack p) => switch (p.state) {
  ReferencePackState.ready => p.signedBy == null ? 'Без підпису' : 'Підписано',
  ReferencePackState.needsProgram => 'Потрібна новіша програма',
  ReferencePackState.refused => 'Не прийнято',
};

StatusTone packStateTone(ReferencePack p) => switch (p.state) {
  ReferencePackState.ready =>
    p.signedBy == null ? StatusTone.warning : StatusTone.success,
  ReferencePackState.needsProgram => StatusTone.warning,
  ReferencePackState.refused => StatusTone.error,
};

/// The label of a set's state in this database.
String setStateLabel(ReferenceSet s) {
  if (s.refused != null) return 'Не прийнято';
  if (s.pending) return 'Є новіша версія';
  if (s.baseVersion == null) return 'Не завантажено';
  return 'Актуально';
}

StatusTone setStateTone(ReferenceSet s) {
  if (s.refused != null) return StatusTone.error;
  if (s.pending) return StatusTone.pending;
  if (s.baseVersion == null) return StatusTone.warning;
  return StatusTone.success;
}

/// «Адміністрування → Довідкові дані»: the server's reference data packs
/// (version, «Перевірено станом на», signature, state) and every program set
/// with its version in this database and in the store. «Оновити в цій базі»
/// shows what changes (`referenceData.diff`) and applies the sets
/// (`referenceData.apply`, by the database administrator); «Застосувати до всіх
/// баз» and «Завантажити пакет з файлу» are server actions (with the server
/// administrator's password). With no packs, the screen says the classifiers
/// are empty and where a pack comes from.
///
/// In the semantics tree: `grid:reference.packs`, `grid:reference.sets`; both
/// tables sort by every column.
class ReferenceDataView extends ConsumerStatefulWidget {
  const ReferenceDataView({super.key});

  @override
  ConsumerState<ReferenceDataView> createState() => _ReferenceDataViewState();
}

class _ReferenceDataViewState extends ConsumerState<ReferenceDataView> {
  /// «Оновити в цій базі»: the changes first, then the confirmation.
  Future<String?> _applyHere() async {
    final rpc = ref.read(rpcProvider);
    final plan = referenceChanges(
      await rpc.call('referenceData.diff', {}),
      'referenceData.diff',
    );
    if (plan.isEmpty) return 'Довідкові дані бази актуальні: змін немає';
    if (!mounted) return null;
    final ok = await showConfirmDialog(
      context,
      key: const Key('reference-apply-confirm'),
      title: 'Оновити довідкові дані в цій базі?',
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final c in plan) ...[
            Padding(
              padding: const EdgeInsets.only(top: DsSpace.sm),
              child: Text(c.line),
            ),
            for (final w in c.warnings)
              Padding(
                padding: const EdgeInsets.only(left: DsSpace.lg),
                child: Text(w),
              ),
          ],
          const Padding(
            padding: EdgeInsets.only(top: DsSpace.md),
            child: Text(
              'Записи, які додав бухгалтер, залишаться. Проведені документи '
              'не змінюються.',
            ),
          ),
        ],
      ),
      confirmLabel: 'Оновити',
    );
    if (!ok || !mounted) return null;
    final done = referenceChanges(
      await rpc.call('referenceData.apply', {}),
      'referenceData.apply',
    );
    if (!mounted) return null;
    ref.invalidate(referenceDataProvider);
    return 'Оновлено довідкові дані: ${done.map((c) => c.label).join(', ')}';
  }

  /// «Застосувати до всіх баз»: the server's queue brings every database in the
  /// list up to date, as after a program update.
  Future<String?> _applyAll() async {
    final started = await withServerPassword(
      context,
      ref,
      action: 'Застосувати довідкові дані до всіх баз',
      call: (password) => ref.read(rpcProvider).call(
        'server.referenceData.applyAll',
        {'serverPassword': ?password},
      ),
    );
    if (started == null) return null;
    final yes = JsonReader(asJsonMap(started, 'server.referenceData.applyAll'))
        .boolOr('started', false);
    return yes
        ? 'Бази оновлюються по черзі: стан — у переліку баз'
        : 'Усі бази вже мають ці довідкові дані';
  }

  /// «Завантажити пакет з файлу»: the server checks the file (the
  /// signature, the hashes, the rows) and keeps it in its folder of packs.
  Future<String?> _upload() async {
    final file = await ref.read(referencePackPickerProvider)();
    if (file == null || !mounted) return null;
    final result = await withServerPassword(
      context,
      ref,
      action: 'Завантажити пакет довідкових даних',
      call: (password) => ref.read(rpcProvider).call(
        'server.referenceData.upload',
        {'file': base64Encode(file.bytes), 'serverPassword': ?password},
      ),
    );
    if (result == null || !mounted) return null;
    ref
      ..invalidate(referenceDataProvider)
      // Without the pack the server offers no demo company.
      ..invalidate(demoTemplatesProvider);
    final r = JsonReader(asJsonMap(result, 'server.referenceData.upload'));
    return 'Пакет ${r.requireString('title')} '
        '${r.requireString('version')} завантажено';
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(referenceDataProvider);
    return AsyncView<ReferenceData>(
      value: value,
      onRetry: () => ref.invalidate(referenceDataProvider),
      data: (data) => ActionHost(
        actions: [
          AppAction(
            id: 'applyReference',
            label: 'Оновити в цій базі',
            icon: Icons.sync,
            shortcut: AppCommands.submit,
            primary: true,
            enabled: data.pending,
            disabledReason: 'Нових версій довідкових даних немає',
            run: _applyHere,
          ),
          AppAction(
            id: 'applyReferenceAll',
            label: 'Застосувати до всіх баз',
            icon: Icons.dynamic_feed_outlined,
            run: _applyAll,
          ),
          AppAction(
            id: 'uploadReferencePack',
            label: 'Завантажити пакет з файлу',
            icon: Icons.file_upload_outlined,
            run: _upload,
          ),
        ],
        child: ListView(
          padding: DsPage.body,
          children: [
            const ActionButtons(),
            const SizedBox(height: DsSpace.md),
            if (data.packs.isEmpty)
              const NoticeBanner(
                key: Key('reference-no-pack'),
                tone: StatusTone.warning,
                text:
                    'Довідкові дані не завантажено: довідники КВЕД, ДПІ, '
                    'країн, КЗЕП і реквізити казначейства порожні, перевірки '
                    'кодів за ними не виконуються. Пакет довідкових даних '
                    'входить в архів програми; його можна завантажити з '
                    'файлу.',
              ),
            if (data.packs.isNotEmpty)
              TitledCard(
                key: const Key('reference-packs'),
                title: 'Пакети',
                padding: EdgeInsets.zero,
                child: DenseTable<ReferencePack>(
                  semanticsId: 'reference.packs',
                  rows: data.packs,
                  maxVisibleRows: data.packs.length,
                  headerTakesKeyboard: false,
                  columns: [
                    GridColumn(
                      id: 'title',
                      role: ColumnRole.name,
                      label: 'Пакет',
                      value: (p) => p.title ?? p.file,
                      flex: 3,
                    ),
                    GridColumn(
                      id: 'version',
                      role: ColumnRole.code,
                      label: 'Версія',
                      value: (p) => p.version ?? '—',
                    ),
                    GridColumn(
                      id: 'checked',
                      role: ColumnRole.date,
                      label: 'Перевірено станом на',
                      value: (p) => p.checkedThrough == null
                          ? '—'
                          : Fmt.date(p.checkedThrough),
                      sortValue: (p) => p.checkedThrough,
                    ),
                    GridColumn(
                      id: 'state',
                      role: ColumnRole.status,
                      label: 'Стан',
                      value: packStateLabel,
                      tooltip: (p) => p.reason ?? '',
                      builder: (context, p) => StatusBadge(
                        tone: packStateTone(p),
                        icon: Icons.circle,
                        label: packStateLabel(p),
                        tooltip: p.reason,
                      ),
                    ),
                  ],
                ),
              ),
            const SizedBox(height: DsSpace.lg),
            TitledCard(
              key: const Key('reference-sets'),
              title: 'Набори в цій базі',
              padding: EdgeInsets.zero,
              child: DenseTable<ReferenceSet>(
                semanticsId: 'reference.sets',
                rows: data.sets,
                maxVisibleRows: data.sets.length,
                headerTakesKeyboard: false,
                columns: [
                  GridColumn(
                    id: 'label',
                    role: ColumnRole.name,
                    label: 'Набір',
                    value: (s) => s.label,
                    flex: 3,
                  ),
                  GridColumn(
                    id: 'base',
                    role: ColumnRole.code,
                    label: 'У базі',
                    value: (s) => s.baseVersion ?? '—',
                  ),
                  GridColumn(
                    id: 'rows',
                    role: ColumnRole.amount,
                    label: 'Записів',
                    value: (s) => s.baseRows?.toString() ?? '—',
                    sortValue: (s) => s.baseRows,
                  ),
                  GridColumn(
                    id: 'store',
                    role: ColumnRole.code,
                    label: 'У пакеті',
                    value: (s) => s.storeVersion ?? '—',
                  ),
                  GridColumn(
                    id: 'applied',
                    role: ColumnRole.date,
                    label: 'Застосовано',
                    value: (s) =>
                        s.appliedAt == null ? '—' : Fmt.dateTime(s.appliedAt),
                    sortValue: (s) => s.appliedAt,
                  ),
                  GridColumn(
                    id: 'state',
                    role: ColumnRole.status,
                    label: 'Стан',
                    value: setStateLabel,
                    tooltip: (s) => s.refused ?? '',
                    builder: (context, s) => StatusBadge(
                      tone: setStateTone(s),
                      icon: Icons.circle,
                      label: setStateLabel(s),
                      tooltip: s.refused,
                    ),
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
