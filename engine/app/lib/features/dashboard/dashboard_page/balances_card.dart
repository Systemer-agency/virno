import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../shell/routes.dart';
import '../dashboard_data.dart';

// --- key balances --------------------------------------------------------------

class DashboardBalancesCard extends ConsumerStatefulWidget {
  const DashboardBalancesCard({
    super.key,
    required this.dashKey,
    this.fop = false,
  });

  final DashboardKey dashKey;

  /// A ФОП: no account numbers in the labels.
  final bool fop;

  @override
  ConsumerState<DashboardBalancesCard> createState() =>
      _DashboardBalancesCardState();
}

class _DashboardBalancesCardState extends ConsumerState<DashboardBalancesCard> {
  DashboardKey get dashKey => widget.dashKey;
  bool get fop => widget.fop;

  @override
  void initState() {
    super.initState();
    // When reopened with the figures kept for the session, asks once more
    // (conditionally), so the user's own postings from a form show immediately.
    final provider = keyBalancesProvider(widget.dashKey);
    if (ref.read(provider.exists) && ref.read(provider).hasValue) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(ref.read(provider.notifier).refresh());
      });
    }
  }

  String _label(String text, String account) => fop ? text : '$text ($account)';

  /// [byCounterparty]: «Деталізація 1» = «Контрагенти» (the first subconto
  /// of 36, 63, 681, 371).
  void _drill(
    BuildContext context,
    String account, {
    bool byCounterparty = false,
  }) {
    context.go(
      AppRoutes.report(
        'trial_balance',
        params: {
          'from': dashKey.period.fromIso,
          'to': dashKey.period.toIso,
          'account': account,
          if (byCounterparty) 'detail1': 'counterparty',
        },
        run: true,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final balances = ref.watch(keyBalancesProvider(dashKey));
    return TitledCard(
      key: const Key('dash-balances'),
      title: 'Ключові залишки на ${Fmt.date(dashKey.period.toIso)}',
      icon: Icons.account_balance_wallet_outlined,
      child: CompactAsync<KeyBalances>(
        value: balances,
        minHeight: 80,
        onRetry: () => ref.invalidate(keyBalancesProvider(dashKey)),
        data: (b) {
          final tiles = [
            _BalanceTile(
              key: const Key('balance-money'),
              title: 'Грошові кошти',
              amount: b.money,
              lines: [
                _BalanceLine(
                  _label('Каса', KeyAccounts.cash),
                  b[KeyAccounts.cash]?.debit,
                  () => _drill(context, KeyAccounts.cash),
                ),
                _BalanceLine(
                  _label('Рахунки в банках', KeyAccounts.bank),
                  b[KeyAccounts.bank]?.debit,
                  () => _drill(context, KeyAccounts.bank),
                ),
              ],
            ),
            _BalanceTile(
              key: const Key('balance-receivables'),
              title: _label('Заборгованість покупців', KeyAccounts.customers),
              amount: b[KeyAccounts.customers]?.debit,
              onTap: () =>
                  _drill(context, KeyAccounts.customers, byCounterparty: true),
              lines: [
                _BalanceLine(
                  _label('Аванси отримані', KeyAccounts.advancesReceived),
                  b[KeyAccounts.advancesReceived]?.credit,
                  () => _drill(
                    context,
                    KeyAccounts.advancesReceived,
                    byCounterparty: true,
                  ),
                ),
              ],
            ),
            _BalanceTile(
              key: const Key('balance-payables'),
              title: _label(
                'Заборгованість постачальникам',
                KeyAccounts.suppliers,
              ),
              amount: b[KeyAccounts.suppliers]?.credit,
              onTap: () =>
                  _drill(context, KeyAccounts.suppliers, byCounterparty: true),
              lines: [
                _BalanceLine(
                  _label('Аванси видані', KeyAccounts.advancesIssued),
                  b[KeyAccounts.advancesIssued]?.debit,
                  () => _drill(
                    context,
                    KeyAccounts.advancesIssued,
                    byCounterparty: true,
                  ),
                ),
              ],
            ),
          ];
          return LayoutBuilder(
            builder: (context, c) => c.maxWidth < 700
                ? Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final t in tiles)
                        Padding(
                          padding: const EdgeInsets.only(bottom: 8),
                          child: t,
                        ),
                    ],
                  )
                : Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      for (var i = 0; i < tiles.length; i++) ...[
                        if (i > 0) const SizedBox(width: 12),
                        Expanded(child: tiles[i]),
                      ],
                    ],
                  ),
          );
        },
      ),
    );
  }
}

class _BalanceLine {
  const _BalanceLine(this.label, this.amount, this.onTap);

  final String label;

  /// A decimal from the server; `null` if not given.
  final String? amount;
  final VoidCallback onTap;
}

class _BalanceTile extends StatelessWidget {
  const _BalanceTile({
    super.key,
    required this.title,
    required this.amount,
    required this.lines,
    this.onTap,
  });

  final String title;

  /// A decimal from the server; `null` if not given.
  final String? amount;
  final List<_BalanceLine> lines;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final value = amount;
    final main = Text(
      value == null ? '—' : '${Fmt.amount(value)} грн',
      key: const Key('balance-amount'),
      style: theme.textTheme.headlineSmall?.copyWith(
        fontWeight: DsFontWeight.strong,
        fontFeatures: AppTheme.tabularFigures,
        color: onTap != null ? scheme.primary : null,
      ),
    );
    return Container(
      padding: const EdgeInsets.all(10),
      decoration: BoxDecoration(
        color: scheme.surfaceContainerLow,
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
        border: Border.all(color: scheme.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(title, style: TextStyle(color: scheme.onSurfaceVariant)),
          const SizedBox(height: 4),
          if (onTap == null)
            main
          else
            Tooltip(
              message: 'Розшифрувати в оборотно-сальдовій відомості',
              child: InkWell(onTap: onTap, child: main),
            ),
          const SizedBox(height: 4),
          for (final l in lines)
            InkWell(
              onTap: l.onTap,
              child: Padding(
                padding: const EdgeInsets.symmetric(vertical: 2),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        l.label,
                        style: TextStyle(
                          color: scheme.onSurfaceVariant,
                          fontSize: DsFontSize.caption,
                        ),
                      ),
                    ),
                    Text(
                      l.amount == null ? '—' : Fmt.amount(l.amount),
                      style: TextStyle(
                        color: scheme.primary,
                        fontSize: DsFontSize.caption,
                        fontFeatures: AppTheme.tabularFigures,
                        decoration: TextDecoration.underline,
                        decorationColor: scheme.primary.withValues(alpha: 0.4),
                      ),
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}
