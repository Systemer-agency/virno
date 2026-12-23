import 'package:go_router/go_router.dart';

import '../../core/ui/page_frame/page_frame.dart';
import '../../shell/routes.dart';
import 'depreciation_preview_page/depreciation_preview_page.dart';

/// Locations of the pages of «ОЗ і НМА».
abstract final class AssetsRoutes {
  /// The section of the module (`mod-assets`, `SECTION`).
  static const section = 'assets';

  /// «Розрахунок за активами» (`assets.depreciation.preview`) for the working
  /// period; the shell takes the month in `?period=` as the working period
  /// (shell/month_of_address.dart).
  static const depreciation = '/assets/depreciation';
}

/// `/assets/depreciation?period=YYYY-MM`: «Розрахунок за активами», a page over
/// the one it is opened from, so «←» goes back there. When opened directly (a
/// link, a reload), «←» goes to the page of «ОЗ і НМА», since `/assets` has no
/// separate page.
final assetsRoutes = <RouteBase>[
  PageBack.parentRoute(
    path: '/assets',
    to: (state) => AppRoutes.section(AssetsRoutes.section),
    routes: [
      GoRoute(
        path: 'depreciation',
        builder: (context, state) => const DepreciationPreviewPage(),
      ),
    ],
  ),
];
