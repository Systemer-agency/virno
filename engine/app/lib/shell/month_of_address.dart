import 'dart:async';

import 'package:flutter/scheduler.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../core/format/period.dart';
import '../core/session.dart';
import '../core/ui/error_view/error_view.dart';

/// The month in the address of a page that a processor opens
/// (`/vat?tab=registry&period=2026-12`): the only place where the client reads
/// it.
///
/// A target names a month only for a processor whose screen shows the working
/// period (`onMonth` of `meta.sections`, `ProcessorMeta::on_month` of the
/// server); `targetPlace` puts that month into the screen address. Before
/// building the page, the router calls [redirect]: the month becomes the
/// program's working period and is removed from the address. The top bar shows
/// it and every page reads it as the working period anyway, so the address
/// names only the page, and a later choice of month in the top bar does not
/// contradict it. No page reads `period` from its address itself
/// (`test/architecture/month_of_address_test.dart`).
///
/// The pages that take it ([takes]): the pages of the client modules (the
/// processor screens, `ActiveModules.routes`) and the form of a processor built
/// from its method (`/processor/:section/:code`). The generic screens
/// («Закриття періоду», «Регламентована звітність», a report) have their own
/// `period`: a month to select or the period of a form, not the working period;
/// their targets have separate kinds.
final class MonthOfAddress {
  MonthOfAddress(Iterable<RouteBase> routes)
    : _routes = Set.identity()..addAll(_goRoutes(routes));

  /// The query parameter of the month (`YYYY-MM`).
  static const key = 'period';

  /// The message the accountant sees when the month in the address differs from
  /// their working period.
  static String changedMessage(Period was, Period month) =>
      'Робочий період — «${month.label}» (був «${was.label}»)';

  final Set<GoRoute> _routes;

  /// Whether the page of [route] takes the month from its address.
  bool takes(RouteBase route) => route is GoRoute && _routes.contains(route);

  /// The address of [state] without its month, after the month has become the
  /// working period; `null` if the page does not take a month or the address
  /// has none. A `period` value that is not a month is dropped too, and the
  /// page then shows the working period.
  String? redirect(BuildContext context, GoRouterState state) {
    final route = state.topRoute;
    final query = state.uri.queryParameters;
    if (route == null || !takes(route) || !query.containsKey(key)) {
      return null;
    }
    if (Period.tryParse(query[key]) case final month?) {
      _apply(context, month);
    }
    final rest = {...query}..remove(key);
    return Uri(
      path: state.uri.path,
      queryParameters: rest.isEmpty ? null : rest,
    ).toString();
  }

  /// Makes [month] the working period, like a choice in the top bar, even when
  /// the browser already shows it: a choice made in the session wins over the
  /// period stored in the database, which arrives later (after the first frame
  /// or a login; `WorkingPeriodNotifier.restore`). If the month differs from
  /// the working one, the user is notified ([changedMessage]): the journals,
  /// the reports and the desktop follow it too, and an accountant who followed
  /// a link must not lose their month unnoticed. The address the program starts
  /// with is read while the first frame is built, when a provider must not
  /// change, so the change comes right after it.
  static void _apply(BuildContext context, Period month) {
    final container = ProviderScope.containerOf(context, listen: false);
    void set() {
      final was = container.read(workingPeriodProvider);
      unawaited(container.read(workingPeriodProvider.notifier).set(month));
      if (was != month && context.mounted) {
        showInfoSnack(context, changedMessage(was, month));
      }
    }

    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      scheduleMicrotask(set);
    } else {
      set();
    }
  }
}

/// Every [GoRoute] in [routes] with its sub-routes, including those inside
/// shells.
Iterable<GoRoute> _goRoutes(Iterable<RouteBase> routes) sync* {
  for (final r in routes) {
    if (r is GoRoute) yield r;
    yield* _goRoutes(r.routes);
  }
}
