import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/server_enums.g.dart';
import '../../../core/format/formatters.dart';
import '../../../core/server_permits.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../help/help_link.dart';
import '../diia_city_api.dart';
import '../diia_city_layout.dart';

/// Where the journal of the operations is.
final capitalWithdrawalJournal = AppRoutes.documentJournal(
  type: capitalWithdrawalType,
);

/// A new operation equated to withdrawal of capital.
final newCapitalWithdrawal = AppRoutes.newDocument(capitalWithdrawalType);

/// «Податок на виведений капітал (Дія Сіті)»: the working year's tax by kind of
/// operation (base, used tax of a nonresident, tax), the totals, the reporting
/// period, the deadlines for the return and the payment, and the engine's
/// notes. Enter opens the operations journal, Ins adds an operation (page
/// actions).
class CapitalTaxPage extends ConsumerWidget {
  const CapitalTaxPage({super.key});

  static const _help = PageHelpTopic('profit-tax');

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final org = ref.watch(activeOrganizationProvider);
    final period = ref.watch(workingPeriodProvider);
    // «Нова операція» is «Створити» of the type.
    final create = createDocumentPermit(ref, capitalWithdrawalType);
    return HelpTopicScope(
      topic: _help,
      child: ActionHost(
        actions: [
          AppAction(
            id: 'create',
            label: 'Нова операція',
            icon: Icons.add,
            shortcut: AppCommands.create,
            primary: true,
            enabled: create.isAllowed,
            disabledReason: create.reason,
            run: () async {
              context.go(newCapitalWithdrawal);
              return null;
            },
          ),
          AppAction(
            id: 'journal',
            label: 'Журнал операцій',
            icon: Icons.list_alt_outlined,
            run: () async {
              context.go(capitalWithdrawalJournal);
              return null;
            },
          ),
        ],
        child: PageFrame(
          title: 'Податок на виведений капітал (Дія Сіті)',
          subtitle: '${org.value?.name ?? ''} • ${period.year} рік',
          actions: const [
            ActionButtons(),
            HelpTopicButton(topic: _help, section: 'closing'),
          ],
          child: AsyncView(
            value: org,
            onRetry: () => ref.invalidate(organizationsProvider),
            data: (o) => o?.id == null
                ? const EmptyState(
                    icon: Icons.domain_disabled_outlined,
                    message: 'Немає організацій. Створіть організацію.',
                  )
                : _CapitalTaxBody(org: o!.id!, year: period.year),
          ),
        ),
      ),
    );
  }
}

class _CapitalTaxBody extends ConsumerWidget {
  const _CapitalTaxBody({required this.org, required this.year});

  final String org;
  final int year;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (org: org, year: year);
    final summary = ref.watch(capitalTaxProvider(key));
    return AsyncView<CapitalTaxSummary>(
      value: summary,
      onRetry: () => ref.invalidate(capitalTaxProvider(key)),
      data: (s) => diiaTableOverDetails(
        context: context,
        head: [
          if (!s.special)
            const NoticeBanner(
              key: Key('capital-tax-not-special'),
              tone: StatusTone.info,
              strip: true,
              text:
                  'У цьому році організація не на особливих умовах: податок на '
                  'виведений капітал не нараховується, податок на прибуток — '
                  'за ст. 134 ПКУ. Режим — у картці організації, розділ «Дія Сіті».',
            ),
          ServerNotices(
            key: const Key('capital-tax-notes'),
            s.notes,
            strip: true,
          ),
        ],
        table: GridSheet(
          child: DenseTable<CapitalTaxKind>(
            key: const Key('capital-tax-kinds'),
            rows: s.kinds,
            autofocus: true,
            rowKey: (k) => k.kind,
            sortPrefsId: 'diiaCity.capitalTax',
            emptyText: AppCommands.byInput(
              context,
              keys:
                  'Операцій з виведення капіталу за $year рік '
                  'немає. ${AppCommands.createKey} — нова операція.',
              touch:
                  'Операцій з виведення капіталу за $year рік '
                  'немає. Нова операція — кнопкою «Нова операція».',
            ),
            onActivate: (_, _) => context.go(capitalWithdrawalJournal),
            footer: s.kinds.isEmpty
                ? null
                : GridFooter(
                    key: const Key('capital-tax-total'),
                    children: [
                      Text('Усього: база ${Fmt.amount(s.base)}'),
                      Text('податок нерезидента ${Fmt.amount(s.credit)}'),
                      Text('податок ${Fmt.amount(s.tax)}'),
                    ],
                  ),
            columns: [
              GridColumn(
                id: 'label',
                label: 'Вид операції',
                value: (k) => k.label,
                flex: 4,
              ),
              GridColumn(
                id: 'base',
                role: ColumnRole.amount,
                label: 'База',
                value: (k) => Fmt.amount(k.base),
              ),
              GridColumn(
                id: 'credit',
                role: ColumnRole.amount,
                label: 'Податок нерезидента',
                value: (k) => Fmt.amount(k.credit),
                tooltip: (_) =>
                    'Використаний податок на доходи нерезидента (п. 141.4 '
                    'ПКУ, графа 5 додатка ДІЯ)',
              ),
              GridColumn(
                id: 'tax',
                role: ColumnRole.amount,
                label: 'Податок',
                value: (k) => Fmt.amount(k.tax),
              ),
            ],
          ),
        ),
        details: Padding(
          key: const Key('capital-tax-deadlines'),
          padding: DsPage.body,
          child: KeyValueList(
            items: [
              KeyValue('Звітний період', switch (s.period) {
                ClosingTaxPeriod.quarter => 'квартал',
                ClosingTaxPeriod.year || null => 'рік',
              }),
              if (s.periodEnd != null)
                KeyValue('Кінець періоду', Fmt.date(s.periodEnd!)),
              if (s.lossOfStatusEnd != null)
                KeyValue(
                  'Втрата статусу: кінець кварталу',
                  Fmt.date(s.lossOfStatusEnd!),
                ),
              if (s.filingDeadline != null)
                KeyValue(
                  'Подати декларацію (додаток ДІЯ)',
                  'до ${Fmt.date(s.filingDeadline!)}',
                ),
              if (s.paymentDeadline != null)
                KeyValue('Сплатити', 'до ${Fmt.date(s.paymentDeadline!)}'),
            ],
          ),
        ),
      ),
    );
  }
}
