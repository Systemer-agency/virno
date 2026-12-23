// The month of a target is taken in one place: a processor whose screen shows
// the working period (`onMonth` of `meta.sections`, the server's
// `ProcessorMeta::on_month`) opens on a month through `period` of its address,
// and the router sets that month as the program's working period before the
// page is built (`lib/shell/month_of_address.dart`). So:
//
// * every page a processor opens (a page of a client module, the form of a
//   processor built from its method) takes the month from its address;
// * the generic screens with their own `period` («Закриття періоду», a form of
//   «Регламентована звітність», a report) are not touched;
// * no page or route reads the month from its address itself: one that did
//   would show a month the top bar does not, or ignore it (a VAT page that
//   ignores it forms November for `/vat?tab=registry&period=2026-12`).
//
// The server tests check the server side: a processor with `onMonth` opens one
// of these pages, and a processor without it has no month target.
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/sections/sections_routes.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/router.dart';

import 'source_scanner.dart';

/// Every [GoRoute] of [routes] with its sub-routes.
Iterable<GoRoute> _goRoutes(Iterable<RouteBase> routes) sync* {
  for (final r in routes) {
    if (r is GoRoute) yield r;
    yield* _goRoutes(r.routes);
  }
}

/// The routes that read `period` from their address as their own period, not
/// the working period: the month the closing selects, and the period of a
/// regulated reporting form (`ClosingTarget`, `RegformTarget`).
const _ownPeriod = {
  'lib/features/closing/closing_routes.dart',
  'lib/features/regforms/regforms_routes.dart',
};

final _periodOfAddress = RegExp(
  r"""\[\s*(?:'period'|"period"|MonthOfAddress\s*\.\s*key)\s*\]""",
);

void main() {
  final modules = ActiveModules(clientModules);
  final month = monthOfAddressOf(modules);

  test('every page a processor opens takes the month of its address', () {
    final pages = _goRoutes(modules.routes).toList();
    expect(pages.length, greaterThan(10));
    expect(
      [
        for (final r in pages)
          if (!month.takes(r)) r.path,
      ],
      isEmpty,
      reason: 'a page of a client module is the screen of a processor',
    );
    expect(month.takes(processorFormRoute), isTrue);
  });

  test('the generic screens keep a period of their own', () {
    final generic = [
      for (final r in _goRoutes(shellRoutesOf(modules)))
        if (!identical(r, processorFormRoute)) r,
    ];
    expect(
      generic.map((r) => r.path),
      containsAll(['/closing', '/regforms', '/documents']),
    );
    expect([
      for (final r in generic)
        if (month.takes(r)) r.path,
    ], isEmpty);
  });

  test('no page reads the month of its address itself', () {
    final found = <String>[];
    for (final (path, source) in libSources()) {
      if (path == 'lib/shell/month_of_address.dart') continue;
      if (_ownPeriod.contains(path)) continue;
      // The sources with the strings kept: `q['period']` is the index.
      final src = blankComments(source);
      if (!src.contains('queryParameters') && !src.contains('state.uri')) {
        continue;
      }
      for (final m in _periodOfAddress.allMatches(src)) {
        found.add('$path:${lineOf(src, m.start)}');
      }
    }
    expect(
      found,
      isEmpty,
      reason:
          'the month of the address is the working period the shell sets '
          '(lib/shell/month_of_address.dart); the page reads '
          'workingPeriodProvider',
    );
    // The routes with their own period still read it; otherwise the rule above
    // would let a moved file through.
    for (final path in _ownPeriod) {
      expect(
        libSources().any(
          (e) => e.$1 == path && _periodOfAddress.hasMatch(blankComments(e.$2)),
        ),
        isTrue,
        reason: path,
      );
    }
  });
}
