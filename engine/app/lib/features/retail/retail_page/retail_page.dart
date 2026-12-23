import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/tab_order.dart';
import '../../../shell/routes.dart';
import '../../../core/ui/statement_file.dart';
import '../../documents/document_status.dart';
import '../../documents/made_documents.dart';
import '../../help/help_link.dart';
import '../../reports/period_report_view.dart';
import '../../sections/recent_documents.dart' show recentIdsMax;
import '../retail_api.dart';
import '../z_report_file.dart';

/// Heading «Імпорт Z-звітів» of engine/docs/help/07-retail.md.
const retailHelpAnchor = 'імпорт-z-звітів';

/// Tabs of «Роздріб» (`/retail?tab=…`).
enum RetailTab {
  import('Імпорт Z-звітів ПРРО'),
  journal('Журнал Z-звітів');

  const RetailTab(this.label);

  final String label;

  static RetailTab parse(String? wire) =>
      RetailTab.values.where((t) => t.name == wire).firstOrNull ?? import;
}

/// Picks the export of a PRRO service. Overridden in tests.
typedef ZFilePicker = Future<PickedFile?> Function();

Future<PickedFile?> pickZReportFile() async {
  final file = await openFile(
    acceptedTypeGroups: const [
      XTypeGroup(label: 'Z-звіти ПРРО (*.json)', extensions: ['json']),
      XTypeGroup(label: 'Усі файли'),
    ],
    confirmButtonText: 'Відкрити',
  );
  if (file == null) return null;
  return PickedFile(name: file.name, bytes: await file.readAsBytes());
}

final zFilePickerProvider = Provider<ZFilePicker>((ref) => pickZReportFile);

/// «Роздріб»: import of the Z-reports exported by a PRRO service into «Звіти
/// про роздрібні продажі» and the journal of Z-reports of the working period
/// (the internal analogue of КОРО).
class RetailPage extends ConsumerWidget {
  const RetailPage({super.key, this.initialTab = RetailTab.import});

  final RetailTab initialTab;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final org = ref.watch(activeOrganizationProvider);
    final period = ref.watch(workingPeriodProvider);
    return HelpTopicScope(
      topic: const PageHelpTopic('retail', anchor: retailHelpAnchor),
      child: AppTabController(
        length: RetailTab.values.length,
        initialIndex: initialTab.index,
        child: PageFrame(
          title: 'Роздріб',
          subtitle: '${org.value?.name ?? ''} • ${period.label}',
          actions: [
            OutlinedButton(
              key: const Key('retail-stores'),
              onPressed: () => context.go(AppRoutes.catalog(RetailCodes.store)),
              child: const Text('Магазини'),
            ),
            OutlinedButton(
              key: const Key('retail-documents'),
              onPressed: () => context.go(
                AppRoutes.documentJournal(type: RetailCodes.salesReport),
              ),
              child: const Text('Звіти про роздрібні продажі'),
            ),
            const HelpTopicButton(
              topic: PageHelpTopic('retail', anchor: retailHelpAnchor),
              section: 'retail',
            ),
          ],
          child: AsyncView(
            value: org,
            onRetry: () => ref.invalidate(organizationsProvider),
            data: (o) => o?.id == null
                ? const EmptyState(
                    icon: Icons.domain_disabled_outlined,
                    message: 'Немає організацій. Створіть організацію.',
                  )
                : Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      AppTabBar(
                        tabs: [
                          for (final t in RetailTab.values)
                            AppTab(t.label, key: Key('retail-tab-${t.name}')),
                        ],
                      ),
                      Expanded(
                        child: AppTabView(
                          children: [
                            ZImportView(org: o!.id!),
                            PeriodReportView(
                              reportKey: (
                                org: o.id!,
                                period: period,
                                code: RetailCodes.zJournal,
                                extra: '',
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
          ),
        ),
      ),
    );
  }
}

/// Importing a Z-report file: store, file, preview, import, result.
class ZImportView extends ConsumerStatefulWidget {
  const ZImportView({super.key, required this.org});

  final String org;

  @override
  ConsumerState<ZImportView> createState() => _ZImportViewState();
}

class _ZImportViewState extends ConsumerState<ZImportView>
    with MadeDocuments<ZImportView> {
  String? _store;
  String? _fileName;
  ZReportFile? _file;
  bool _post = true;
  bool _pasting = false;
  ZImportResult? _result;

  /// The text pasted into «JSON-масив Z-звітів».
  String _pasted = '';

  /// «JSON-масив Z-звітів»: a multi-line text field of the core.
  static const _pasteField = FieldMeta(
    name: 'zReports',
    label: 'JSON-масив Z-звітів',
    kind: FieldKind.text,
  );

  Future<String?> _pick() async {
    final picked = await ref.read(zFilePickerProvider)();
    if (picked == null || !mounted) return null;
    setState(() {
      _fileName = '${picked.name} (${picked.sizeLabel})';
      _file = readZReportFile(picked.bytes);
      _result = null;
      _pasting = false;
    });
    return null;
  }

  void _usePasted() {
    final text = _pasted.trim();
    setState(() {
      _fileName = 'Вставлений текст';
      _file = pastedZReportFile(text);
      _result = null;
    });
  }

  Future<String?> _import(String store, ZReportFile file) async {
    final result = await ref
        .read(retailApiProvider)
        .importZReports(
          org: widget.org,
          store: store,
          json: file.text,
          post: _post,
        );
    if (!mounted) return null;
    setState(() => _result = result);
    return 'Створено документів: ${result.created.length}, пропущено: '
        '${result.skipped.length}';
  }

  @override
  List<String> get madeDocuments => [
    for (final c in _result?.created ?? const <ImportedZReport>[]) c.id,
  ];

  @override
  Future<void> rereadMade(List<String> ids) async {
    final api = ref.read(apiProvider);
    final posted = <String, bool>{};
    for (var i = 0; i < ids.length; i += recentIdsMax) {
      final part = ids.skip(i).take(recentIdsMax).toList();
      final page = await api.docList(
        org: widget.org,
        ids: part,
        limit: part.length,
        includeDeleted: true,
      );
      for (final d in page.items) {
        posted[d.id] = d.status == DocStatus.posted;
      }
    }
    if (!mounted) return;
    setState(() => _result = _result?.withPosted(posted));
  }

  @override
  Widget build(BuildContext context) {
    followMade();
    final stores = ref.watch(retailStoresProvider(widget.org));
    // «Створити магазин» is «Створення» of the catalog.
    final newStore = catalogPermit(
      ref,
      RetailCodes.store,
      StandardCommand.create,
    );
    return AsyncView<List<CatalogItem>>(
      value: stores,
      onRetry: () => ref.invalidate(retailStoresProvider(widget.org)),
      data: (list) {
        if (list.isEmpty) {
          return EmptyState(
            icon: Icons.storefront_outlined,
            message:
                'Немає жодного магазину. Створіть магазин (торгову точку) з '
                'фіскальним номером ПРРО, щоб імпортувати його Z-звіти.',
            action: Tooltip(
              message: newStore.reason ?? '',
              child: FilledButton.icon(
                key: const Key('retail-new-store'),
                onPressed: newStore.isAllowed
                    ? () => context.go(
                        AppRoutes.newCatalogItem(RetailCodes.store),
                      )
                    : null,
                icon: const Icon(Icons.add),
                label: const Text('Створити магазин'),
              ),
            ),
          );
        }
        final store =
            list.where((s) => s.id == _store).firstOrNull ?? list.first;
        final file = _file;
        final previewKey = file == null || !file.ok
            ? null
            : (org: widget.org, store: store.id!, json: file.text, post: _post);
        final preview = previewKey == null
            ? null
            : ref.watch(zPreviewProvider(previewKey));
        return ActionHost(
          actions: [
            AppAction(
              id: 'pickFile',
              label: 'Вибрати файл…',
              icon: Icons.file_open_outlined,
              shortcut: const PrimaryActivator(LogicalKeyboardKey.keyO),
              run: _pick,
            ),
            AppAction(
              id: 'import',
              label: 'Імпортувати',
              icon: Icons.download_done,
              primary: true,
              shortcut: AppCommands.submit,
              enabled: preview?.value?.importsAny ?? false,
              disabledReason:
                  file?.error ??
                  (file == null
                      ? 'Спершу виберіть файл Z-звітів'
                      : preview?.hasValue ?? false
                      ? 'У файлі немає Z-звітів, які можна імпортувати'
                      : 'Файл ще перевіряється або має помилки'),
              run: () => _import(store.id!, file!),
            ),
          ],
          child: Focus(
            autofocus: true,
            child: Builder(
              builder: (context) => _body(context, list, store, previewKey),
            ),
          ),
        );
      },
    );
  }

  Widget _body(
    BuildContext context,
    List<CatalogItem> stores,
    CatalogItem store,
    ZPreviewKey? previewKey,
  ) {
    final theme = Theme.of(context);
    final file = _file;
    final busy = ActionHost.of(context).busy;
    final prro = store.data['prroFiscalNumber']?.toString() ?? '';
    return ListView(
      padding: DsPage.body,
      children: [
        // Fields first: the store and «Провести розпізнані звіти», then the
        // buttons of the row.
        TabOrder.fieldsFirst(
          Wrap(
            spacing: 12,
            runSpacing: 12,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              SizedBox(
                width: 320,
                child: DsDropdownField<String>(
                  key: const Key('z-store'),
                  value: store.id,
                  label: 'Магазин',
                  items: [
                    for (final s in stores)
                      DropdownMenuItem(
                        value: s.id,
                        child: Text(s.name, overflow: TextOverflow.ellipsis),
                      ),
                  ],
                  onChanged: (v) => setState(() => _store = v),
                ),
              ),
              const ActionButtons(only: ['pickFile']),
              TabOrder.afterFields(
                TextButton.icon(
                  key: const Key('z-paste'),
                  onPressed: busy
                      ? null
                      : () => setState(() => _pasting = !_pasting),
                  icon: const Icon(Icons.content_paste),
                  label: const Text('Вставити текст JSON'),
                ),
              ),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Checkbox(
                    key: const Key('z-post'),
                    value: _post,
                    onChanged: busy
                        ? null
                        : (v) => setState(() => _post = v ?? true),
                  ),
                  const Text('Провести розпізнані звіти'),
                ],
              ),
              const ActionButtons(only: ['import']),
              TabOrder.afterFields(const ActionMoreButton()),
            ],
          ),
        ),
        const SizedBox(height: 8),
        Text(
          prro.isEmpty
              ? 'У магазину не вказано фіскальний номер ПРРО: номер береться з '
                    'кожного Z-звіту файлу.'
              : 'ПРРО магазину: $prro. Повторний імпорт того самого Z-звіту '
                    '(ПРРО + фіскальний номер Z) пропускається.',
          style: theme.textTheme.bodySmall,
        ),
        if (_pasting) ...[
          const SizedBox(height: 12),
          FieldEditor(
            meta: _pasteField,
            value: _pasted,
            onChanged: (v, _, {required commit}) =>
                _pasted = v?.toString() ?? '',
          ),
          const SizedBox(height: 8),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton(
              key: const Key('z-paste-apply'),
              onPressed: _usePasted,
              child: const Text('Переглянути'),
            ),
          ),
        ],
        const SizedBox(height: DsSpace.lg),
        BusyBar(busy: busy),
        const SizedBox(height: 16),
        if (_result case final r?) ...[
          _ResultCard(result: r, onOpen: (id) => unawaited(openMade(id))),
          const SizedBox(height: 16),
        ],
        if (file == null)
          const _FormatHint()
        else ...[
          Text(_fileName ?? '', style: SectionTitle.styleOf(context)),
          const SizedBox(height: 8),
          if (file.error != null)
            Text(
              file.error!,
              key: const Key('z-file-error'),
              style: TextStyle(color: theme.colorScheme.error),
            )
          else if (previewKey != null)
            AsyncView<ZPreview>(
              value: ref.watch(zPreviewProvider(previewKey)),
              onRetry: () => ref.invalidate(zPreviewProvider(previewKey)),
              data: (preview) => _PreviewTable(preview: preview),
            ),
        ],
      ],
    );
  }
}

class _PreviewTable extends StatelessWidget {
  const _PreviewTable({required this.preview});

  final ZPreview preview;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final t = preview.totals;
    final noted = preview.noted;
    String a(String v) => Fmt.amount(v);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          'Z-звітів у файлі: ${t.reports}. Готівка ${a(t.cash)}, '
          'картка ${a(t.card)}, інше ${a(t.other)}, повернення '
          '${a(t.returns)}.'
          '${noted == 0 ? '' : ' Із зауваженнями: $noted — їх буде збережено як чернетки на розгляд або пропущено.'}',
          key: const Key('z-preview-summary'),
        ),
        const SizedBox(height: 8),
        Card(
          margin: EdgeInsets.zero,
          clipBehavior: Clip.antiAlias,
          child: DenseTable<ZReportPreview>(
            semanticsId: 'retail.zReports',
            key: const Key('z-preview'),
            rows: preview.reports,
            maxVisibleRows: 12,
            rowTextStyle: (context, r) => r.notes.isEmpty
                ? null
                : TextStyle(color: theme.colorScheme.error),
            columns: [
              GridColumn(
                id: 'index',
                role: ColumnRole.amount,
                label: '№',
                value: (r) => '${r.index + 1}',
              ),
              GridColumn(
                id: 'date',
                role: ColumnRole.date,
                label: 'Дата',
                value: (r) => Fmt.date(r.date),
              ),
              GridColumn(
                id: 'prroFiscalNumber',
                role: ColumnRole.code,
                label: 'ПРРО',
                value: (r) => r.prroFiscalNumber,
              ),
              GridColumn(
                id: 'zFiscalNumber',
                role: ColumnRole.code,
                label: 'Z №',
                value: (r) => r.zFiscalNumber,
              ),
              GridColumn(
                id: 'shiftNumber',
                role: ColumnRole.amount,
                label: 'Зміна',
                value: (r) => r.shiftNumber ?? '',
              ),
              GridColumn(
                id: 'cash',
                role: ColumnRole.amount,
                label: 'Готівка',
                value: (r) => a(r.cash),
              ),
              GridColumn(
                id: 'card',
                role: ColumnRole.amount,
                label: 'Картка',
                value: (r) => a(r.card),
              ),
              GridColumn(
                id: 'other',
                role: ColumnRole.amount,
                label: 'Інше',
                value: (r) => a(r.other),
              ),
              GridColumn(
                id: 'returns',
                role: ColumnRole.amount,
                label: 'Повернення',
                value: (r) => a(r.returns),
              ),
              GridColumn(
                id: 'returnGoods',
                role: ColumnRole.amount,
                label: 'Рядків',
                value: (r) => r.returnGoods == 0
                    ? '${r.goods}'
                    : '${r.goods} + ${r.returnGoods}',
              ),
              GridColumn(
                id: 'warnings',
                label: 'Зауваження',
                value: (r) => r.notes.join('; '),
                flex: 3,
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _ResultCard extends StatelessWidget {
  const _ResultCard({required this.result, required this.onOpen});

  final ZImportResult result;

  /// Opens the document of a created report.
  final ValueChanged<String> onOpen;

  @override
  Widget build(BuildContext context) {
    return TitledCard(
      key: const Key('z-result'),
      title: 'Результат імпорту',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Створено документів: ${result.created.length} (проведено '
            '${result.posted}, чернеток на розгляд ${result.drafts}). '
            'Пропущено: ${result.skipped.length}.',
          ),
          for (final c in result.created)
            ListTile(
              key: Key('z-created-${c.id}'),
              dense: true,
              contentPadding: EdgeInsets.zero,
              leading: DocStatusBadge(
                status: c.posted ? DocStatus.posted : DocStatus.draft,
                iconOnly: true,
              ),
              title: Text(
                'Звіт про роздрібні продажі ${c.number} від ${Fmt.date(c.date)}'
                ' — Z ${c.zFiscalNumber}, ПРРО ${c.prroFiscalNumber}',
              ),
              subtitle: c.problems.isEmpty
                  ? null
                  : Text('Чернетка: ${noteWithNotices(const [], c.problems)}'),
              onTap: () => onOpen(c.id),
            ),
          for (final s in result.skipped)
            ListTile(
              key: Key('z-skipped-${s.index}'),
              dense: true,
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.skip_next_outlined),
              title: Text(
                'Z-звіт № ${s.index + 1} файлу (Z ${s.zFiscalNumber}, ПРРО '
                '${s.prroFiscalNumber}) пропущено',
              ),
              subtitle: Text(s.reason),
              onTap: s.docId == null
                  ? null
                  : () => unawaited(context.push(AppRoutes.document(s.docId!))),
            ),
        ],
      ),
    );
  }
}

/// What the file looks like.
class _FormatHint extends StatelessWidget {
  const _FormatHint();

  static const sample = '''[
  {"prroFiscalNumber": "4000123456", "zFiscalNumber": "Z-1234", "shiftNumber": 17,
   "openedAt": "2025-11-10T08:00:00", "closedAt": "2025-11-10T21:05:00",
   "payments": {"cash": "7200.00", "card": "4800.00", "other": "0.00"},
   "returns": {"cash": "0.00", "card": "0.00", "other": "0.00"},
   "taxes": [{"rate": "20", "salesGross": "12000.00", "salesVat": "2000.00"}],
   "goods": [{"sku": "A-1", "name": "Товар А", "qty": "70", "amount": "7000.00", "rate": "20"},
             {"sku": "B-1", "name": "Товар Б", "qty": "100", "amount": "5000.00", "rate": "20"}],
   "returnsGoods": []}
]''';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return TitledCard(
      title: 'Формат файлу',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'JSON-масив фіскальних звітних чеків (Z-звітів) у форматі, '
            'близькому до експорту сервісу ПРРО. Кожен Z-звіт стає '
            'документом «Звіт про роздрібні продажі» з датою закриття '
            'зміни. Товар визначається за кодом (sku), потім за назвою; '
            'звіт з нерозпізнаними товарами зберігається чернеткою на '
            'розгляд. Сума рядків товарів має дорівнювати підсумку за '
            'формами оплати.',
          ),
          const SizedBox(height: 8),
          Container(
            width: double.infinity,
            padding: const EdgeInsets.all(8),
            color: theme.colorScheme.surfaceContainerLow,
            child: SelectableText(
              sample,
              semanticsLabel: sample,
              style: DsText.mono(context),
            ),
          ),
        ],
      ),
    );
  }
}
