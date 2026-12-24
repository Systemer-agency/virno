import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../shell/routes.dart';
import '../dashboard_data.dart';
import '../equal_height_row.dart';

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
  /// The height kept for the tiles while the figures load.
  static const double _tileHeight = 128;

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
    return Column(
      key: const Key('dash-balances'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // The tiles are cards of their own: the title stands over them.
        Padding(
          padding: const EdgeInsets.only(bottom: DsSpace.md),
          child: SectionTitle(
            'Ключові залишки на ${Fmt.date(dashKey.period.toIso)}',
          ),
        ),
        CompactAsync<KeyBalances>(
          value: balances,
          minHeight: _tileHeight,
          onRetry: () => ref.invalidate(keyBalancesProvider(dashKey)),
          data: (b) {
            final tiles = [
              _BalanceTile(
                key: const Key('balance-money'),
                title: 'Грошові кошти',
                icon: Icons.account_balance_wallet_outlined,
                accent: true,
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
                icon: Icons.south_west,
                amount: b[KeyAccounts.customers]?.debit,
                onTap: () => _drill(
                  context,
                  KeyAccounts.customers,
                  byCounterparty: true,
                ),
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
                icon: Icons.north_east,
                amount: b[KeyAccounts.suppliers]?.credit,
                onTap: () => _drill(
                  context,
                  KeyAccounts.suppliers,
                  byCounterparty: true,
                ),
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
                            padding: EdgeInsets.only(
                              bottom: t == tiles.last ? 0 : DsPage.gap,
                            ),
                            child: t,
                          ),
                      ],
                    )
                  : EqualHeightRow(gap: DsPage.gap, children: tiles),
            );
          },
        ),
      ],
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

/// A figure of the books as a card: what it is, the amount in large figures and,
/// under a hairline, the lines it is explained by. The money ([accent]) is the
/// one card of the dashboard that stands out.
class _BalanceTile extends StatelessWidget {
  const _BalanceTile({
    super.key,
    required this.title,
    required this.icon,
    required this.amount,
    required this.lines,
    this.accent = false,
    this.onTap,
  });

  final String title;
  final IconData icon;

  /// A decimal from the server; `null` if not given.
  final String? amount;
  final List<_BalanceLine> lines;
  final bool accent;
  final VoidCallback? onTap;

  static const _padding = EdgeInsets.fromLTRB(
    DsSpace.xl,
    DsSpace.lg,
    DsSpace.xl,
    DsSpace.lg,
  );

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final ink = accent ? AccentCard.figureOf(context) : scheme.onSurface;
    final muted = accent
        ? AccentCard.foregroundOf(context)
        : scheme.onSurfaceVariant;
    final value = amount;
    final main = FittedBox(
      fit: BoxFit.scaleDown,
      alignment: AlignmentDirectional.centerStart,
      child: Text(
        value == null ? '—' : '${Fmt.amount(value)} грн',
        key: const Key('balance-amount'),
        maxLines: 1,
        style: DsText.display(context).copyWith(color: ink),
      ),
    );
    final content = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          children: [
            if (accent)
              Icon(icon, size: DsSize.iconMd, color: muted)
            else
              IconMark(icon),
            const SizedBox(width: DsSpace.md),
            Expanded(
              child: Text(title, style: TextStyle(color: muted)),
            ),
          ],
        ),
        const SizedBox(height: DsSpace.md),
        if (onTap == null)
          main
        else
          Tooltip(
            message: 'Розшифрувати в оборотно-сальдовій відомості',
            child: InkWell(
              onTap: onTap,
              borderRadius: BorderRadius.circular(DsRadius.keyCap),
              child: main,
            ),
          ),
        const SizedBox(height: DsSpace.md),
        for (final l in lines)
          InkWell(
            onTap: l.onTap,
            borderRadius: BorderRadius.circular(DsRadius.keyCap),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: DsSpace.xs),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      l.label,
                      style: DsText.caption(context).copyWith(color: muted),
                    ),
                  ),
                  Text(
                    l.amount == null ? '—' : Fmt.amount(l.amount),
                    style: DsText.caption(context).copyWith(
                      color: accent ? ink : scheme.primary,
                      fontWeight: DsFontWeight.medium,
                      fontFeatures: DsFont.tabularFigures,
                    ),
                  ),
                  const SizedBox(width: DsSpace.xs),
                  Icon(Icons.chevron_right, size: DsSize.iconSm, color: muted),
                ],
              ),
            ),
          ),
      ],
    );
    return accent
        // The ink of a press shows on the card, not under its paint.
        ? AccentCard(
            padding: EdgeInsets.zero,
            child: Material(
              type: MaterialType.transparency,
              child: Padding(padding: _padding, child: content),
            ),
          )
        : Card(
            margin: EdgeInsets.zero,
            clipBehavior: Clip.antiAlias,
            child: Padding(padding: _padding, child: content),
          );
  }
}
