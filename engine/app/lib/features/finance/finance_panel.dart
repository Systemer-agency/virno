import '../../core/ui/tab_order.dart';

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/server_permits.dart';
import '../../core/session.dart';
import '../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../core/ui/actions/action_host/action_host.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/fields/field_editor/field_editor.dart';
import '../../core/ui/split_pane/split_pane.dart';
import '../../shell/routes.dart';
import 'finance_api.dart';
import 'schedule_preview_dialog/schedule_preview_dialog.dart';
import '../../core/ui/actions/push_page.dart';

/// The contract card with «Фінансові умови» below its fields, shown as soon as
/// a kind of financial contract (`finKind`) is chosen, behind a divider the
/// user can drag (`split.contractCard.finance`).
///
/// * «Розрахувати графік (F9)»: `finance.schedule.calculate` for the saved
///   contract or, while the card has unsaved changes (or is new), for the terms
///   in the card; the result opens in a preview dialog. Errors in the terms
///   (1001, `terms.<field>`) go to [onError], and the card shows them on its
///   fields.
/// * «Створити графік»: a new «Графік платежів» with the contract filled in
///   (the server fills in the rows from the terms on saving).
/// * «Стан на дату»: `finance.contractState.get` for the saved contract.
///
/// F9 (`AppCommands.compute`) works from any field of the card, because the
/// action host wraps the fields too.
class FinanceContractPanels extends ConsumerStatefulWidget {
  const FinanceContractPanels({
    super.key,
    required this.fields,
    required this.data,
    required this.onError,
    this.contractId,
    this.contractName = '',
    this.org,
    this.dirty = false,
  });

  /// The fields of the card (the first pane).
  final Widget fields;

  /// Current (possibly unsaved) data of the card.
  final JsonMap data;

  /// `null` for a new contract.
  final String? contractId;
  final String contractName;

  /// Organization of the contract.
  final String? org;

  /// The card has unsaved changes: the schedule is calculated from them.
  final bool dirty;

  /// A calculation error for the card to show (with its field messages); `null`
  /// once a calculation succeeds.
  final ValueChanged<Object?> onError;

  @override
  ConsumerState<FinanceContractPanels> createState() =>
      FinanceContractPanelsState();
}

class FinanceContractPanelsState extends ConsumerState<FinanceContractPanels> {
  /// «Створення» of the schedule, as the last build read it.
  Permit _create = Permit.allowed;

  final _host = GlobalKey<ActionHostState>();
  String? _date;

  bool get _saved => widget.contractId != null && !widget.dirty;

  /// «Розрахувати графік»: first commits the text being typed in a field, as
  /// Ctrl+S does.
  Future<String?> _calculate() async {
    final focused = FocusManager.instance.primaryFocus;
    final editing =
        focused?.context?.findAncestorWidgetOfExactType<EditableText>() != null;
    if (focused != null && editing) {
      focused.unfocus();
      await WidgetsBinding.instance.endOfFrame;
    }
    if (!mounted) return null;
    final byContract = _saved;
    final FinanceSchedule schedule;
    try {
      schedule = await buildFinanceSchedule(
        ref.read(rpcProvider),
        contract: byContract ? widget.contractId : null,
        terms: byContract ? null : financeTermsOf(widget.data),
      );
    } on Object catch (e) {
      // Errors in the terms appear on the fields of the card.
      if (mounted) widget.onError(e);
      return null;
    }
    if (!mounted) return null;
    widget.onError(null);
    final create = await showSchedulePreviewDialog(
      context,
      schedule: schedule,
      contract: widget.contractName,
      canCreate: byContract && _create.isAllowed,
    );
    if (create == SchedulePreviewAction.create) return _createSchedule();
    return null;
  }

  /// «Створити графік»: a new «Графік платежів» of the saved contract.
  Future<String?> _createSchedule() async {
    final id = widget.contractId;
    if (!mounted) return null;
    if (id == null || widget.dirty) {
      return withHostKey(context, 'Спершу запишіть договір', AppCommands.save);
    }
    final org = widget.org ?? ref.read(activeOrgIdProvider);
    if (org == null) return 'Оберіть організацію договору';
    // The server builds the contract's schedule: the chosen contract gives the
    // issue date, the repayment method and the preview rows, so nothing is
    // built here.
    final api = ref.read(apiProvider);
    final blank = await api.docNew(financeScheduleDoc, org);
    final doc = await api.docRecalc(
      blank.withHeaderValue('contract', id, repr: widget.contractName),
      changed: const ['contract'],
    );
    if (!mounted) return null;
    await pushPage(
      context,
      AppRoutes.newDocument(financeScheduleDoc),
      extra: doc,
    );
    if (mounted) ref.invalidate(financeContractStateProvider);
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final String date = _date ?? ref.watch(businessTodayProvider);
    final id = widget.contractId;
    // «Створити графік» requires the «Створення» right on «Графік платежів»;
    // the preview offers it under the same condition.
    final create = _create = createDocumentPermit(ref, financeScheduleDoc);
    final panel = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: DsPage.toolbar,
          child: ActionBar(
            trailing: [
              if (id != null)
                SizedBox(
                  width: 170,
                  child: FieldEditor(
                    key: const ValueKey('finance-date'),
                    meta: const FieldMeta(
                      name: 'date',
                      label: 'Стан на дату',
                      kind: FieldKind.date,
                    ),
                    value: date,
                    onChanged: (v, _, {required commit}) {
                      if (v != null && commit) {
                        setState(() => _date = v.toString());
                      }
                    },
                  ),
                ),
            ],
            children: const [SectionTitle('Фінансові умови'), ActionButtons()],
          ),
        ),
        Expanded(
          child: id == null
              ? Padding(
                  padding: DsPage.body,
                  child: Text(
                    '${withHostKey(context, 'Стан договору з\'явиться після запису', AppCommands.save)}. '
                    'Графік за умовами картки можна розрахувати вже зараз.',
                    key: const Key('finance-state-unsaved'),
                    style: DsText.muted(context),
                  ),
                )
              : FinanceStateView(contract: id, date: date),
        ),
      ],
    );
    // The action host wraps the card's fields too, so F9 «Розрахувати графік»
    // works from any field (a function key acts even in a text field).
    return ActionHost(
      key: _host,
      actions: [
        AppAction(
          id: 'calculate',
          label: 'Розрахувати графік',
          icon: Icons.calculate_outlined,
          shortcut: AppCommands.compute,
          run: _calculate,
        ),
        AppAction(
          id: 'createSchedule',
          label: 'Створити графік',
          icon: Icons.event_note_outlined,
          enabled: create.isAllowed,
          disabledReason: create.reason,
          run: _createSchedule,
        ),
      ],
      child: TabOrder.fieldsFirst(
        SplitPane(
          id: 'contractCard.finance',
          initialSecond: 0.38,
          minFirst: 160,
          minSecond: 150,
          first: widget.fields,
          second: FocusTraversalGroup(child: panel),
        ),
      ),
    );
  }
}

/// «Стан на дату» of a saved financial contract (`finance.contractState.get`).
class FinanceStateView extends ConsumerWidget {
  const FinanceStateView({
    super.key,
    required this.contract,
    required this.date,
  });

  final String contract;
  final String date;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (contract: contract, date: date);
    final scheme = Theme.of(context).colorScheme;
    return AsyncView<FinanceContractState>(
      value: ref.watch(financeContractStateProvider(key)),
      onRetry: () => ref.invalidate(financeContractStateProvider(key)),
      data: (s) {
        final next = s.next;
        final scheduleDoc = s.scheduleDoc;
        return SingleChildScrollView(
          padding: DsPage.body,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              KeyValueList(
                layout: KeyValueLayout.wrap,
                items: [
                  KeyValue(
                    'Залишок основної суми',
                    Fmt.amount(s.principal),
                    key: const Key('finance-principal'),
                    emphasis: true,
                  ),
                  KeyValue(
                    'Поточна частина',
                    Fmt.amount(s.principalCurrent),
                    key: const Key('finance-current'),
                  ),
                  KeyValue(
                    'Довгострокова частина',
                    Fmt.amount(s.principalLongTerm),
                    key: const Key('finance-long-term'),
                  ),
                  KeyValue(
                    'Прострочено',
                    s.overdueSince == null
                        ? Fmt.amount(s.overdue)
                        : '${Fmt.amount(s.overdue)} з '
                              '${Fmt.date(s.overdueSince)}',
                    key: const Key('finance-overdue'),
                    color: s.hasOverdue
                        ? scheme.toneColor(StatusTone.error)
                        : null,
                  ),
                  KeyValue(
                    'Нараховано відсотків',
                    Fmt.amount(s.interestAccrued),
                    key: const Key('finance-interest-accrued'),
                  ),
                  KeyValue(
                    'Відсотки на дату',
                    Fmt.amount(s.interestToDate),
                    key: const Key('finance-interest-to-date'),
                  ),
                  if (s.currency.isNotEmpty) KeyValue('Валюта', s.currency),
                ],
              ),
              const SizedBox(height: DsPage.gap),
              KeyValueList(
                layout: KeyValueLayout.wrap,
                items: [
                  KeyValue(
                    'Наступний платіж',
                    next == null
                        ? 'немає'
                        : '${Fmt.date(next.date)}: ${Fmt.amount(next.total)} '
                              '(основна сума ${Fmt.amount(next.principal)}, '
                              'відсотки ${Fmt.amount(next.interest)})',
                    key: const Key('finance-next'),
                  ),
                  KeyValue(
                    'Графік платежів',
                    s.scheduleDate == null
                        ? 'не створено'
                        : 'діє з ${Fmt.date(s.scheduleDate)}',
                    key: const Key('finance-schedule-ref'),
                  ),
                ],
              ),
              if (scheduleDoc != null) ...[
                const SizedBox(height: DsSpace.md),
                TextButton.icon(
                  key: const Key('finance-open-schedule'),
                  onPressed: () =>
                      unawaited(context.push(AppRoutes.document(scheduleDoc))),
                  icon: const Icon(Icons.open_in_new),
                  label: const Text('Відкрити графік'),
                ),
              ],
            ],
          ),
        );
      },
    );
  }
}
