import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/period.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../shell/routes.dart';
import '../../sections/sections_provider.dart';
import '../../reports/embedded_report.dart';
import '../../reports/report_logic.dart';

/// «Картка аналітики» (the engine's `subconto_card`): the entries where a value
/// is the analytics of its kind, on every account that has that kind, that is,
/// the movement of an accounting object.
const objectEntriesReport = 'subconto_card';

/// A report about an item of a catalog type: the link of the type
/// (`related` of `REPORT` kind) and the report the user may form.
typedef ObjectReport = ({RelatedMeta link, ReportMeta report});

/// The reports about an item of [type] that the user may form, in the order of
/// the type's `related`. [reports] are `meta.reports` (all of the build), and
/// [runnable] says which of them the user may run: the server's menu leaves out
/// the others ([menuReportsRunnable]). A drill-only report opens from another
/// report, not from a card.
List<ObjectReport> objectReports(
  CatalogTypeMeta type,
  List<ReportMeta> reports, {
  required bool Function(String code) runnable,
}) {
  final byCode = {for (final r in reports) r.code: r};
  return [
    for (final link in type.related)
      if (link.kind == RelatedKind.report && link.param != null)
        if (byCode[link.code] case final meta?
            when !meta.drillOnly && runnable(meta.code))
          (link: link, report: meta),
  ];
}

/// Whether the card of an item of [type] shows «Проводки»: the type is
/// analytics (the server links «Картка аналітики» to it) and the user may run
/// the report. A `null` [type] or [reports] means it has not been read yet.
bool objectEntriesShown(
  CatalogTypeMeta? type,
  List<ReportMeta>? reports, {
  required bool Function(String code) runnable,
}) =>
    type != null &&
    reports != null &&
    objectReports(
      type,
      reports,
      runnable: runnable,
    ).any((r) => r.report.code == objectEntriesReport);

/// The reports the signed-in user may run, according to the server's menu
/// ([menuAccessProvider]): none while it loads, as with every panel that waits
/// for the right.
bool Function(String code) menuReportsRunnable(WidgetRef ref) {
  final shows = menuShowsOf(ref.watch(menuAccessProvider));
  return (code) => shows((kind: MenuItemKind.report, code: code));
}

/// The parameters of [report] for item [item] of catalog [type]: the session
/// parameters the report declares (`org`, `from` / `to` of [period]…,
/// [defaultReportParams]), [from] / [to] if given, the item in the link's
/// parameter and, for a parameter whose type follows a kind (`refTypeOf`:
/// «Значення» after «Вид аналітики»), the item's analytics kind in that kind
/// parameter. That kind is its [subtype]: an object of an own list
/// (`analytic_object`, one catalog of the objects of every type of the
/// analytics R) is a value of its type, so the type code is the kind
/// (`subconto_card` reads it as an `analytic_type`; without it the report would
/// be asked with no «Вид аналітики», error 1001). Otherwise it is the kind
/// whose catalog is [type] ([kinds], `meta.subcontoKinds`).
JsonMap objectReportParams(
  ObjectReport report, {
  required String type,
  required String item,
  required Period period,
  required Map<String, SubcontoKind> kinds,
  String? subtype,
  String? org,
  String? from,
  String? to,
}) {
  final meta = report.report;
  final param = report.link.param!;
  final params = {
    for (final e in defaultReportParams(meta, org: org, period: period).entries)
      if (!e.key.endsWith(r'$')) e.key: e.value,
  };
  bool declares(String name) => meta.params.any((p) => p.name == name);
  if (from != null && declares('from')) params['from'] = from;
  if (to != null && declares('to')) params['to'] = to;
  params[param] = item;
  final kindParam = meta.params
      .where((p) => p.name == param)
      .map((p) => p.refTypeOf)
      .firstOrNull;
  if (kindParam != null) {
    final kind =
        subtype ??
        kinds.values.where((k) => k.refType == type).firstOrNull?.code;
    if (kind != null) params[kindParam] = kind;
  }
  return params;
}

/// The start of «Проводки» when the user has not chosen one: 1 January of the
/// year of their end [to] (ISO), that is, the year of the working period, or of
/// «На дату» on a fixed asset card set to another year (never after [to]).
String objectEntriesFrom(String to) => '${to.substring(0, 4)}-01-01';

/// «Картка аналітики» formed with the parameters (their JSON text keeps the
/// key comparable by value); formed again when documents change.
final objectEntriesProvider = FutureProvider.autoDispose
    .family<ReportResult, String>((ref, encoded) async {
      reloadOnChanges(ref, (c) => c.isDocument || c.entity == '*');
      final params = (jsonDecode(encoded) as Map).cast<String, Object?>();
      return ref.watch(apiProvider).reportRun(objectEntriesReport, params);
    });

/// «Проводки» for an item of an analytics catalog: the item's entries on every
/// account where it is analytics (надходження, введення, амортизація of a fixed
/// asset; settlements of a counterparty) for a period, with a row opening its
/// document. Above them are buttons for the reports about the item (the type's
/// `related`, «Аналіз аналітики», «Акт звірки»…), each opening the report
/// formed for it.
///
/// The period is «З» — «По», from the start of the working period's year to the
/// end of the period ([objectEntriesFrom]); with [to] (a fixed asset card's «На
/// дату») the panel ends there and has no separate «По».
///
/// On a phone the panel's head is one row: the period («З» and «По», or the
/// card's own [toField]) and the panel's «⋮» with «Відкрити у звітах», the
/// other reports and «Зберегти CSV»; the table has no separate title (the tab
/// and the card say what it is). Otherwise the period, the buttons, the report
/// title and «CSV» would take four lines and no row of the table would be in
/// view.
class ObjectEntriesPanel extends ConsumerStatefulWidget {
  const ObjectEntriesPanel({
    super.key,
    required this.type,
    required this.item,
    this.subtype,
    this.org,
    this.to,
    this.toField,
  });

  /// The catalog type of the item (`fixed_asset`, `counterparty`…).
  final String type;

  /// The id of the item.
  final String item;

  /// The item's subtype in a subtyped catalog (for an object of an own list of
  /// the analytics, the code of its type, which is the kind in «Картка
  /// аналітики», [objectReportParams]); `null` if not subtyped.
  final String? subtype;

  /// The item's organization (its own for an `orgScoped` catalog); `null` means
  /// the active one.
  final String? org;

  /// The period end given by the card; `null` means the panel's «По».
  final String? to;

  /// The card field that sets [to] («На дату» of a fixed asset): on a phone it
  /// sits in the period row instead of «По», so the card needs no separate row
  /// above the tabs there.
  final Widget? toField;

  @override
  ConsumerState<ObjectEntriesPanel> createState() => _ObjectEntriesPanelState();
}

class _ObjectEntriesPanelState extends ConsumerState<ObjectEntriesPanel> {
  String? _from;
  String? _to;

  /// A date field of the period with the form's span S (one track); with [fill]
  /// it is as wide as its space (the phone row).
  Widget _dateField(
    String key,
    String label,
    String value,
    _Setter set, {
    bool fill = false,
  }) {
    final field = FieldEditor(
      key: ValueKey(key),
      meta: FieldMeta(name: key, label: label, kind: FieldKind.date),
      value: value,
      onChanged: (v, _, {required commit}) {
        if (v != null && commit) setState(() => set(v.toString()));
      },
    );
    return fill
        ? field
        : SizedBox(width: DsForm.spanS * DsForm.track, child: field);
  }

  /// The panel's «⋮» on a phone: «Відкрити у звітах» ([entries] in the viewer),
  /// the other reports about the item and «Зберегти CSV» of the shown table
  /// ([csv] is `null` while it is being formed).
  Widget _phoneMenu(
    ObjectReport? entries,
    List<ObjectReport> others,
    void Function(ObjectReport) open,
    VoidCallback? Function() csv,
  ) => withSemanticsId(
    // Uses a separate identifier, not that of the card's «⋮»
    // (`action:more-actions`).
    'action:object-entries-menu',
    PopupMenuButton<VoidCallback>(
      key: const Key('object-entries-menu'),
      tooltip: 'Звіти й вивантаження',
      icon: const Icon(Icons.more_vert),
      onSelected: (run) => run(),
      // The keyboard walks the menu opened by a click too.
      itemBuilder: (context) {
        final save = csv();
        PopupMenuItem<VoidCallback> entry(
          String id,
          String label,
          IconData icon,
          VoidCallback? run,
        ) => PopupMenuItem(
          key: Key(id),
          value: run,
          enabled: run != null,
          child: withSemanticsId(
            'action:$id',
            Row(
              children: [
                Icon(icon, size: DsSize.iconMd),
                const SizedBox(width: DsSpace.md),
                Flexible(child: Text(label)),
              ],
            ),
          ),
        );
        return [
          ArrowMenu(
            entries: [
              if (entries != null)
                entry(
                  'object-report-${entries.report.code}',
                  'Відкрити у звітах',
                  Icons.open_in_new,
                  () => open(entries),
                ),
              for (final r in others)
                entry(
                  'object-report-${r.report.code}',
                  r.link.label,
                  Icons.assessment_outlined,
                  () => open(r),
                ),
              if (entries != null) ...[
                const PopupMenuDivider(),
                entry(
                  'object-entries-csv',
                  'Зберегти CSV',
                  Icons.download,
                  save,
                ),
              ],
            ],
          ),
        ];
      },
    ),
  );

  /// «Інші звіти (N)»: the reports about the item other than «Картка
  /// аналітики», each opened formed for it ([open]).
  Widget _othersMenu(
    List<ObjectReport> others,
    void Function(ObjectReport) open,
  ) => PopupMenuButton<ObjectReport>(
    key: const Key('object-reports-menu'),
    tooltip: 'Звіти про цей елемент',
    onSelected: open,
    // The keyboard walks the menu opened by a click too.
    itemBuilder: (context) => [
      ArrowMenu(
        entries: [
          for (final r in others)
            PopupMenuItem(
              key: Key('object-report-${r.report.code}'),
              value: r,
              child: withSemanticsId(
                'action:object-report-${r.report.code}',
                Text(r.link.label),
              ),
            ),
        ],
      ),
    ],
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: DsSpace.md,
        vertical: DsSpace.sm,
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Icon(Icons.assessment_outlined, size: DsSize.iconMd),
          const SizedBox(width: DsSpace.xs),
          Text('Інші звіти (${others.length})'),
          const Icon(Icons.arrow_drop_down, size: DsSize.iconMd),
        ],
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final period = ref.watch(workingPeriodProvider);
    final org = widget.org ?? ref.watch(activeOrgIdProvider);
    final type = ref.watch(catalogTypeProvider(widget.type)).value;
    final reports = ref.watch(reportsMetaProvider).value;
    final kinds = ref.watch(subcontoKindsProvider).value;
    if (type == null || reports == null || kinds == null) {
      return const LoadingIndicator();
    }
    final to = widget.to ?? _to ?? period.toIso;
    final from = _from ?? objectEntriesFrom(to);
    final links = objectReports(
      type,
      reports,
      runnable: menuReportsRunnable(ref),
    );
    final entries = links
        .where((r) => r.report.code == objectEntriesReport)
        .firstOrNull;
    JsonMap paramsOf(ObjectReport r) => objectReportParams(
      r,
      type: widget.type,
      item: widget.item,
      period: period,
      kinds: kinds,
      subtype: widget.subtype,
      org: org,
      from: from,
      to: to,
    );
    // «Картка аналітики» itself is the table below, and its button opens it in
    // the viewer (parameters, PDF, XLSX). The other reports go in a menu, since
    // a counterparty has a dozen of them.
    final others = [
      for (final r in links)
        if (r.report.code != objectEntriesReport) r,
    ];
    void open(ObjectReport r) => unawaited(
      context.push<Object?>(
        AppRoutes.report(
          r.report.code,
          params: {
            for (final e in paramsOf(r).entries)
              if (e.value is String || e.value is num) e.key: e.value,
          },
          run: true,
        ),
      ),
    );
    return LayoutBuilder(
      builder: (context, box) {
        final phone = DsBreakpoint.isPhone(box.maxWidth);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (phone)
              _phoneToolbar(
                from: from,
                to: to,
                entries: entries,
                others: others,
                open: open,
                csv: entries == null
                    ? () => null
                    : () => _csvOf(entries, paramsOf(entries)),
              )
            else
              _toolbar(from, to, entries, others, open),
            Expanded(
              child: switch (entries) {
                null => const EmptyState(
                  key: Key('object-entries-unavailable'),
                  message: 'Проводки за цим елементом недоступні',
                ),
                final r => _EntriesView(params: paramsOf(r), header: !phone),
              },
            ),
          ],
        );
      },
    );
  }

  /// «Зберегти CSV» of the table shown: `null` while it is formed.
  VoidCallback? _csvOf(ObjectReport entries, JsonMap params) {
    final result = ref.read(objectEntriesProvider(jsonEncode(params))).value;
    if (result == null) return null;
    return () => unawaited(
      EmbeddedReport.exportCsv(
        context,
        code: entries.report.code,
        params: params,
        result: result,
      ),
    );
  }

  /// The head on a phone: one row with the period and the panel's «⋮».
  Widget _phoneToolbar({
    required String from,
    required String to,
    required ObjectReport? entries,
    required List<ObjectReport> others,
    required void Function(ObjectReport) open,
    required VoidCallback? Function() csv,
  }) {
    final end = widget.to == null
        ? _dateField('entries-to', 'По', to, (v) => _to = v, fill: true)
        : widget.toField;
    return Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(
        DsSpace.lg,
        DsSpace.md,
        DsSpace.xs,
        0,
      ),
      child: Row(
        children: [
          Expanded(
            child: _dateField(
              'entries-from',
              'З',
              from,
              (v) => _from = v,
              fill: true,
            ),
          ),
          if (end != null) ...[
            const SizedBox(width: DsSpace.md),
            Expanded(child: end),
          ],
          if (entries != null || others.isNotEmpty)
            _phoneMenu(entries, others, open, csv),
        ],
      ),
    );
  }

  /// The head in a wider window: the period and the report buttons in a
  /// wrapping row.
  Widget _toolbar(
    String from,
    String to,
    ObjectReport? entries,
    List<ObjectReport> others,
    void Function(ObjectReport) open,
  ) {
    return Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(
        DsSpace.lg,
        DsSpace.md,
        DsSpace.lg,
        0,
      ),
      child: Wrap(
        spacing: DsSpace.md,
        runSpacing: DsSpace.sm,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          _dateField('entries-from', 'З', from, (v) => _from = v),
          if (widget.to == null)
            _dateField('entries-to', 'По', to, (v) => _to = v),
          if (entries != null)
            keyedAction(
              TextButton.icon(
                key: Key('object-report-${entries.report.code}'),
                onPressed: () => open(entries),
                icon: const Icon(Icons.open_in_new),
                label: const Text('Відкрити у звітах'),
              ),
            ),
          if (others.isNotEmpty) keyedAction(_othersMenu(others, open)),
        ],
      ),
    );
  }
}

typedef _Setter = void Function(String value);

class _EntriesView extends ConsumerWidget {
  const _EntriesView({required this.params, this.header = true});

  final JsonMap params;

  /// Whether the report title and «CSV» are shown above the table (not on a
  /// phone).
  final bool header;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = jsonEncode(params);
    return Padding(
      padding: header
          ? const EdgeInsets.all(DsSpace.lg)
          : const EdgeInsets.fromLTRB(
              DsSpace.lg,
              DsSpace.md,
              DsSpace.lg,
              DsSpace.lg,
            ),
      child: AsyncView<ReportResult>(
        value: ref.watch(objectEntriesProvider(key)),
        onRetry: () => ref.invalidate(objectEntriesProvider(key)),
        data: (r) => EmbeddedReport(
          key: const ValueKey('object-entries'),
          code: objectEntriesReport,
          params: params,
          result: r,
          header: header,
        ),
      ),
    );
  }
}
