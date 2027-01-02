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
  static const double _tileHeight = 226;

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
                'Ключові залишки на ${Fmt.date(dashKey.period.toIso)}, грн',
              ),
            ),
          ),
        ),
        CompactAsync<KeyBalances>(
          value: balances,
          minHeight: _tileHeight,
          onRetry: () => ref.invalidate(keyBalancesProvider(dashKey)),
          data: (b) {
            List<Widget> tiles({required bool fill}) => [
              _BalanceTile(
                key: const Key('balance-money'),
                title: 'Грошові кошти',
                section: DsSectionKind.bank,
                picture: GlassIcons.docCash,
                fill: fill,
                amount: b.money,
                lines: [
                  _BalanceLine(
                    _label('Рахунки в банках', KeyAccounts.bank),
                    b[KeyAccounts.bank]?.debit,
                    () => _drill(context, KeyAccounts.bank),
                  ),
                  _BalanceLine(
                    _label('Каса', KeyAccounts.cash),
                    b[KeyAccounts.cash]?.debit,
                    () => _drill(context, KeyAccounts.cash),
                  ),
                ],
              ),
              _BalanceTile(
                key: const Key('balance-receivables'),
                title: _label('Заборгованість покупців', KeyAccounts.customers),
                section: DsSectionKind.sales,
                picture: GlassIcons.sales,
                fill: fill,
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
                section: DsSectionKind.purchases,
                picture: GlassIcons.purchases,
                fill: fill,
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
                    children: tiles(fill: false),
                  );
                }
                return IntrinsicHeight(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: DsPage.gap,
                    children: [
                      for (final t in tiles(fill: true)) Expanded(child: t),
                    ],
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

/// A figure of the books as a card in the colour of its section: what it is, the
/// amount in large figures and, at the foot, the lines it is explained by, each a
/// tile that opens its report.
class _BalanceTile extends StatelessWidget {
  const _BalanceTile({
    super.key,
    required this.title,
    required this.section,
    required this.picture,
    required this.amount,
    required this.lines,
    required this.fill,
    this.onTap,
  });

  final String title;
  final DsSectionKind section;
  final GlassIconData picture;

  /// A decimal from the server; `null` if not given.
  final String? amount;
  final List<_BalanceLine> lines;

  /// Whether the card takes the height of its row, its lines at the foot.
  final bool fill;
  final VoidCallback? onTap;

  static const double _picture = 56;

  /// The room in the card, and the part of it that belongs to the head, so that
  /// the light of a pressed head has corners of its own.
  static const double _room = TitledCard.inset;
  static const double _head = DsSpace.lg;

  @override
  Widget build(BuildContext context) => DsBandCard(
    section: section,
    child: Builder(builder: _content),
  );

  Widget _content(BuildContext context) {
    final value = amount;
    final radius = DsShape.of(context).radiusControl;
    Widget head = Padding(
      padding: const EdgeInsets.all(_head),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, style: DsText.strong(context)),
                const SizedBox(height: DsSpace.xs),
                // The figures of a row of cards stand on one line.
                SizedBox(
                  height: _figureHeight(context),
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: AlignmentDirectional.centerStart,
                    child: KeepClear(
                      child: Text(
                        value == null ? '—' : Fmt.amount(value),
                        key: const Key('balance-amount'),
                        maxLines: 1,
                        style: DsText.display(context),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(width: DsSpace.md),
          GlassIcon(picture, size: _picture),
        ],
      ),
    );
    if (onTap case final open?) {
      head = Tooltip(
        message: 'Розшифрувати в оборотно-сальдовій відомості',
        child: InkCell(onTap: open, radius: radius, child: head),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Padding(padding: const EdgeInsets.all(_room - _head), child: head),
        if (fill) const Spacer(),
        Padding(
          padding: const EdgeInsets.fromLTRB(_room, DsSpace.xs, _room, _room),
          child: Column(
            spacing: DsSpace.sm,
            children: [
              for (final l in lines) _line(context, l, radius: radius),
            ],
          ),
        ),
      ],
    );
  }

  Widget _line(
    BuildContext context,
    _BalanceLine line, {
    required double radius,
  }) {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.secondaryContainer,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(radius),
        side: DsShape.of(context).tileSide(scheme),
      ),
      child: InkCell(
        onTap: line.onTap,
        radius: radius,
        child: Row(
          children: [
            const SizedBox(width: DsSpace.lg),
            Expanded(child: Text(line.label, style: DsText.body(context))),
            // The whole end of the line, which is not too small for the helper
            // to notice.
            KeepClear(
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: DsSize.barTile),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    spacing: DsSpace.md,
                    children: [
                      Text(
                        line.amount == null ? '—' : Fmt.amount(line.amount),
                        style: DsText.strong(context).tabular,
                      ),
                      const Icon(DsIcons.chevronRight, size: DsSize.iconSm),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  static double _figureHeight(BuildContext context) =>
      MediaQuery.textScalerOf(context).scale(DsFontSize.display) * 1.25;
}
