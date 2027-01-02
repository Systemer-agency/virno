import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../vat_api.dart';
import '../vat_models.dart';

/// Registration limit on the electronic VAT administration account (СЕА ПДВ).
class SeaBalanceView extends ConsumerStatefulWidget {
  const SeaBalanceView({super.key, required this.org, required this.period});

  final String org;
  final Period period;

  @override
  ConsumerState<SeaBalanceView> createState() => _SeaBalanceViewState();
}

class _SeaBalanceViewState extends ConsumerState<SeaBalanceView> {
  /// Date chosen by the user; the end of the working period by default.
  String? _date;

  String get _effectiveDate => _date ?? widget.period.toIso;

  @override
  void didUpdateWidget(SeaBalanceView old) {
    super.didUpdateWidget(old);
    if (old.period != widget.period) _date = null;
  }

  ({String org, String date}) get _key =>
      (org: widget.org, date: _effectiveDate);

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(seaBalanceProvider(_key));
    final theme = Theme.of(context);
    return ListView(
      padding: DsPage.body,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            SizedBox(
              width: 170,
              child: FieldEditor(
                key: ValueKey('sea-date:${widget.period}'),
                meta: const FieldMeta(
                  name: 'date',
                  label: 'На дату',
                  kind: FieldKind.date,
                ),
                value: _effectiveDate,
                onChanged: (v, _, {required commit}) {
                  if (v == null || !commit) return;
                  setState(() => _date = v.toString());
                },
              ),
            ),
            const SizedBox(width: 8),
            ToolbarIconButton(
              tooltip: 'Оновити',
              icon: DsIcons.refresh,
              onPressed: () => ref.invalidate(seaBalanceProvider(_key)),
            ),
          ],
        ),
        const SizedBox(height: 16),
        AsyncView<SeaBalance>(
          value: value,
          compact: true,
          onRetry: () => ref.invalidate(seaBalanceProvider(_key)),
          data: (sea) => Align(
            alignment: Alignment.topLeft,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640),
              child: DsCard(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: _SeaBreakdown(sea: sea, date: _effectiveDate),
                ),
              ),
            ),
          ),
        ),
        const SizedBox(height: 12),
        Text(
          'Сума, на яку можна зареєструвати ПН/РК (ΣНакл), за п. 200¹.3 ПКУ: '
          'ПДВ із зареєстрованих отриманих ПН і митних декларацій плюс '
          'поповнення рахунку мінус ПДВ із зареєстрованих виданих ПН.',
          style: theme.textTheme.bodySmall,
        ),
      ],
    );
  }
}

class _SeaBreakdown extends StatelessWidget {
  const _SeaBreakdown({required this.sea, required this.date});

  final SeaBalance sea;
  final String date;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final balance = Decimal.parse(sea.balance);
    final exhausted = balance <= Decimal.zero;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SectionTitle('Ліміт реєстрації на ${Fmt.date(date)}'),
        const SizedBox(height: 8),
        Text(
          '${Fmt.amount(sea.balance)} грн',
          key: const Key('sea-balance'),
          style: theme.textTheme.headlineSmall?.copyWith(
            fontWeight: DsFontWeight.strong,
            color: exhausted ? scheme.error : scheme.posted,
            fontFeatures: AppTheme.tabularFigures,
          ),
        ),
        const SizedBox(height: 12),
        KeyValueList(
          numeric: true,
          // Shows the components the server returns; the opening ΣНакл,
          // ΣОвердрафт, ΣВідшкод and ΣПеревищ only when they are not zero.
          items: [
            if (Fmt.signOf(sea.opening) != 0)
              KeyValue(
                'ΣНакл на дату залишків (з електронного кабінету)',
                Fmt.amount(sea.opening),
                sign: '+',
              ),
            KeyValue(
              'Зареєстровані отримані ПН/РК',
              Fmt.amount(sea.incoming),
              sign: '+',
            ),
            KeyValue(
              'Митні декларації (ПДВ на митниці)',
              Fmt.amount(sea.customs),
              sign: '+',
            ),
            KeyValue(
              'Поповнення рахунку СЕА ПДВ',
              Fmt.amount(sea.topups),
              sign: '+',
            ),
            if (Fmt.signOf(sea.overdraft) != 0)
              KeyValue(
                'ΣОвердрафт (середньомісячний сплачений ПДВ)',
                Fmt.amount(sea.overdraft),
                sign: '+',
              ),
            KeyValue(
              'Зареєстровані видані ПН/РК',
              Fmt.amount(sea.outgoing),
              sign: '−',
            ),
            if (Fmt.signOf(sea.refund) != 0)
              KeyValue(
                'Заявлене бюджетне відшкодування (ΣВідшкод)',
                Fmt.amount(sea.refund),
                sign: '−',
              ),
            if (Fmt.signOf(sea.excess) != 0)
              KeyValue(
                'Незареєстровані ПН задекларованих періодів (ΣПеревищ)',
                Fmt.amount(sea.excess),
                sign: '−',
              ),
          ],
        ),
        const Divider(height: 16),
        KeyValueList(
          numeric: true,
          items: [
            KeyValue(
              'ΣНакл',
              Fmt.amount(sea.balance),
              sign: '=',
              emphasis: true,
            ),
          ],
        ),
        if (exhausted) ...[
          const SizedBox(height: 8),
          Text(
            'Ліміт реєстрації вичерпано: щоб зареєструвати нові ПН, поповніть '
            'рахунок СЕА ПДВ («Списання з банківського рахунку», вид «Поповнення СЕА ПДВ»).',
            key: const Key('sea-exhausted'),
            style: TextStyle(
              color: scheme.error,
              fontWeight: DsFontWeight.strong,
            ),
          ),
        ],
      ],
    );
  }
}
