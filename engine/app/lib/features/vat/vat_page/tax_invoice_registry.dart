import '../../../core/ui/tab_order.dart';

import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/period_lock.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../shell/routes.dart';
import '../erpn_dialogs/erpn_dialogs.dart';
import '../erpn_status_chip.dart';
import '../medoc_dialogs/medoc_dialogs.dart';
import '../../regforms/regforms_output.dart';
import '../vat_api.dart';
import '../vat_models.dart';
import '../../../core/ui/actions/push_page.dart';
import 'vat_tab_body.dart';

/// The tax invoices of the period with their ЄРПН state.
///
/// Keys: Enter opens, Ins generates the invoices for the period, F7 sends the
/// selected one to ЄРПН, F8 explains a suspended one, F9 has the buyer register
/// a decreasing РК (simulation), Ctrl+Shift+E makes the period's ZIP for
/// M.E.Doc, Ctrl+Shift+F5 refreshes. When the policy registers the documents
/// through M.E.Doc (`vat.erpnExternal = true`), F7 enters the selected
/// document's state from the receipt instead of the simulator commands.
///
/// «Дата в ЄРПН» is the date of the simulated ЄРПН for every command of the
/// registry (submission, explanation, registration by the buyer): today by
/// default. An earlier date keeps the books of a past period free of artificial
/// penalties and of decreasing РК moving into the server's month.
class TaxInvoiceRegistry extends ConsumerStatefulWidget {
  const TaxInvoiceRegistry({
    super.key,
    required this.org,
    required this.period,
  });

  final String org;
  final Period period;

  @override
  ConsumerState<TaxInvoiceRegistry> createState() => _TaxInvoiceRegistryState();
}

class _TaxInvoiceRegistryState extends ConsumerState<TaxInvoiceRegistry> {
  final _tableKey = GlobalKey<DenseTableState<TaxInvoiceEntry>>();
  int _selected = 0;

  /// «Дата в ЄРПН» (`YYYY-MM-DD`); `null` means today.
  String? _erpnDate;

  VatPeriodKey get _key => (org: widget.org, period: widget.period.toString());

  VatApi get _api => ref.read(vatApiProvider);

  /// The registry and the views its commands change (the deadlines, the
  /// СЕА ПДВ, the return): ЄРПН answers are not changes of documents.
  void _refresh() {
    ref
      ..invalidate(erpnRegistryProvider(_key))
      ..invalidate(erpnTotalsProvider(_key))
      ..invalidate(vatDeadlinesProvider)
      ..invalidate(vatDeadlineTotalsProvider)
      ..invalidate(seaBalanceProvider)
      ..invalidate(vatDeclarationProvider(_key));
  }

  TaxInvoiceEntry? _current(List<TaxInvoiceEntry> rows) =>
      rows.isEmpty ? null : rows[_selected.clamp(0, rows.length - 1)];

  /// The date the simulated ЄРПН uses for [entry]: «Дата в ЄРПН» (today by
  /// default), or the invoice date if the invoice is dated later (a demo year
  /// planned ahead of the server's calendar). `null` means today, the server's
  /// default.
  String? _submissionDate(TaxInvoiceEntry entry) {
    final today = Fmt.iso(ref.read(businessTodayProvider));
    final chosen = _erpnDate ?? today;
    final on = entry.date.compareTo(chosen) > 0 ? entry.date : chosen;
    return on == today ? null : on;
  }

  Future<String?> _generate() async {
    final result = await _api.generateTaxInvoices(
      widget.org,
      widget.period.toString(),
    );
    if (!mounted) return null;
    _refresh();
    final open = await showGenerateResultDialog(
      context,
      periodLabel: widget.period.label,
      result: result,
    );
    final id = open?.id;
    if (id != null && mounted) await _openDoc(id, extra: open);
    return null;
  }

  /// The organization's period lock date (`period.lock.get`); `null` if there
  /// is none or it is unknown.
  Future<String?> _lockDate() async {
    try {
      return await ref.read(lockDateProvider(widget.org).future);
    } on Object {
      return null;
    }
  }

  static ErpnDocRef _ref(TaxInvoiceEntry e) =>
      (number: e.number, adjustment: e.isAdjustment);

  Future<String?> _submit(TaxInvoiceEntry entry) async {
    // Takes the date shown when the user gave the command, and reads the
    // services before the first async gap.
    final date = _submissionDate(entry);
    final vat = _api;
    if (!entry.posted) {
      final lock = await _lockDate();
      if (!mounted) return null;
      final locked = isDateLocked(entry.date, lock);
      final proceed = await showPostBeforeSubmitDialog(
        context,
        drafts: [if (!locked) _ref(entry)],
        locked: [if (locked) _ref(entry)],
        lockDate: lock,
      );
      if (!proceed || !mounted) return null;
      await ref.read(apiProvider).docPost(entry.docId);
    }
    final result = await vat.submit(entry.docId, date: date);
    if (!mounted) return null;
    _refresh();
    final explain = await showSubmitResultDialog(
      context,
      number: entry.number,
      result: result,
    );
    if (!explain || !mounted) return null;
    return _explain(entry, reason: result.reason);
  }

  /// Sends every unsent document of the period. A draft is posted first,
  /// after a confirmation; a draft dated in the locked period cannot be
  /// posted, so it is named in the same dialog and left out.
  Future<String?> _submitAll(List<TaxInvoiceEntry> rows) async {
    final vat = _api;
    var pending = rows.where((e) => e.status.canSubmit).toList();
    final drafts = [
      for (final e in pending)
        if (!e.posted) e,
    ];
    if (drafts.isNotEmpty) {
      final lock = await _lockDate();
      if (!mounted) return null;
      final locked = [
        for (final e in drafts)
          if (isDateLocked(e.date, lock)) e,
      ];
      final proceed = await showPostBeforeSubmitDialog(
        context,
        drafts: [
          for (final e in drafts)
            if (!locked.contains(e)) _ref(e),
        ],
        locked: [for (final e in locked) _ref(e)],
        lockDate: lock,
        others: pending.where((e) => e.posted).length,
      );
      if (!proceed || !mounted) return null;
      pending = [
        for (final e in pending)
          if (!locked.contains(e)) e,
      ];
    }
    final docs = ref.read(apiProvider);
    final dates = {for (final e in pending) e.docId: _submissionDate(e)};
    final outcome = BatchSubmitOutcome();
    for (final e in pending) {
      try {
        if (!e.posted) await docs.docPost(e.docId);
        outcome.results[e.number] = await vat.submit(
          e.docId,
          date: dates[e.docId],
        );
      } on RpcException catch (err) {
        outcome.errors[e.number] = err.message;
      }
    }
    if (!mounted) return null;
    _refresh();
    await showBatchSubmitDialog(context, outcome);
    return null;
  }

  /// The explanation of a suspended invoice: of the selected one (F8), or
  /// right after its submission with the [reason] of the answer.
  Future<String?> _explain(TaxInvoiceEntry entry, {String? reason}) async {
    final text = await showExplainDialog(
      context,
      number: entry.number,
      reason: reason ?? entry.reason,
    );
    if (text == null || !mounted) return null;
    final after = await _api.explain(
      entry.docId,
      text,
      date: _submissionDate(entry),
    );
    if (!mounted) return null;
    _refresh();
    final outcome =
        'Пояснення до ПН ${entry.number} прийнято. Стан: '
        '${after.status.labelOr(after.raw)}';
    await showServerNoticesDialog(
      context,
      title: outcome,
      notices: after.warnings,
    );
    return outcome;
  }

  /// Simulator: the buyer registers a decreasing РК that waits for it. The
  /// supplier's liabilities are reduced on the registration date.
  Future<String?> _buyerRegister(TaxInvoiceEntry entry) async {
    final result = await _api.buyerRegister(
      entry.docId,
      date: _submissionDate(entry),
    );
    if (!mounted) return null;
    _refresh();
    final on = result.registeredAt == null
        ? ''
        : ' ${Fmt.date(result.registeredAt)}';
    await showServerNoticesDialog(
      context,
      title: 'РК ${entry.number}: зареєстровано покупцем$on',
      notices: result.warnings,
    );
    return 'РК ${entry.number} зареєстровано покупцем$on: податкові '
        'зобов\'язання зменшено на ${Fmt.amount(entry.vat ?? '0')} грн';
  }

  /// The external mode of the policy (M.E.Doc): the state of [entry] in
  /// ЄРПН from the receipt, entered by the accountant (`vat.erpn.record`).
  Future<String?> _record(TaxInvoiceEntry entry) async {
    final result = await showErpnRecordDialog(
      context,
      api: _api,
      entry: entry,
      today: Fmt.iso(ref.read(businessTodayProvider)),
    );
    if (result == null || !mounted) return null;
    _refresh();
    final penalty = Decimal.tryParse(result.penalty ?? '');
    await showServerNoticesDialog(
      context,
      title:
          '${entry.shortType} ${entry.number}: '
          '${result.status.labelOr(result.rawStatus)}',
      notices: result.warnings,
    );
    if (!mounted) return null;
    return [
      '${entry.shortType} ${entry.number}: ${result.status.labelOr(result.rawStatus)}'
          '${result.registeredAt == null ? '' : ' ${Fmt.date(result.registeredAt)}'}',
      if (result.daysLate > 0) 'прострочено на ${result.daysLate} дн.',
      if (penalty != null && !penalty.isZero)
        'штраф ${Fmt.amount(result.penalty)} грн',
    ].join(', ');
  }

  /// Exports the period's tax invoices and adjustments as one ZIP for import
  /// into M.E.Doc (`regforms.documents.export`).
  Future<String?> _exportForMedoc() async {
    final result = await showMedocExportDialog(
      context,
      api: _api,
      org: widget.org,
      period: widget.period.toString(),
      periodLabel: widget.period.label.toLowerCase(),
    );
    if (result == null || !mounted) return null;
    _refresh();
    await showMedocExportResultDialog(
      context,
      result: result,
      onSave: () async {
        final b64 = result.base64;
        if (b64 == null) return;
        await ref
            .read(regOutputProvider)
            .save(
              result.fileName ?? 'pn.zip',
              base64Decode(b64),
              result.contentType ?? 'application/zip',
            );
      },
    );
    return null;
  }

  Future<String?> _history(TaxInvoiceEntry entry) async {
    final receipts = await _api.history(entry.docId);
    if (!mounted) return null;
    await showErpnHistoryDialog(
      context,
      title: '${entry.shortType} ${entry.number}',
      receipts: receipts,
    );
    return null;
  }

  Future<void> _openDoc(String id, {Document? extra}) async {
    await pushPage(context, AppRoutes.document(id), extra: extra);
    if (mounted) _refresh();
  }

  /// The one filled button, by the state of the period: send what is not sent
  /// (through M.E.Doc, its ZIP), form the invoices of a period that has none,
  /// or nothing. Nothing while the rows load.
  String? _next(List<TaxInvoiceEntry> rows, {required bool loaded}) {
    if (!loaded) return null;
    if (rows.isEmpty) return 'generate';
    if (!rows.any((e) => e.status.canSubmit)) return null;
    return rows.any((e) => e.external) ? 'medocExport' : 'submitAll';
  }

  /// The registry commands for the selected invoice [current]; [next] is the
  /// filled one ([_next]).
  List<AppAction> _actions(
    List<TaxInvoiceEntry> rows,
    TaxInvoiceEntry? current,
    String? next,
  ) {
    const noRow = 'Оберіть податкову накладну в таблиці';
    // With `vat.erpnExternal = true` documents are registered through M.E.Doc:
    // the state is entered from the receipt, and the simulator commands are not
    // offered.
    final external = rows.any((e) => e.external);
    // The commands that write call methods of the module: without the right
    // they are disabled with the reason of the server.
    final generate = methodPermit(ref, VatMethods.generate);
    final submit = methodPermit(ref, VatMethods.submit);
    final record = methodPermit(ref, VatMethods.record);
    final explain = methodPermit(ref, VatMethods.explain);
    final byBuyer = methodPermit(ref, VatMethods.registerByBuyer);
    return [
      AppAction(
        id: 'generate',
        label: 'Сформувати ПН за період',
        icon: DsIcons.magic,
        shortcut: AppCommands.create,
        primary: next == 'generate',
        enabled: generate.isAllowed,
        disabledReason: generate.reason,
        run: _generate,
      ),
      AppAction(
        id: 'medocExport',
        label: 'ZIP для M.E.Doc',
        icon: DsIcons.archive,
        shortcut: const PrimaryActivator(LogicalKeyboardKey.keyE, shift: true),
        hint:
            'ПН і РК періоду одним ZIP для імпорту в M.E.Doc: файли за '
            'наказом № 729, кожен — у журналі подань один раз',
        primary: next == 'medocExport',
        enabled: rows.isNotEmpty,
        disabledReason: 'За період немає податкових накладних',
        run: _exportForMedoc,
      ),
      if (external)
        AppAction(
          id: 'record',
          label: 'Стан у ЄРПН (M.E.Doc)',
          icon: DsIcons.stamp,
          shortcut: const SingleActivator(LogicalKeyboardKey.f7),
          hint:
              'Реєстраційний номер і дату з квитанції M.E.Doc, або '
              'зупинення чи відмову',
          enabled: record.isAllowed && current != null && current.posted,
          disabledReason:
              record.reason ??
              (current == null
                  ? noRow
                  : 'Документ ${current.number} не проведено'),
          run: () => _record(current!),
        )
      else ...[
        AppAction(
          id: 'submit',
          label: 'Надіслати в ЄРПН',
          icon: DsIcons.send,
          shortcut: const SingleActivator(LogicalKeyboardKey.f7),
          enabled: submit.isAllowed && (current?.status.canSubmit ?? false),
          disabledReason:
              submit.reason ??
              (current == null
                  ? noRow
                  : 'ПН ${current.number} уже має стан '
                        '«${current.status.labelOr(current.rawStatus)}»'),
          run: () => _submit(current!),
        ),
        AppAction(
          id: 'submitAll',
          label: 'Надіслати всі неподані',
          primary: next == 'submitAll',
          enabled: submit.isAllowed && rows.any((e) => e.status.canSubmit),
          disabledReason: submit.reason ?? 'Усі ПН періоду вже надіслано',
          run: () => _submitAll(rows),
        ),
        AppAction(
          id: 'explain',
          label: 'Пояснення',
          icon: DsIcons.chat,
          shortcut: const SingleActivator(LogicalKeyboardKey.f8),
          enabled:
              explain.isAllowed && current?.status == VatErpnStatus.suspended,
          disabledReason:
              explain.reason ??
              (current == null
                  ? noRow
                  : 'Пояснення подають лише до зупинених ПН'),
          run: () => _explain(current!),
        ),
        AppAction(
          id: 'buyerRegister',
          label: 'Зареєстровано покупцем (симуляція)',
          icon: DsIcons.personOk,
          // F9 of the registry: the buyer's registration, not a copy.
          shortcut: AppCommands.copy,
          enabled:
              byBuyer.isAllowed &&
              current?.status == VatErpnStatus.awaitingBuyer,
          disabledReason:
              byBuyer.reason ??
              (current == null
                  ? noRow
                  : 'Реєструє покупець лише РК на зменшення в стані '
                        '«${VatErpnStatus.awaitingBuyer.label}»'),
          run: () => _buyerRegister(current!),
        ),
      ],
      AppAction(
        id: 'history',
        label: 'Історія квитанцій',
        icon: DsIcons.history,
        enabled: current != null,
        disabledReason: noRow,
        run: () => _history(current!),
      ),
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        icon: DsIcons.refresh,
        shortcut: AppCommands.refresh,
        run: () async {
          _refresh();
          return null;
        },
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(erpnRegistryProvider(_key));
    final rows = value.value ?? const <TaxInvoiceEntry>[];
    final totals = ref.watch(erpnTotalsProvider(_key)).value;
    final today = ref.watch(businessTodayProvider);
    final next = _next(rows, loaded: value.hasValue);
    return ActionHost(
      actions: _actions(rows, _current(rows), next),
      child: TabOrder.fieldsFirst(
        Padding(
          padding: DsPage.body,
          child: vatHeadOverTable(
            context,
            head: [
              Wrap(
                spacing: 8,
                runSpacing: 8,
                crossAxisAlignment: WrapCrossAlignment.end,
                children: [
                  // The next step of the period and «Сформувати ПН за
                  // період»; the commands of a row and the rest are in «⋮».
                  ActionFold(
                    child: ActionButtons(
                      only: [?next, if (next != 'generate') 'generate'],
                    ),
                  ),
                  const ActionMoreButton(),
                  if (!rows.any((e) => e.external))
                    SizedBox(
                      width: 170,
                      child: Tooltip(
                        message:
                            'Симулятор ЄРПН: дата подання, пояснення і реєстрації '
                            'покупцем. Типово — сьогодні; для обліку минулого '
                            'періоду вкажіть день, коли документ подано. '
                            'Документ, датований пізніше, подається своєю датою.',
                        child: FieldEditor(
                          key: const ValueKey('vat-erpn-date'),
                          meta: const FieldMeta(
                            name: 'erpnDate',
                            label: 'Дата в ЄРПН',
                            kind: FieldKind.date,
                            required: true,
                          ),
                          value: _erpnDate ?? Fmt.iso(today),
                          onChanged: (v, _, {required commit}) {
                            if (v != null) {
                              setState(() => _erpnDate = v.toString());
                            }
                          },
                        ),
                      ),
                    ),
                  if (value.hasValue)
                    _SummaryLine(byStatus: countByStatus(rows), totals: totals),
                ],
              ),
              const SizedBox(height: 8),
              _RegistryBusyBar(loading: value.isLoading),
            ],
            table: DsCard(
              clipBehavior: Clip.antiAlias,
              child: AsyncView<List<TaxInvoiceEntry>>(
                value: value,
                onRetry: _refresh,
                data: (rows) => DenseTable<TaxInvoiceEntry>(
                  key: _tableKey,
                  // `grid:vat.registry` for the keyboard and the e2e
                  // scenarios
                  sortPrefsId: 'vat.registry',
                  autofocus: true,
                  rows: rows,
                  emptyText:
                      'За ${widget.period.label.toLowerCase()} податкових накладних немає. '
                      'Натисніть «Сформувати ПН за період».',
                  onSelectionChanged: (i, _) => setState(() => _selected = i),
                  onActivate: (_, e) => unawaited(_openDoc(e.docId)),
                  columns: _columns(today),
                  footer: rows.isEmpty || totals == null
                      ? null
                      : _TotalsFooter(totals: totals),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// All columns fit the table in a 1280 px wide window (≈ 1050 px for the
  /// table): the fixed widths and the minimum widths of the two flexible
  /// columns add up to 1 046 px. «Контрагент» and «Рег. № / квитанція» take the
  /// remaining width (at 1440 px «Контрагент» has about 200 px), and truncated
  /// text shows in full on hover.
  ///
  /// The key columns ([GridColumn.card]): a phone card reads «15.11.2026 · 12 …
  /// 1 200,00 / ПН · ТОВ «Бета» · Зареєстровано», and a table narrower than its
  /// columns (a tablet held upright) keeps them in view, because otherwise
  /// «Стан ЄРПН» ends up beyond the right edge. The other columns follow after
  /// scrolling.
  List<GridColumn<TaxInvoiceEntry>> _columns(DateTime today) => [
    GridColumn(
      id: 'date',
      role: ColumnRole.date,
      label: 'Дата',
      value: (e) => Fmt.date(e.date),
      card: RowCardPlace.title,
    ),
    GridColumn(
      id: 'number',
      role: ColumnRole.code,
      label: 'Номер',
      value: (e) => e.posted ? e.number : '${e.number} (чернетка)',
      // «9» before «10»: by the number, not by the text.
      sortValue: (e) => int.tryParse(e.number.trim()) ?? e.number,
      card: RowCardPlace.title,
    ),
    GridColumn(
      id: 'kindLabel',
      role: ColumnRole.code,
      label: 'Вид',
      value: (e) => e.kindLabel,
      card: RowCardPlace.detail,
    ),
    GridColumn(
      id: 'counterparty',
      label: 'Контрагент',
      value: (e) => e.counterparty,
      flex: 3,
      card: RowCardPlace.detail,
    ),
    GridColumn(
      id: 'signedTotal',
      role: ColumnRole.amount,
      label: 'Сума з ПДВ',
      value: (e) => Fmt.amount(e.signedTotal),
      card: RowCardPlace.amount,
    ),
    GridColumn(
      id: 'signedVat',
      role: ColumnRole.amount,
      label: 'ПДВ',
      value: (e) => Fmt.amount(e.signedVat),
      card: RowCardPlace.hidden,
    ),
    GridColumn(
      id: 'status',
      role: ColumnRole.status,
      label: 'Стан ЄРПН',
      value: (e) => e.status.labelOr(e.rawStatus),
      // Goes on the second line of a card with its label: a pill beside the
      // title would take the number's space.
      card: RowCardPlace.detail,
      builder: (context, e) => ErpnStatusChip(
        status: e.status,
        rawStatus: e.rawStatus,
        tooltip: e.reason,
      ),
    ),
    GridColumn(
      id: 'deadline',
      role: ColumnRole.status,
      strong: true,
      label: 'Граничний строк',
      value: (e) => Fmt.date(e.deadline),
      card: RowCardPlace.hidden,
      builder: (context, e) =>
          DeadlineCell(deadline: e.deadline, status: e.status, today: today),
    ),
    GridColumn(
      id: 'penalty',
      role: ColumnRole.amount,
      strong: true,
      label: 'Штраф, грн',
      value: (e) => e.hasPenalty ? Fmt.amount(e.penalty) : '',
      card: RowCardPlace.hidden,
      builder: (context, e) => Text(
        e.hasPenalty ? Fmt.amount(e.penalty) : '',
        style: TextStyle(
          color: Theme.of(context).colorScheme.error,
          fontWeight: DsFontWeight.strong,
          fontFeatures: AppTheme.tabularFigures,
        ),
      ),
    ),
    // The number to check against M.E.Doc; the reason of a suspension or a
    // refusal while there is no number.
    GridColumn(
      id: 'receiptText',
      label: 'Рег. № / квитанція',
      value: (e) => e.receiptText,
      flex: 2,
      card: RowCardPlace.hidden,
    ),
  ];
}

/// The bar under the commands: the registry loads, or a command of the
/// [ActionHost] talks to the server (not while it waits for its dialog).
class _RegistryBusyBar extends StatelessWidget {
  const _RegistryBusyBar({required this.loading});

  final bool loading;

  @override
  Widget build(BuildContext context) {
    final host = ActionHost.of(context);
    return ValueListenableBuilder<int>(
      valueListenable: DialogHost.openCount,
      builder: (context, _, _) =>
          BusyBar(busy: loading || (host.busy && !host.waitsForDialog)),
    );
  }
}

/// Totals of the period under the registry: ПН and increasing РК minus
/// decreasing РК.
class _TotalsFooter extends StatelessWidget {
  const _TotalsFooter({required this.totals});

  final VatErpnTotals totals;

  @override
  Widget build(BuildContext context) => GridFooter(
    children: [
      Text('Разом за період (${totals.count})'),
      Text(
        'сума з ПДВ ${Fmt.amount(totals.total)} грн',
        key: const Key('vat-registry-total'),
      ),
      Text(
        'ПДВ ${Fmt.amount(totals.vat)} грн',
        key: const Key('vat-registry-vat'),
      ),
    ],
  );
}

class _SummaryLine extends StatelessWidget {
  const _SummaryLine({required this.byStatus, required this.totals});

  /// A status from a newer server is counted under `null`.
  final Map<VatErpnStatus?, int> byStatus;

  /// `null` while the server adds them up: no penalties shown yet.
  final VatErpnTotals? totals;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final totals = this.totals;
    final parts = [
      'Усього: ${byStatus.values.fold(0, (a, b) => a + b)}',
      for (final s in VatErpnStatus.values)
        if ((byStatus[s] ?? 0) > 0) '${s.label}: ${byStatus[s]}',
      if ((byStatus[null] ?? 0) > 0) 'Інший стан: ${byStatus[null]}',
    ];
    return Padding(
      padding: const EdgeInsets.only(left: 8),
      child: Text.rich(
        key: const Key('vat-summary'),
        TextSpan(
          children: [
            TextSpan(text: parts.join(' • ')),
            if (totals != null && totals.hasPenalties)
              TextSpan(
                text: ' • Штрафи: ${Fmt.amount(totals.penalties)} грн',
                style: TextStyle(
                  color: scheme.error,
                  fontWeight: DsFontWeight.strong,
                ),
              ),
          ],
        ),
        style: Theme.of(context).textTheme.bodySmall,
      ),
    );
  }
}

/// Deadline with urgency coloring: red when overdue, amber when due today
/// or within three days.
class DeadlineCell extends StatelessWidget {
  const DeadlineCell({
    super.key,
    required this.deadline,
    required this.status,
    required this.today,
  });

  final String? deadline;

  /// `null` for a status from a newer server.
  final VatErpnStatus? status;
  final DateTime today;

  @override
  Widget build(BuildContext context) {
    final d = deadline;
    if (d == null || d.isEmpty) return const SizedBox.shrink();
    final scheme = Theme.of(context).colorScheme;
    final c = classifyDeadline(deadline: d, status: status, today: today);
    final tone = deadlineTone(c.state);
    final icon = switch (c.state) {
      DeadlineState.overdue => DsIcons.error,
      DeadlineState.dueToday || DeadlineState.dueSoon => DsIcons.clock,
      DeadlineState.done || DeadlineState.pending => null,
    };
    final color = tone == null ? null : scheme.toneColor(tone);
    return Tooltip(
      message: deadlineHint(c.state, c.days),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (icon != null) ...[
            Icon(icon, size: DsStatus.icon, color: color),
            const SizedBox(width: DsSpace.xs),
          ],
          Flexible(
            child: Text(
              Fmt.date(d),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                color: color,
                fontWeight: c.state == DeadlineState.overdue
                    ? DsFontWeight.strong
                    : null,
                fontFeatures: AppTheme.tabularFigures,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// The tone of a registration deadline: overdue means a penalty (п. 120-1.1
/// ПКУ), due today or within 3 days needs attention, registered is done; `null`
/// is a deadline far ahead, shown plainly.
StatusTone? deadlineTone(DeadlineState state) => switch (state) {
  DeadlineState.overdue => StatusTone.error,
  DeadlineState.dueToday || DeadlineState.dueSoon => StatusTone.warning,
  DeadlineState.done => StatusTone.neutral,
  DeadlineState.pending => null,
};

/// `прострочено 5 дн.`, `залишилось 3 дн.`, `сьогодні останній день`.
String deadlineHint(DeadlineState state, int days) => switch (state) {
  DeadlineState.overdue => 'Прострочено на $days дн.',
  DeadlineState.dueToday => 'Сьогодні останній день реєстрації',
  DeadlineState.dueSoon || DeadlineState.pending => 'Залишилось $days дн.',
  DeadlineState.done => 'Зареєстровано',
};
