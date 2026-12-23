import 'package:go_router/go_router.dart';

import '../../shell/routes.dart';
import 'setup_wizard_page/setup_wizard_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/setup`: the «Нове підприємство» wizard.
final setupRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.setup,
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const SetupWizardPage()),
  ),
];
