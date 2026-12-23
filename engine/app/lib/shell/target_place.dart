import '../core/format/period.dart';
import '../core/models/sections.dart';
import '../core/models/server_enums.g.dart';
import '../core/models/target.dart';
import '../features/closing/closing_routes.dart';
import 'app_shell/command_palette/command_palette.dart' show processorLocation;
import 'month_of_address.dart';
import 'routes.dart';

/// Where a [Target] opens in this client: the same screen that the menu, Ctrl+K
/// or a link in a form opens (`AppRoutes`), not a separate address.
sealed class TargetPlace {
  const TargetPlace();
}

/// The screen at [location].
final class TargetRoute extends TargetPlace {
  const TargetRoute(this.location);

  final String location;

  @override
  String toString() => location;
}

/// The target has no screen in this client; [reason] tells the user why.
final class TargetNowhere extends TargetPlace {
  const TargetNowhere(this.reason);

  final String reason;

  @override
  String toString() => reason;
}

/// Where [target] opens. [sections] is the menu of all sections
/// (`meta.sections {org, all: true}`), needed only for a processor; [screens]
/// are the screens of this client (`clientScreensProvider`); [moduleScreen]
/// returns the address of the page that a module draws for a processor on the
/// target's month (`processorScreenOf(…)?.location`), or `null` if there is
/// none.
///
/// The switch is exhaustive over the sealed [Target], so a kind without a place
/// does not compile.
TargetPlace targetPlace(
  Target target, {
  List<SectionInfo> sections = const [],
  Set<String> screens = const {},
  String? Function(String code, String? period) moduleScreen = _noScreen,
}) => switch (target) {
  DashboardTarget() => const TargetRoute(AppRoutes.dashboard),
  DocumentJournalTarget(
    :final type,
    :final section,
    :final status,
    :final from,
    :final to,
    :final postable,
    :final includeDeleted,
  ) =>
    TargetRoute(
      AppRoutes.documentJournal(
        type: type,
        section: section,
        status: status?.toLowerCase(),
        from: from,
        to: to,
        postable: postable,
        includeDeleted: includeDeleted,
      ),
    ),
  DocumentTarget(:final id) => TargetRoute(AppRoutes.document(id)),
  NewDocumentTarget(:final type, :final basedOn) => TargetRoute(
    AppRoutes.newDocument(type, basedOn: basedOn),
  ),
  CatalogTarget(:final type) => TargetRoute(AppRoutes.catalog(type)),
  CatalogItemTarget(:final type, :final id) => TargetRoute(
    AppRoutes.catalogItem(type, id),
  ),
  NewCatalogItemTarget(
    :final type,
    :final parent,
    :final group,
    :final copyOf,
  ) =>
    TargetRoute(
      AppRoutes.newCatalogItem(
        type,
        parent: parent,
        group: group,
        copyOf: copyOf,
      ),
    ),
  ReportTarget(:final code, :final params, :final run) => TargetRoute(
    AppRoutes.report(code, params: params, run: run),
  ),
  // «Головна» is the page of the section `main`, as in the palette.
  SectionTarget(:final code) => TargetRoute(
    code == 'main' ? AppRoutes.dashboard : AppRoutes.section(code),
  ),
  ProcessorTarget(:final code, :final period) => _processorPlace(
    code,
    period,
    sections,
    screens,
    moduleScreen,
  ),
  RegformTarget(:final form, :final period, :final state, :final document) =>
    TargetRoute(
      AppRoutes.regformsPage(
        form: form,
        period: period,
        state: state,
        docId: document,
      ),
    ),
  ClosingTarget(:final period, :final year) => TargetRoute(
    closingLocation(period: Period.tryParse(period), year: year),
  ),
  ChartOfAccountsTarget() => const TargetRoute(AppRoutes.accounts),
  SettingsTarget() => _settingsPlace(target),
  HelpPageTarget(:final page, :final anchor) => TargetRoute(
    AppRoutes.help(page, anchor: anchor),
  ),
  AuditJournalTarget(:final user, :final entity, :final entityId) =>
    TargetRoute(
      AppRoutes.auditJournal(user: user, entity: entity, entityId: entityId),
    ),
};

String? _noScreen(String _, String? _) => null;

/// Opens a processor as the section page runs it: by its route if the client
/// has that screen, else the page of its module, else the form built from its
/// method (`processorLocation` of Ctrl+K and the section page). A [period] is
/// accepted only for a processor whose screen shows the working period
/// ([SectionItem.onMonth]). Another screen would show the working period rather
/// than the month the target names, so such a target opens nothing.
TargetPlace _processorPlace(
  String code,
  String? period,
  List<SectionInfo> sections,
  Set<String> screens,
  String? Function(String code, String? period) moduleScreen,
) {
  for (final s in sections) {
    for (final i in s.items) {
      if (i.kind != MenuItemKind.processor || i.code != code) continue;
      if (period != null && !i.onMonth) {
        return TargetNowhere(
          'Обробка «${i.label}» не відкривається на місяці: її екран '
          'показує робочий період',
        );
      }
      final route = i.route;
      if (route != null && route.isNotEmpty) {
        final location = processorLocation(s.code, i, screens);
        if (location == route) return TargetRoute(_onMonth(location!, period));
      }
      if (moduleScreen(code, period) case final page?) {
        return TargetRoute(page);
      }
      if (processorLocation(s.code, i, screens) case final location?) {
        return TargetRoute(_onMonth(location, period));
      }
      return TargetNowhere(
        'Обробка «${i.label}» недоступна в цій версії програми',
      );
    }
  }
  return TargetNowhere('Обробки «$code» немає в меню');
}

/// The [location] of a processor's screen on month [period]: the shell takes
/// the month in the address as the working period before building the page
/// ([MonthOfAddress]).
String _onMonth(String location, String? period) {
  if (period == null) return location;
  final uri = Uri.parse(location);
  return uri
      .replace(
        queryParameters: {...uri.queryParameters, MonthOfAddress.key: period},
      )
      .toString();
}

TargetPlace _settingsPlace(SettingsTarget t) {
  // `?tab=` of `/settings` is the Dart name of the tab (`bugReports`)
  final tab = SettingsTab.parse(t.tab);
  if (tab == null) {
    return const TargetNowhere(
      'Цієї вкладки налаштувань у цій версії програми немає',
    );
  }
  // A norm card is a separate page.
  if (t.norm case final norm? when tab == SettingsTab.norms) {
    return TargetRoute(AppRoutes.norm(norm, date: t.date));
  }
  final query = <String, String>{
    'tab': tab.name,
    'option': ?t.option,
    'currency': ?t.currency,
    'date': ?t.date,
    'setting': ?t.setting,
  };
  return TargetRoute(
    Uri(path: AppRoutes.settings, queryParameters: query).toString(),
  );
}
