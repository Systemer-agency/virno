import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/sections.dart';
import '../../../core/providers.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../shell/routes.dart';
import '../../reports/report_prefs.dart';
import '../../sections/sections_provider.dart';

// --- favourite reports -----------------------------------------------------------

class DashboardFavouritesCard extends ConsumerWidget {
  const DashboardFavouritesCard({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // The favourites the user may run (a report without the right is not
    // offered).
    final shows = menuShowsOf(ref.watch(menuAccessProvider));
    final favourites = [
      for (final code in ref.watch(reportPrefsProvider).favourites)
        if (shows((kind: MenuItemKind.report, code: code))) code,
    ];
    final reports = ref.watch(reportsMetaProvider).value ?? const [];
    final byCode = {for (final r in reports) r.code: r};
    return TitledCard(
      key: const Key('dash-favourites'),
      title: 'Обрані звіти',
      icon: Icons.star_outline,
      actions: [
        keyedAction(
          TextButton(
            key: const Key('dash-favourites-reports'),
            onPressed: () => context.go(AppRoutes.reports),
            child: const Text('Усі звіти'),
          ),
        ),
      ],
      child: favourites.isEmpty
          ? Text(
              'Позначте потрібні звіти зірочкою в розділі обліку чи в '
              '«Усіх звітах» — вони з\'являться тут.',
              style: TextStyle(
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            )
          : Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                for (final code in favourites)
                  ActionChip(
                    key: Key('fav-report-$code'),
                    avatar: const Icon(
                      Icons.table_chart_outlined,
                      size: DsSize.iconSm,
                    ),
                    label: Text(byCode[code]?.label ?? code),
                    onPressed: () => context.go(AppRoutes.report(code)),
                  ),
              ],
            ),
    );
  }
}
