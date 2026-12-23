import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/data_display.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../shell/routes.dart';
import '../compare_dialog/compare_dialog.dart';
import '../diff_view.dart';
import '../history_api.dart';
import '../version_history_table.dart';

/// `catalog.version.list {id}`.
final catalogVersionsProvider = FutureProvider.autoDispose
    .family<List<CatalogVersion>, String>(
      (ref, id) => ref.watch(historyApiProvider).catalogVersions(id),
    );

/// A catalog item's «Історія змін» (Ctrl+H in the card): versions as in a
/// document form, «Порівняти», «Відновити». Pops the restored item (which the
/// card shows) or `null`.
///
/// The widget is public because the HR screens open it from «Особова справа».
class CatalogHistoryDialog extends ConsumerWidget {
  const CatalogHistoryDialog({
    super.key,
    required this.type,
    required this.id,
    required this.title,
    this.currentVersion,
    this.dirty = false,
  });

  /// Catalog type code (`counterparty`).
  final String type;
  final String id;

  /// «Контрагенти: ТОВ «Альфа»».
  final String title;

  /// The version the card holds (`null` means the latest in the history).
  final int? currentVersion;

  /// The card has unsaved changes: restoring is disabled.
  final bool dirty;

  Future<void> _restore(
    BuildContext context,
    WidgetRef ref,
    HistoryVersion v,
    int current,
  ) async {
    final ok = await confirmRestoreVersion(
      context,
      version: v,
      nextVersion: current + 1,
      reposts: false,
    );
    if (!ok || !context.mounted) return;
    try {
      final restored = await ref
          .read(historyApiProvider)
          .catalogRestoreVersion(
            id,
            version: v.version,
            expectedVersion: current,
          );
      if (!context.mounted) return;
      ref.invalidate(catalogVersionsProvider(id));
      Navigator.of(context).pop(restored);
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final versions = ref.watch(catalogVersionsProvider(id));
    // «Матеріали: змінено 1 рядок» rather than the code of the table part.
    final meta = ref.watch(catalogTypeProvider(type)).value;
    String tableLabel(String code) => meta?.table(code)?.label ?? code;
    return AppDialog(
      key: const Key('catalog-history'),
      title: 'Історія змін: $title',
      size: DialogSize.large,
      dismiss: DialogDismiss.close,
      dismissKey: const Key('catalog-history-close'),
      closeButton: true,
      scrollable: false,
      child: AsyncView<List<CatalogVersion>>(
        value: versions,
        onRetry: () => ref.invalidate(catalogVersionsProvider(id)),
        data: (list) {
          final latest = list.fold<int>(
            0,
            (m, v) => v.version > m ? v.version : m,
          );
          final current = currentVersion != null && currentVersion! > 0
              ? currentVersion!
              : latest;
          return VersionHistoryTable(
            versions: list,
            currentVersion: current,
            tableLabel: tableLabel,
            hidePrefKey: null,
            focusNode: null,
            onOpen: (v) => showAppDialog<void>(
              context,
              builder: (_) =>
                  CatalogVersionDialog(type: type, id: id, version: v),
            ),
            onCompare: (from, to) => showAppDialog<void>(
              context,
              builder: (_) => VersionCompareDialog(
                title: to == null
                    ? 'Версія ${from.version} і поточна версія '
                          '$current'
                    : 'Версії ${from.version} і $to',
                tabs: [
                  CompareTab(
                    label: 'Зміни',
                    load: () => ref
                        .read(historyApiProvider)
                        .catalogDiff(id, from: from.version, to: to),
                  ),
                ],
              ),
            ),
            onRestore: (v) => _restore(context, ref, v, current),
            restoreBlocked: (_) =>
                dirty ? 'Спершу запишіть або скасуйте зміни' : null,
            onJournal: () {
              Navigator.of(context).pop();
              // Opens over the card, so «←» in «Журнал змін» comes back to it.
              unawaited(
                context.push<Object?>(
                  AppRoutes.auditJournal(
                    entity: AuditEntity.catalog.wire,
                    entityId: id,
                  ),
                ),
              );
            },
          );
        },
      ),
    );
  }
}

final _catalogSnapshotProvider = FutureProvider.autoDispose
    .family<CatalogItem, ({String id, int version})>(
      (ref, key) =>
          ref.watch(historyApiProvider).catalogVersion(key.id, key.version),
    );

final _catalogSnapshotDiffProvider = FutureProvider.autoDispose
    .family<DiffResult, ({String id, int version})>(
      (ref, key) => ref
          .watch(historyApiProvider)
          .catalogDiff(key.id, from: key.version - 1, to: key.version),
    );

/// A saved version of a catalog item, read-only: «Вміст» and «Що
/// змінилося».
class CatalogVersionDialog extends ConsumerWidget {
  const CatalogVersionDialog({
    super.key,
    required this.type,
    required this.id,
    required this.version,
  });

  final String type;
  final String id;
  final HistoryVersion version;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (id: id, version: version.version);
    final meta = ref.watch(catalogTypeProvider(type)).value;
    return AppTabController(
      length: 2,
      child: AppDialog(
        key: const Key('catalog-version'),
        title:
            'Версія ${version.version} від '
            '${Fmt.dateTime(version.changedAt)} — ${version.userName} '
            '(лише перегляд)',
        size: DialogSize.large,
        dismiss: DialogDismiss.close,
        closeButton: true,
        scrollable: false,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const AppTabBar(tabs: [AppTab('Вміст'), AppTab('Що змінилося')]),
            Expanded(
              child: AppTabView(
                children: [
                  AsyncView<CatalogItem>(
                    value: ref.watch(_catalogSnapshotProvider(key)),
                    onRetry: () =>
                        ref.invalidate(_catalogSnapshotProvider(key)),
                    data: (item) => _CatalogSnapshot(item: item, meta: meta),
                  ),
                  version.version <= 1
                      ? const Center(
                          child: Text('Перша версія: порівнювати нема з чим'),
                        )
                      : AsyncView<DiffResult>(
                          value: ref.watch(_catalogSnapshotDiffProvider(key)),
                          onRetry: () =>
                              ref.invalidate(_catalogSnapshotDiffProvider(key)),
                          data: (diff) => DiffView(diff: diff),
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

class _CatalogSnapshot extends StatelessWidget {
  const _CatalogSnapshot({required this.item, required this.meta});

  final CatalogItem item;
  final CatalogTypeMeta? meta;

  @override
  Widget build(BuildContext context) {
    final fields = meta?.fields ?? const <FieldMeta>[];
    Widget kv(String k, String v) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(k, style: Theme.of(context).textTheme.bodySmall),
        Text(v.isEmpty ? '—' : v),
      ],
    );
    return ListView(
      padding: const EdgeInsets.only(top: DsSpace.lg),
      children: [
        Wrap(
          spacing: DsSpace.xxl,
          runSpacing: DsSpace.md,
          children: [
            if (!item.internalCode)
              kv(
                meta?.codeLabel ?? CatalogTypeMeta.defaultCodeLabel,
                item.code,
              ),
            kv(meta?.nameLabel ?? CatalogTypeMeta.defaultNameLabel, item.name),
            if (item.deletionMark) kv('Позначка', 'позначено на вилучення'),
            for (final f in fields)
              kv(f.label, displayFieldValue(f, item.data)),
          ],
        ),
        // The table parts of the item as they were in this version.
        for (final t in meta?.tables ?? const <TableMeta>[])
          if (_rows(item, t.name) case final rows when rows.isNotEmpty) ...[
            const SizedBox(height: DsSpace.lg),
            Padding(
              key: Key('version-table-${t.name}'),
              padding: const EdgeInsets.only(bottom: DsSpace.xs),
              child: SectionTitle.minor('${t.label} (${rows.length})'),
            ),
            SimpleTable(
              columns: [
                const SimpleColumn('№', width: FixedColumnWidth(48)),
                for (final f in t.fields)
                  if (!f.hidden)
                    SimpleColumn(f.label, numeric: f.kind.isNumeric),
              ],
              rows: [
                for (var i = 0; i < rows.length; i++)
                  [
                    SimpleCell('${i + 1}'),
                    for (final f in t.fields)
                      if (!f.hidden) SimpleCell(displayFieldValue(f, rows[i])),
                  ],
              ],
            ),
          ],
      ],
    );
  }

  static List<JsonMap> _rows(CatalogItem item, String table) {
    final v = item.data[table];
    return v is List
        ? [
            for (final r in v)
              if (r is Map) asJsonMap(r),
          ]
        : const [];
  }
}
