part of 'statements_page.dart';

// --- package and approval ------------------------------------------------------

/// Confirms and approves the statements of [org] for the period ending [to]; a
/// repeated approval ([again]) asks for the reason. Returns the reason once
/// approved (empty for the first approval), or `null` if cancelled.
Future<String?> _showApproveDialog(
  BuildContext context,
  WidgetRef ref, {
  required String org,
  required String to,
  required bool again,
}) => showAppDialog<String>(
  context,
  builder: (_) => FormDialog<String>(
    id: 'statements-approve',
    title: again
        ? 'Затвердити звітність повторно'
        : 'Затвердити фінансову звітність',
    saveLabel: 'Затвердити',
    message:
        'Буде збережено знімок форм за ${statementPeriodLabel(to)} '
        '(точні й подані значення). Якщо дані періоду зміняться, знімок '
        'буде позначено «Дані змінилися після затвердження».',
    fields: [
      if (again)
        const FieldMeta(
          name: 'reason',
          label: 'Причина повторного затвердження',
          kind: FieldKind.string,
          required: true,
        ),
    ],
    save: (values) async {
      final reason = '${values['reason'] ?? ''}'.trim();
      await ref.read(statementsApiProvider).approve(org, to, reason: reason);
      return reason;
    },
  ),
);

class _PackageTab extends ConsumerWidget {
  const _PackageTab({required this.org, required this.package});

  final String org;
  final StatementsPackage package;

  StatementsPackage get p => package;

  Future<String?> _approve(BuildContext context, WidgetRef ref) async {
    final session = _session(context);
    final done = await _showApproveDialog(
      context,
      ref,
      org: org,
      to: p.to,
      again: p.snapshot != null,
    );
    if (done == null) return null;
    _refreshPackage(session, org, p.to);
    session.invalidate(statementRunsProvider((org: org, year: p.year)));
    return 'Фінансову звітність за ${statementPeriodLabel(p.to)} затверджено';
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final snapshot = p.snapshot;
    final failed = [
      for (final c in p.controls)
        if (!c.ok) c,
    ];
    final diagnostics = [
      ...p.diagnostics,
      for (final f in p.forms) ...f.diagnostics,
    ];
    return ListView(
      padding: DsPage.body,
      children: [
        TitledCard(
          key: const Key('statements-framework'),
          title: 'Склад звітності: ${frameworkLabel(p.framework)}',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                snapshot == null
                    ? 'Звітність за ${statementPeriodLabel(p.to)} ще не '
                          'затверджено'
                    : '${snapshot.status.label}: '
                          '${Fmt.dateTime(snapshot.createdAt)}'
                          '${snapshot.reason.isEmpty ? '' : ' — ${snapshot.reason}'}',
                key: const Key('statements-snapshot'),
              ),
              const SizedBox(height: 10),
              if (p.blocking.isNotEmpty) ...[
                Text(
                  'Затвердження неможливе, доки не виправлено:',
                  style: TextStyle(
                    color: scheme.error,
                    fontWeight: DsFontWeight.strong,
                  ),
                ),
                for (final b in p.blocking)
                  Text('• $b', style: TextStyle(color: scheme.error)),
                const SizedBox(height: 10),
              ],
              ActionHost(
                actions: [
                  AppAction(
                    id: 'approve',
                    label: snapshot == null
                        ? 'Затвердити звітність'
                        : 'Затвердити повторно',
                    icon: Icons.verified_outlined,
                    primary: true,
                    enabled: p.approvable,
                    disabledReason: p.blocking.isEmpty
                        ? null
                        : 'Затвердження неможливе, доки не виправлено '
                              'помилки',
                    run: () => _approve(context, ref),
                  ),
                ],
                child: const ActionButtons(),
              ),
            ],
          ),
        ),
        const SizedBox(height: DsPage.gap),
        const SectionTitle('Форми'),
        for (final f in p.forms)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.sm),
            child: _FormCard(form: f),
          ),
        const SizedBox(height: DsPage.gap),
        const SectionTitle('Контрольні співвідношення між формами'),
        const SizedBox(height: 4),
        if (p.controls.isEmpty)
          const Text('Контролів для цього складу звітності немає.')
        else ...[
          Text(
            failed.isEmpty
                ? 'Усі ${p.controls.length} виконано'
                : 'Не виконано: ${failed.length} з ${p.controls.length}',
            key: const Key('statements-controls'),
          ),
          for (final c in p.controls)
            ListTile(
              dense: true,
              contentPadding: EdgeInsets.zero,
              leading: Icon(
                c.ok ? Icons.check_circle_outline : Icons.error_outline,
                color: c.ok
                    ? scheme.primary
                    : (c.severity == StatementsControlSeverity.error
                          ? scheme.error
                          : scheme.tertiary),
              ),
              title: Text(c.label),
              subtitle: c.ok || c.message.isEmpty ? null : Text(c.message),
            ),
        ],
        const SizedBox(height: DsPage.gap),
        const SectionTitle('Діагностика'),
        DiagnosticList(
          diagnostics: diagnostics,
          period: Period.tryParse(p.to.substring(0, 7)),
          shrinkWrap: true,
        ),
      ],
    );
  }
}

/// A form with its lines (presented values, in the unit of the form).
class _FormCard extends StatelessWidget {
  const _FormCard({required this.form});

  final StatementForm form;

  @override
  Widget build(BuildContext context) {
    final errors = form.diagnostics
        .where((d) => d.severity == DiagnosticSeverity.error)
        .length;
    return TitledCard.expandable(
      key: Key('statements-form-${form.form}'),
      title: form.display,
      subtitle: [
        if (form.edition.isNotEmpty) 'видання ${form.edition}',
        if (form.unit.isNotEmpty) form.unit,
        if (errors > 0) 'помилок: $errors',
      ].join(' · '),
      child: form.lines.isEmpty
          ? const Text('Форма має таблиці — див. друковану форму і XML.')
          : _statementTable(
              fixed:
                  _codeWidth.value + _amountWidth.value * form.columns.length,
              SimpleTable(
                columns: [
                  const SimpleColumn('Стаття'),
                  const SimpleColumn('Код', width: _codeWidth),
                  for (final c in form.columns)
                    SimpleColumn(c.label, width: _amountWidth, numeric: true),
                ],
                rows: [
                  for (final l in form.lines)
                    [
                      SimpleCell(l.label, indent: l.level),
                      SimpleCell(l.code),
                      for (final c in form.columns)
                        SimpleCell(l.presented[c.key] ?? ''),
                    ],
                ],
              ),
            ),
    );
  }
}

/// Columns of the statement tables: the line code and an amount.
const _codeWidth = FixedColumnWidth(60);
const _amountWidth = FixedColumnWidth(130);
