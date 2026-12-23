// «Відпустки» of «Особова справа»: the balances by working year and
// «Оформити відпустку».
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../shell/routes.dart';
import '../hr_api.dart';

typedef _VacationLine = ({WorkYear year, VacationKindBalance kind});

/// «Відпустки»: the balance totals, the working years by kind and «Оформити
/// відпустку», a new vacation for the employee.
class PersonalFileVacationsTab extends ConsumerWidget {
  const PersonalFileVacationsTab({
    super.key,
    required this.org,
    required this.employee,
    required this.card,
  });

  final String org;
  final String employee;
  final PersonalCard card;

  /// «Оформити відпустку»: the form of a new vacation of the employee; the
  /// action ends when the form opens.
  Future<String?> _newVacation(BuildContext context, WidgetRef ref) async {
    final api = ref.read(apiProvider);
    final blank = await api.docNew(
      HrCodes.vacation,
      org,
      date: ref.read(businessTodayProvider),
    );
    // The server derives what the values imply (no-local-doc-build).
    final doc = await api.docRecalc(
      blank.withHeaderValue('employee', employee, repr: card.name),
    );
    if (context.mounted) {
      unawaited(
        context.push(AppRoutes.newDocument(HrCodes.vacation), extra: doc),
      );
    }
    return null;
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final v = card.vacations;
    final lines = <_VacationLine>[
      for (final y in v.workYears.reversed)
        for (final k in y.kinds) (year: y, kind: k),
    ];
    // «Створення» of a vacation.
    final create = createDocumentPermit(ref, HrCodes.vacation);
    return ActionHost(
      actions: [
        AppAction(
          id: 'newVacation',
          label: 'Оформити відпустку',
          icon: Icons.beach_access_outlined,
          primary: true,
          enabled: create.isAllowed,
          disabledReason: create.reason,
          run: () => _newVacation(context, ref),
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: DsPage.toolbar,
            child: Row(
              children: [
                Expanded(
                  child: Wrap(
                    spacing: DsSpace.xl,
                    children: [
                      for (final t in v.totals)
                        Text(
                          '${t.kindLabel}: залишок ${hoursLabel(t.balance)} дн.'
                          '${hrNum(t.deferredMartial) > 0 ? ', відкладено ${hoursLabel(t.deferredMartial)}' : ''}'
                          '${hrNum(t.advance) > 0 ? ', авансом ${hoursLabel(t.advance)}' : ''}',
                          key: ValueKey('vacation-total-${t.kind}'),
                          style: DsText.strong(context),
                        ),
                      if (v.totals.isEmpty)
                        Text(
                          'Прав на відпустку на дату немає',
                          style: DsText.muted(context),
                        ),
                    ],
                  ),
                ),
                const ActionButtons(),
              ],
            ),
          ),
          Expanded(
            child: DenseTable<_VacationLine>(
              semanticsId: 'hr.personalFile.vacations',
              key: const Key('personal-file-vacations-table'),
              rows: lines,
              emptyText: 'Робочих років немає',
              columns: [
                GridColumn(
                  id: 'year',
                  label: 'Робочий рік',
                  value: (l) =>
                      '${Fmt.date(l.year.from)} – ${Fmt.date(l.year.to)}',
                  sortValue: (l) => l.year.from,
                ),
                GridColumn(
                  id: 'kind',
                  label: 'Вид',
                  value: (l) => l.kind.kindLabel,
                  flex: 3,
                ),
                for (final (id, label, get)
                    in <
                      (String, String, String? Function(VacationKindBalance))
                    >[
                      ('entitled', 'Належить', (k) => k.entitled),
                      ('accrued', 'Нараховано', (k) => k.accrued),
                      ('opening', 'Введено', (k) => k.opening),
                      ('used', 'Використано', (k) => k.used),
                      ('compensated', 'Компенсовано', (k) => k.compensated),
                      (
                        'deferredMartial',
                        'Відкладено',
                        (k) => k.deferredMartial,
                      ),
                      ('balance', 'Залишок', (k) => k.balance),
                    ])
                  GridColumn(
                    id: id,
                    role: ColumnRole.amount,
                    label: label,
                    value: (l) => hoursLabel(get(l.kind)),
                  ),
                GridColumn(
                  id: 'excluded',
                  role: ColumnRole.amount,
                  label: 'Не зарах. днів',
                  value: (l) =>
                      l.year.excluded == 0 ? '' : '${l.year.excluded}',
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
