part of 'statements_page.dart';

// --- history -------------------------------------------------------------------

class _HistoryTab extends ConsumerWidget {
  const _HistoryTab({required this.org, required this.year});

  final String org;
  final int year;

  Future<String?> _setStatus(
    WidgetRef ref,
    StatementRun run,
    StatementsApprovalStatus status,
  ) async {
    final session = _session(ref.context);
    await ref.read(statementsApiProvider).setRunStatus(run.id, status);
    session.invalidate(statementRunsProvider((org: org, year: year)));
    return switch (status) {
      StatementsApprovalStatus.filed =>
        'Звітність за ${run.periodLabel} позначено поданою',
      StatementsApprovalStatus.approved => 'Стан «Затверджено» відновлено',
    };
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (org: org, year: year);
    // `statements.approval.setStatus` for the caller
    final mark = methodPermit(ref, StatementsMethods.setStatus);
    return Padding(
      padding: DsPage.body,
      child: ListBuilder<StatementRun>(
        id: 'statements.runs',
        value: ref.watch(statementRunsProvider(key)),
        onRetry: () => ref.invalidate(statementRunsProvider(key)),
        rowKey: (r) => r.id,
        emptyText: 'Затвердженої звітності за $year рік немає',
        actions: (run) => [
          AppAction(
            id: 'filed',
            label: 'Позначити поданою',
            primary: true,
            enabled: mark.isAllowed && run != null && run.canFile,
            disabledReason:
                mark.reason ??
                (run == null
                    ? 'Оберіть затвердження в списку'
                    : 'Поданою позначають затверджену звітність'),
            run: () => _setStatus(ref, run!, StatementsApprovalStatus.filed),
          ),
          AppAction(
            id: 'approved',
            label: 'Повернути стан «Затверджено»',
            enabled: mark.isAllowed && run != null && run.canUnfile,
            disabledReason:
                mark.reason ??
                (run == null
                    ? 'Оберіть затвердження в списку'
                    : 'Звітність не позначено поданою'),
            run: () => _setStatus(ref, run!, StatementsApprovalStatus.approved),
          ),
        ],
        columns: [
          GridColumn(
            id: 'periodLabel',
            role: ColumnRole.date,
            label: 'Період',
            value: (r) => r.periodLabel,
          ),
          GridColumn(
            id: 'forms',
            role: ColumnRole.code,
            label: 'Форми',
            value: (r) => r.forms.join(', '),
          ),
          GridColumn(
            id: 'status',
            label: 'Стан',
            value: (r) => r.status.label,
            flex: 2,
          ),
          GridColumn(
            id: 'createdAt',
            role: ColumnRole.date,
            label: 'Дата затвердження',
            value: (r) => Fmt.dateTime(r.createdAt),
          ),
          GridColumn(
            id: 'reason',
            label: 'Причина',
            value: (r) => r.reason,
            flex: 2,
          ),
        ],
      ),
    );
  }
}
