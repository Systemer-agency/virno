import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/period.dart';
import '../../core/models/org_profile.dart';
import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';

/// What an addition to a month header on «Закриття періоду» receives: the page
/// ([context], [ref]), the organization, its profile and the month shown.
final class ClosingMonthContext {
  const ClosingMonthContext({
    required this.context,
    required this.ref,
    required this.org,
    required this.profile,
    required this.period,
  });

  final BuildContext context;
  final WidgetRef ref;
  final String org;
  final OrgProfile profile;
  final Period period;
}

/// A report in a month's «Звіти» menu: the report [code] from `meta.reports`,
/// its menu name ([label]) and its position among the reports of the page and
/// of the other modules ([order], ascending).
final class ClosingReport {
  const ClosingReport(this.code, this.label, {required this.order});

  final String code;
  final String label;
  final int order;
}

/// What a module adds to «Закриття періоду»: reports for a month's «Звіти» menu
/// ([reports]) and month header buttons placed after that menu
/// ([monthActions]). The buttons of the year's and a step's processors come
/// from the server (`processors`) and the `processorScreen` slot, not from
/// here.
final class ClosingExtension {
  const ClosingExtension({this.reports = const [], this.monthActions});

  final List<ClosingReport> reports;
  final List<Widget> Function(ClosingMonthContext ctx)? monthActions;
}

/// What modules add to «Закриття періоду»:
/// `closingPage.add(…)`.
/// The page reads [closingExtensionsOf] and imports no module.
const closingPage = Slot<ClosingExtension>('closing.page');

/// The page's own (engine) reports, placed among the modules' reports by
/// [ClosingReport.order].
const coreClosingReports = [
  ClosingReport('trial_balance', 'Оборотно-сальдова відомість', order: 20),
];

/// What [modules] add to «Закриття періоду», merged.
ClosingExtensions closingExtensionsOf(ActiveModules modules) =>
    ClosingExtensions(modules.of(closingPage));

/// The modules' additions to «Закриття періоду», merged. Reports of the page
/// and of the modules are ordered by [ClosingReport.order] (stable: for the
/// same order value, the page comes first, then the modules in
/// `lib/modules.dart` order); a month's buttons follow module order.
final class ClosingExtensions {
  ClosingExtensions(Iterable<ClosingExtension> extensions)
    : _extensions = List.unmodifiable(extensions);

  final List<ClosingExtension> _extensions;

  /// The reports of the «Звіти» menu, in menu order.
  List<ClosingReport> get reports {
    final all = [
      ...coreClosingReports,
      for (final e in _extensions) ...e.reports,
    ];
    final indexed = all.indexed.toList()
      ..sort((a, b) {
        final c = a.$2.order.compareTo(b.$2.order);
        return c != 0 ? c : a.$1.compareTo(b.$1);
      });
    return [for (final (_, r) in indexed) r];
  }

  /// The header buttons for the month of [ctx].
  List<Widget> monthActions(ClosingMonthContext ctx) => [
    for (final e in _extensions) ...?e.monthActions?.call(ctx),
  ];
}
