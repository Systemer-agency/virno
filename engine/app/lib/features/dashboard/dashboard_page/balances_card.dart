import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/ds/ds.dart';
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
  /// The height kept for the tiles while the figures load.
  static const double _tileHeight = 132;

  /// The width from which the three figures stand side by side.
  static const double _rowFrom = 760;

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
        Padding(
          padding: const EdgeInsets.only(bottom: DsSpace.md),
          child: ConstrainedBox(
            constraints: const BoxConstraints(
              minHeight: TitledCard.titleMinHeight,
            ),
            child: Align(
              alignment: AlignmentDirectional.centerStart,
              child: SectionTitle(
                'Ключові залишки на ${Fmt.date(dashKey.period.toIso)}',
              ),
            ),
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
                icon: DsIcons.wallet,
                main: true,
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
                icon: DsIcons.tag,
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
                icon: DsIcons.basket,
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
              builder: (context, box) {
                if (box.maxWidth < _rowFrom) {
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: DsPage.gap,
                    children: tiles,
                  );
                }
                return IntrinsicHeight(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: DsPage.gap,
                    children: [for (final t in tiles) Expanded(child: t)],
                  ),
                );
              },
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

/// A figure of the books as a tile: what it is, the amount in large figures, and
/// under it the lines it is explained by, their amounts in one column. The money
/// ([main]) is the tile of ink, the first thing the eye finds on the page.
class _BalanceTile extends StatelessWidget {
  const _BalanceTile({
    super.key,
    required this.title,
    required this.icon,
    required this.amount,
    required this.lines,
    this.main = false,
    this.onTap,
  });

  final String title;
  final IconData icon;

  /// A decimal from the server; `null` if not given.
  final String? amount;
  final List<_BalanceLine> lines;
  final bool main;
  final VoidCallback? onTap;

  static const _sides = EdgeInsets.symmetric(horizontal: DsSpace.xl);

  @override
  Widget build(BuildContext context) {
    final value = amount;
    final scheme = Theme.of(context).colorScheme;
    final colors = DsColors.of(context);
    // The tile of ink takes the colours of the button of ink, in every theme.
    final ink = main ? scheme.onPrimary : scheme.onSurface;
    final quiet = main ? ink : scheme.onSurfaceVariant;
    final figure = Text(
      value == null ? '—' : '${Fmt.amount(value)} грн',
      key: const Key('balance-amount'),
      maxLines: 1,
      style: (main ? DsText.display(context) : DsText.headline(context))
          .copyWith(color: ink, fontFeatures: DsFont.tabularFigures),
    );
    Widget head = Padding(
      padding: const EdgeInsets.fromLTRB(
        DsSpace.xl,
        DsSpace.lg,
        DsSpace.xl,
        DsSpace.sm,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              DuoIcon(
                icon,
                size: DsSize.iconTitle,
                color: ink,
                light: main ? _light(scheme, colors) : null,
              ),
              const SizedBox(width: DsSpace.md),
              Expanded(
                child: Text(
                  title,
                  style: DsText.strong(context).copyWith(color: ink),
                ),
              ),
            ],
          ),
          const SizedBox(height: DsSpace.xs),
          // The figures of a row of tiles stand on one line.
          SizedBox(
            height: _figureHeight(context),
            child: FittedBox(
              fit: BoxFit.scaleDown,
              alignment: AlignmentDirectional.centerStart,
              child: figure,
            ),
          ),
        ],
      ),
    );
    if (onTap case final open?) {
      head = Tooltip(
        message: 'Розшифрувати в оборотно-сальдовій відомості',
        child: InkCell(onTap: open, color: ink, child: head),
      );
    }
    return DsCard(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      color: main ? scheme.primary : null,
      shape: main
          ? RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(
                DsShape.of(context).radiusCard,
              ),
            )
          : null,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          head,
          for (final l in lines)
            InkCell(
              onTap: l.onTap,
              color: ink,
              child: Padding(
                padding: _sides.add(
                  const EdgeInsets.symmetric(vertical: DsSpace.xs),
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        l.label,
                        style: DsText.muted(context).copyWith(color: quiet),
                      ),
                    ),
                    Text(
                      l.amount == null ? '—' : Fmt.amount(l.amount),
                      style: DsText.body(context).tabular.copyWith(
                        color: ink,
                        decoration: TextDecoration.underline,
                        decorationColor: main ? ink : scheme.outline,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          const SizedBox(height: DsSpace.md),
        ],
      ),
    );
  }

  /// The light of an icon on the tile of ink: that of the panel where the tile is
  /// dark, that of a sheet where it is light (the dark theme).
  static Color _light(ColorScheme scheme, DsColors colors) =>
      ThemeData.estimateBrightnessForColor(scheme.primary) == Brightness.dark
      ? colors.navIconLight
      : DsColors.virno.iconLight;

  static double _figureHeight(BuildContext context) =>
      MediaQuery.textScalerOf(context).scale(DsFontSize.display) * 1.25;
}
