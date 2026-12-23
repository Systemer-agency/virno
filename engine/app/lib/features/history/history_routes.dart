import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../shell/routes.dart';
import 'audit_journal_page/audit_journal_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/admin/audit?user=&entity=&entityId=` — «Журнал змін».
final historyRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.adminAudit,
    pageBuilder: (context, state) {
      final q = state.uri.queryParameters;
      return MenuPage(
        key: state.pageKey,
        child: AuditJournalPage(
          key: ValueKey(state.uri.toString()),
          user: q['user'],
          entity: q['entity'],
          entityId: q['entityId'],
        ),
      );
    },
  ),
];
