import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../shell/routes.dart';
import '../dashboard_data.dart';

// --- unbalanced opening balances ------------------------------------------------

/// The warning that the setup wizard promises («Створити все одно»): account 00
/// still has a balance, so the opening balances do not balance and neither will
/// the balance sheet (НП(С)БО 1). Links to the opening balances and to the
/// trial balance of 00.
class OpeningImbalanceBanner extends ConsumerWidget {
  const OpeningImbalanceBanner({
    super.key,
    required this.dashKey,
    required this.fop,
  });

  final DashboardKey dashKey;

  /// A ФОП: no link to the trial balance of 00 (he keeps no accounts).
  final bool fop;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // The server words the warning about an unbalanced 00 for the
    // organization's kind (`report.keyBalance.list` `openingNote`).
    final text = ref.watch(
      keyBalancesProvider(dashKey).select((v) => v.value?.openingNote),
    );
    if (text == null || text.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(bottom: DsSpace.lg),
      child: NoticeBanner(
        key: const Key('dash-opening-imbalance'),
        // Does not block the work, but the balance sheet will not balance.
        tone: StatusTone.warning,
        text: text,
        actions: [
          TextButton(
            key: const Key('dash-opening-imbalance-docs'),
            onPressed: () =>
                context.go(AppRoutes.documentJournal(type: 'opening_balance')),
            child: const Text('Введення залишків'),
          ),
          if (!fop)
            TextButton(
              key: const Key('dash-opening-imbalance-tb'),
              onPressed: () => context.go(
                AppRoutes.report(
                  'trial_balance',
                  params: {
                    'from': dashKey.period.fromIso,
                    'to': dashKey.period.toIso,
                    'account': KeyAccounts.opening,
                  },
                  run: true,
                ),
              ),
              child: const Text('ОСВ за рахунком 00'),
            ),
        ],
      ),
    );
  }
}
