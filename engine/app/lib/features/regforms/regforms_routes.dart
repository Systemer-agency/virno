import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../shell/routes.dart';
import 'regforms_models.dart';
import 'regforms_calendar_page/regforms_calendar_page.dart';
import 'regforms_page/regforms_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// «Регламентована звітність»:
/// `/regforms?form=J0200126&period=2026-10&module=vat&year=2026&view=journal`
/// (`docId` is the document of a per-document form; `state=NEW` opens the
/// package as «звітний новий»).
final regformsRoutes = <RouteBase>[
  // `/regforms/calendar` is «Календар звітності» in «Звітність».
  GoRoute(
    path: '${AppRoutes.regforms}/calendar',
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const RegformsCalendarPage()),
  ),
  GoRoute(
    path: AppRoutes.regforms,
    pageBuilder: (context, state) {
      final q = state.uri.queryParameters;
      return MenuPage(
        key: state.pageKey,
        child: RegformsPage(
          key: ValueKey(
            'regforms-${q['module']}-${q['form']}-${q['period']}-'
            '${q['docId']}-${q['state']}',
          ),
          initialForm: q['form'],
          initialState: RegformDocState.parse(q['state']),
          initialPeriod: q['period'],
          initialDocId: q['docId'],
          module: q['module'],
          year: int.tryParse(q['year'] ?? ''),
          showJournal: q['view'] == 'journal',
        ),
      );
    },
  ),
];
