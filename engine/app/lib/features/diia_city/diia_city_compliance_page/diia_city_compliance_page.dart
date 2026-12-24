import '../../../core/models/server_enums.g.dart';

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/session.dart';
import '../../../core/server_permits.dart';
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
import '../diia_city_compliance_dialog/diia_city_compliance_dialog.dart';
import '../diia_city_tax_debt_dialog/diia_city_tax_debt_dialog.dart';
import '../diia_city_layout.dart';

/// The state of a month of the compliance register.
enum ComplianceState {
  unchecked('не перевірено', StatusTone.neutral, Icons.radio_button_unchecked),

  /// The preliminary assessment of a month not closed yet: the
  /// closing step's calculation on the books as they are now.
  preliminaryMet(
    'попередньо: виконано',
    StatusTone.info,
    Icons.pending_outlined,
  ),
  preliminaryTransition(
    'попередньо: перехідний',
    StatusTone.info,
    Icons.pending_outlined,
  ),
  preliminaryFailed(
    'попередньо: не виконано',
    StatusTone.warning,
    Icons.warning_amber_outlined,
  ),

  /// The requirements of п. 2, 3 ч. 1 are met, but the month is marked with the
  /// tax debt of п. 10 ч. 2 ст. 5 Закону № 1667-IX: the month loses the minimum
  /// ESV but keeps the PDFO of 5 %.
  preliminaryTaxDebt(
    'попередньо: податковий борг',
    StatusTone.warning,
    Icons.warning_amber_outlined,
  ),
  beforeStart('до початку обліку', StatusTone.neutral, Icons.remove),
  met('виконано', StatusTone.success, Icons.check_circle_outline),
  transition('перехідний період', StatusTone.warning, Icons.schedule),
  failed('не виконано', StatusTone.error, Icons.error_outline),
  manualMet('вручну: виконано', StatusTone.info, Icons.edit_note),
  manualFailed('вручну: не виконано', StatusTone.error, Icons.edit_note),
  taxDebt('податковий борг', StatusTone.error, Icons.error_outline);

  const ComplianceState(this.label, this.tone, this.icon);

  final String label;
  final StatusTone tone;
  final IconData icon;

  static ComplianceState of(DiiaCityCompliance c) {
    final state = _ofRequirements(c);
    // A month that keeps the PDFO of 5 % loses the minimum ESV for
    // the tax debt
    if (!c.taxDebt) return state;
    return switch (state) {
      preliminaryMet || preliminaryTransition => preliminaryTaxDebt,
      met || transition || manualMet => taxDebt,
      _ => state,
    };
  }

  /// The state by the requirements of п. 2, 3 ч. 1 ст. 5 alone.
  static ComplianceState _ofRequirements(DiiaCityCompliance c) {
    if (c.assessed) {
      if (c.requirementsMet) return preliminaryMet;
      if (c.headcountOnlyInTransition) return preliminaryTransition;
      return preliminaryFailed;
    }
    if (!c.checked) return c.beforeStart ? beforeStart : unchecked;
    if (c.manual) return c.requirementsMet ? manualMet : manualFailed;
    if (c.requirementsMet) return met;
    if (c.headcountOnlyInTransition) return transition;
    return failed;
  }
}

String _yesNo(bool? v) => v == null ? '' : (v ? 'так' : 'ні');

String _amount(String? v) => v == null ? '' : Fmt.amount(v);

/// «Дія Сіті: відповідність вимогам»: the twelve months of the working year
/// from the register `payroll.diia_city_compliance`. A month not closed yet
/// shows its preliminary assessment, «попередньо», through the working month or
/// the month of the business date, whichever is later. The page shows the euro
/// rate on the 1st, the preferential pay paid and accrued, the average number
/// of specialists, the average pay in euro by the accruals (which decides) and
/// by the payments (for reference), the marks of the two requirements of ст. 5
/// Закону № 1667-IX, the transition period and the surcharges of the closing
/// step. Enter / F2 / Ins open the manual record of a month (data of Мінцифри),
/// Del removes it.
///
/// The year is that of the working period: the indicator «Дія Сіті:
/// відповідність вимогам» opens the year of its oldest month
/// (`/diia-city/compliance?period=2026-01`, the month the shell takes as the
/// working period).
class DiiaCityCompliancePage extends ConsumerWidget {
  const DiiaCityCompliancePage({super.key});

  static const _help = PageHelpTopic('diia-city', anchor: 'регістри');

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final org = ref.watch(activeOrganizationProvider);
    final period = ref.watch(workingPeriodProvider);
    return HelpTopicScope(
      topic: _help,
      child: ActionHost(
        actions: [
          AppAction(
            id: 'limitReport',
            label: 'Річний ліміт доходу спеціалістів',
            icon: Icons.euro_outlined,
            run: () async {
              context.go(
                AppRoutes.report(
                  diiaCityLimitReport,
                  params: {'date': period.toIso},
                  run: true,
                ),
              );
              return null;
            },
          ),
          AppAction(
            id: 'mincifraReport',
            label: 'Звіт для Мінцифри',
            icon: Icons.assignment_outlined,
            run: () async {
              context.go(
                AppRoutes.report(
                  diiaCityAnnualReport,
                  params: {
                    'year': period.year,
                    'kind': DiiaCityAnnualKind.annual.wire,
                  },
                  run: true,
                ),
              );
              return null;
            },
          ),
          AppAction(
            id: 'closing',
            label: 'Закриття місяця',
            icon: Icons.lock_clock_outlined,
            run: () async {
              context.go(AppRoutes.closing);
              return null;
            },
          ),
        ],
        child: PageFrame(
          title: 'Дія Сіті: відповідність вимогам',
          subtitle: '${org.value?.name ?? ''} • ${period.year} рік',
          actions: const [
            ActionButtons(),
            HelpTopicButton(topic: _help, section: 'payroll'),
          ],
          child: AsyncView(
            value: org,
            onRetry: () => ref.invalidate(organizationsProvider),
            data: (o) => o?.id == null
                ? const EmptyState(
                    icon: Icons.domain_disabled_outlined,
                    message: 'Немає організацій. Створіть організацію.',
                  )
                : _ComplianceBody(
                    org: o!.id!,
                    year: period.year,
                    through: _assessedThrough(ref),
                  ),
          ),
        ),
      ),
    );
  }
}

/// The last month assessed preliminarily: the later of the working month and
/// the month of the business date, so the month being worked on now is assessed
/// even when the top bar still shows the previous one.
Period _assessedThrough(WidgetRef ref) {
  final working = ref.watch(workingPeriodProvider);
  final today = DateTime.tryParse(ref.watch(businessTodayProvider));
  if (today == null) return working;
  final current = Period.ofDate(today);
  return current.compareTo(working) > 0 ? current : working;
}

class _ComplianceBody extends ConsumerStatefulWidget {
  const _ComplianceBody({
    required this.org,
    required this.year,
    required this.through,
  });

  final String org;
  final int year;

  /// The months not closed yet through it are assessed preliminarily
  /// ([_assessedThrough]).
  final Period through;

  @override
  ConsumerState<_ComplianceBody> createState() => _ComplianceBodyState();
}

class _ComplianceBodyState extends ConsumerState<_ComplianceBody> {
  final _host = GlobalKey<ActionHostState>();

  DiiaCityCompliance? _selected;

  /// The months the table currently shows.
  List<DiiaCityCompliance> _rows = const [];

  ({String org, int year, Period? through}) get _key =>
      (org: widget.org, year: widget.year, through: widget.through);

  /// The selected month (the first one until the selection moves).
  DiiaCityCompliance? get _current =>
      _rows.where((r) => r.period == _selected?.period).firstOrNull ??
      _rows.firstOrNull;

  Future<String?> _manual(DiiaCityCompliance c) async {
    final saved = await showDiiaCityComplianceDialog(
      context,
      org: widget.org,
      period: c.period,
      record: c,
    );
    if (!saved || !mounted) return null;
    ref.invalidate(diiaCityComplianceProvider(_key));
    showSnack(
      context,
      'Ручний запис за ${c.period.label} збережено',
      tone: StatusTone.success,
    );
    return null;
  }

  Future<String?> _taxDebt(DiiaCityCompliance c) async {
    final saved = await showDiiaCityTaxDebtDialog(
      context,
      org: widget.org,
      period: c.period,
      record: c,
    );
    if (!saved || !mounted) return null;
    ref.invalidate(diiaCityComplianceProvider(_key));
    showSnack(
      context,
      'Позначку податкового боргу за ${c.period.label} збережено',
      tone: StatusTone.success,
    );
    return null;
  }

  Future<String?> _clear(DiiaCityCompliance c) async {
    await ref.read(diiaCityApiProvider).clearCompliance(widget.org, c.period);
    if (mounted) ref.invalidate(diiaCityComplianceProvider(_key));
    return 'Ручний запис за ${c.period.label} знято';
  }

  /// Ins, Enter, F2 edit the manual record of the selected month; Del removes
  /// it. These are keys only, named by the hint under the table. Both write the
  /// manual record (`payroll.diiaCityCompliance.set`), so without the right the
  /// keys give the server's reason.
  List<AppAction> _actions(DiiaCityCompliance? c) {
    final write = methodPermit(ref, diiaCityComplianceSetMethod);
    final writeDebt = methodPermit(ref, diiaCityTaxDebtSetMethod);
    const noMonth = 'Оберіть місяць у таблиці';
    return [
      AppAction(
        id: 'manual',
        label: 'Встановити ознаки вручну',
        shortcut: AppCommands.create,
        enabled: write.isAllowed && c != null,
        disabledReason: write.reason ?? noMonth,
        run: () => _manual(_current!),
      ),
      AppAction(
        id: 'clearManual',
        label: 'Зняти ручний запис за ${c?.period.label ?? ''}',
        shortcut: AppCommands.markDeletion,
        // A month without a manual record has nothing to remove, so the button
        // is disabled and Del says why.
        enabled: write.isAllowed && c != null && c.manual,
        disabledReason:
            write.reason ??
            (c == null
                ? noMonth
                : 'За ${c.period.label} ручного запису немає: дані рахує '
                      'крок закриття'),
        destructive: true,
        confirm:
            'Ознаки вимог знову рахуватиме крок закриття «Перевірка вимог '
            'Дія Сіті». Закрийте місяць повторно, щоб перерахувати '
            'донарахування.',
        run: () => _clear(_current!),
      ),
      // The tax debt of п. 10 ч. 2 ст. 5: the program does not keep the
      // settlements with the budget, so the accountant marks the month.
      AppAction(
        id: 'taxDebt',
        label: 'Податковий борг за ${c?.period.label ?? 'місяць'}',
        icon: Icons.account_balance_outlined,
        enabled: writeDebt.isAllowed && c != null,
        disabledReason: writeDebt.reason ?? noMonth,
        run: () => _taxDebt(_current!),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final months = ref.watch(diiaCityComplianceProvider(_key));
    return AsyncView<List<DiiaCityCompliance>>(
      value: months,
      onRetry: () => ref.invalidate(diiaCityComplianceProvider(_key)),
      data: (rows) {
        _rows = rows;
        final selected = _current;
        return ActionHost(
          key: _host,
          actions: _actions(selected),
          child: diiaTableOverDetails(
            context: context,
            table: GridSheet(child: _table(rows)),
            details: selected == null
                ? const SizedBox.shrink()
                : _MonthDetails(month: selected),
          ),
        );
      },
    );
  }

  Widget _table(List<DiiaCityCompliance> rows) =>
      DenseTable<DiiaCityCompliance>(
        key: const Key('diia-compliance-months'),
        rows: rows,
        autofocus: true,
        rowKey: (c) => c.period.toString(),
        sortPrefsId: 'payroll.diiaCityCompliance.get',
        onSelectionChanged: (_, c) => setState(() => _selected = c),
        onActivate: (_, c) {
          _selected = c;
          unawaited(_host.currentState?.run('manual'));
        },
        // The columns are as wide as their values and whole labels. In a window
        // narrower than the table, the month, the state and the surcharges come
        // first ([GridColumn.essential]) and the rest scrolls (← →); otherwise
        // the surcharges, the result of a month of non-compliance, would be
        // past the edge at 1440×900.
        columns: [
          GridColumn(
            id: 'period',
            role: ColumnRole.date,
            label: 'Місяць',
            essential: true,
            value: (c) => c.period.label,
            sortValue: (c) => c.period.toString(),
          ),
          GridColumn(
            id: 'state',
            role: ColumnRole.status,
            label: 'Стан',
            essential: true,
            value: (c) => ComplianceState.of(c).label,
            builder: (context, c) {
              final s = ComplianceState.of(c);
              return StatusBadge(tone: s.tone, icon: s.icon, label: s.label);
            },
          ),
          GridColumn(
            id: 'avgPayEur',
            role: ColumnRole.amount,
            label: 'За виплатами (довідково), €',
            value: (c) => _amount(c.avgPayEur),
            tooltip: (_) =>
                'Середньомісячна винагорода за виплатами місяця до утримання '
                'податків на кількість осіб, яким їх здійснено (п. 12 ч. 1 '
                'ст. 1 Закону № 1667-IX) — довідково',
          ),
          GridColumn(
            id: 'avgAccruedEur',
            role: ColumnRole.amount,
            label: 'За нарахуваннями, €',
            value: (c) => _amount(c.avgAccruedEur),
            tooltip: (_) =>
                'Середньомісячна винагорода за нарахуваннями місяця на '
                'кількість осіб, яким їх здійснено: за нею оцінюється вимога '
                '1 200 € (практика Мінцифри й ДПС)',
          ),
          GridColumn(
            id: 'specialists',
            role: ColumnRole.amount,
            label: 'Спеціалістів',
            value: (c) =>
                c.specialists == null ? '' : Fmt.decimal(c.specialists),
            tooltip: (_) =>
                'Середньооблікова кількість працівників і гіг-спеціалістів '
                '(Інструкція № 286: хворі входять); з 9 порівнюється у цілих '
                'одиницях — штатні й гіг-спеціалісти округлюються окремо',
          ),
          GridColumn(
            id: 'avgPayOk',
            role: ColumnRole.code,
            label: 'Винагорода',
            value: (c) => _yesNo(c.avgPayOk),
            tooltip: (_) =>
                'Середньомісячна винагорода не менша за еквівалент 1 200 € '
                '(п. 2 ч. 1 ст. 5 Закону № 1667-IX)',
          ),
          GridColumn(
            id: 'headcountOk',
            role: ColumnRole.code,
            label: 'Кількість',
            value: (c) => _yesNo(c.headcountOk),
            tooltip: (_) =>
                'Не менше 9 спеціалістів (п. 3 ч. 1 ст. 5 Закону № 1667-IX)',
          ),
          GridColumn(
            id: 'transition',
            role: ColumnRole.code,
            label: 'Перехідний',
            value: (c) =>
                (c.checked || c.assessed) && c.transition ? 'так' : '',
            tooltip: (_) =>
                'Рік набуття статусу і наступний (пп. 170.14¹.6 ПКУ)',
          ),
          GridColumn(
            id: 'payTotal',
            role: ColumnRole.amount,
            label: 'Виплачено',
            value: (c) => _amount(c.payTotal),
            flex: 2,
            tooltip: (_) =>
                'Пільгові виплати спеціалістам за місяць до утримання податків',
          ),
          GridColumn(
            id: 'accruedTotal',
            role: ColumnRole.amount,
            label: 'Нараховано',
            value: (c) => _amount(c.accruedTotal),
            flex: 2,
            tooltip: (_) =>
                'Пільгові нарахування спеціалістам за місяць (база '
                'донарахування ПДФО)',
          ),
          GridColumn(
            id: 'surcharge',
            role: ColumnRole.amount,
            label: 'Донар. ПДФО',
            essential: true,
            value: (c) => _amount(c.surcharge),
            flex: 2,
            tooltip: (_) => 'Донарахування ПДФО 18 % − 5 % (Дт 949 Кт 641)',
          ),
          GridColumn(
            id: 'esvSurcharge',
            role: ColumnRole.amount,
            label: 'Донар. ЄСВ',
            essential: true,
            value: (c) => _amount(c.esvSurcharge),
            flex: 2,
            tooltip: (_) => 'Донарахування ЄСВ до 22 % з фактичної бази',
          ),
        ],
      );
}

/// The comment of a manual record or the selected month's surcharges per
/// person, and the table's keys.
class _MonthDetails extends ConsumerWidget {
  const _MonthDetails({required this.month});

  final DiiaCityCompliance month;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final lines = <String>[
      if (!month.checked && month.beforeStart)
        '${month.period.label} — до початку обліку '
            '(${Fmt.date(month.accountingStart!)}): у програмі цей місяць не '
            'перевіряється; за потреби встановіть ознаки вручну.'
      else if (month.assessed)
        '${month.period.label}: попередня оцінка за даними обліку зараз — '
            'місяць ще не закрито, проводок донарахувань немає. Остаточну '
            'оцінку дасть закриття місяця (крок «Перевірка вимог Дія Сіті»).'
      else if (!month.checked)
        '${month.period.label}: не перевірено — закрийте місяць (крок '
            '«Перевірка вимог Дія Сіті») або встановіть ознаки вручну.',
      if (month.eurRate != null)
        'Курс євро НБУ на ${Fmt.date(month.period.fromIso)}: '
            '${Fmt.rate(month.eurRate!)}',
      if (month.manual)
        '${month.period.label}: ознаки встановлено вручну. Підстава: '
            '${month.comment}',
      if (month.taxDebt)
        '${month.period.label}: позначено податковий борг понад 10 '
            'мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 '
            'Закону № 1667-IX) — мінімальний страховий внесок не '
            'застосовується, ЄСВ спеціалістів з фактичної бази; ставка ПДФО '
            '5 % лишається. Підстава: ${month.taxDebtComment}',
      if (month.avgPayOk == true && month.avgPaidOk == false)
        '${month.period.label}: вимогу 1 200 € виконано за нарахуваннями; '
            'за виплатами місяця — ні (довідково).',
      if (month.avgPayOk == false && month.avgPaidOk == true)
        '${month.period.label}: за виплатами місяця вимогу 1 200 € '
            'виконано (довідково), але за нарахуваннями — ні: вимогу не '
            'виконано.',
      if (month.headcountOnlyInTransition)
        'Кількість спеціалістів менша за встановлену — у перехідний період '
            'наслідків не має (пп. 170.14¹.6 ПКУ).',
      // Shows the preliminary assessment's warnings: what the closing step
      // would say now and what the books still lack.
      ...month.warnings,
      ...month.missing,
      for (final p in month.persons)
        if (p.surcharge != '0' || p.esvSurcharge != '0')
          '${p.employeeName ?? p.employee}: '
              'база ${Fmt.amount(p.base)}, ПДФО ${Fmt.amount(p.surcharge)}, '
              'ЄСВ ${Fmt.amount(p.esvSurcharge)}',
    ];
    return Padding(
      key: const Key('diia-compliance-details'),
      padding: DsPage.body,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final l in lines) Text(l, style: DsText.caption(context)),
          // «Встановити ознаки вручну» and «Зняти ручний запис» as buttons:
          // a finger has no Enter, F2, Ins or Del
          const Padding(
            padding: EdgeInsets.symmetric(vertical: DsSpace.sm),
            child: ActionButtons(),
          ),
          Text(
            AppCommands.byInput(
              context,
              keys:
                  'Enter, F2 або ${AppCommands.createKey} — встановити ознаки вручну (дані '
                  'Мінцифри); Del — зняти ручний запис; податковий борг — '
                  'кнопка «Податковий борг» (Tab)',
              touch:
                  'Кнопки вище — встановити ознаки вручну (дані Мінцифри), '
                  'зняти ручний запис і позначити податковий борг',
            ),
            style: DsText.muted(context),
          ),
        ],
      ),
    );
  }
}
