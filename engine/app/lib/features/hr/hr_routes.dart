import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import 'hr_journal_page/hr_journal_page.dart';
import 'personal_file_page/personal_file_page.dart';
import 'staffing_page/staffing_page.dart';
import 'vacation_schedule_page/vacation_schedule_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// Locations of the special HR screens. The «Кадри» section menu comes from the
/// module's processors (`route` of `hr.personalFile`, `hr.staffing`,
/// `hr.vacationPlan`, `hr.journal`); the client only has the screens.
abstract final class HrRoutes {
  static const root = '/hr';
  static const personalFilePath = '/hr/personal-file';
  static const staffingPath = '/hr/staffing';
  static const vacationSchedulePath = '/hr/vacation-schedule';
  static const journalPath = '/hr/journal';

  static String _uri(String path, Map<String, String> q) =>
      Uri(path: path, queryParameters: q.isEmpty ? null : q).toString();

  /// «Особова справа», optionally of [employee] on [tab].
  static String personalFile({String? employee, String? tab}) =>
      _uri(personalFilePath, {'employee': ?employee, 'tab': ?tab});

  static String staffing({String? date}) => _uri(staffingPath, {'date': ?date});

  static String vacationSchedule({int? year}) =>
      _uri(vacationSchedulePath, {if (year != null) 'year': '$year'});

  static String journal({String? employee}) =>
      _uri(journalPath, {'employee': ?employee});
}

final hrRoutes = <RouteBase>[
  GoRoute(
    path: HrRoutes.personalFilePath,
    pageBuilder: (context, state) {
      final q = state.uri.queryParameters;
      return MenuPage(
        key: state.pageKey,
        child: PersonalFilePage(
          key: ValueKey('hr-personal-file:${q['employee']}:${q['tab']}'),
          employee: q['employee'],
          tab: q['tab'],
        ),
      );
    },
  ),
  GoRoute(
    path: HrRoutes.staffingPath,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: StaffingPage(date: state.uri.queryParameters['date']),
    ),
  ),
  GoRoute(
    path: HrRoutes.vacationSchedulePath,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: VacationSchedulePage(
        year: int.tryParse(state.uri.queryParameters['year'] ?? ''),
      ),
    ),
  ),
  GoRoute(
    path: HrRoutes.journalPath,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: HrJournalPage(employee: state.uri.queryParameters['employee']),
    ),
  ),
];
