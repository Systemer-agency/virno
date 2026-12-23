import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/assets/assets_module.dart';
import 'package:oblik/features/assets/assets_routes.dart';
import 'package:oblik/features/bank/bank_module.dart';
import 'package:oblik/features/bank/bank_routes.dart';
import 'package:oblik/features/diia_city/diia_city_module.dart';
import 'package:oblik/features/diia_city/diia_city_routes.dart';
import 'package:oblik/features/fop/fop_module.dart';
import 'package:oblik/features/fop/fop_routes.dart';
import 'package:oblik/features/hr/hr_module.dart';
import 'package:oblik/features/hr/hr_routes.dart';
import 'package:oblik/features/inventory/inventory_module.dart';
import 'package:oblik/features/inventory/inventory_routes.dart';
import 'package:oblik/features/localtax/localtax_module.dart';
import 'package:oblik/features/localtax/localtax_routes.dart';
import 'package:oblik/features/migration/migration_module.dart';
import 'package:oblik/features/migration/migration_routes.dart';
import 'package:oblik/features/payroll/payroll_module.dart';
import 'package:oblik/features/payroll/payroll_routes.dart';
import 'package:oblik/features/production/production_module.dart';
import 'package:oblik/features/production/production_routes.dart';
import 'package:oblik/features/retail/retail_module.dart';
import 'package:oblik/features/retail/retail_routes.dart';
import 'package:oblik/features/statements/statements_module.dart';
import 'package:oblik/features/statements/statements_routes.dart';
import 'package:oblik/features/vat/vat_module.dart';
import 'package:oblik/features/vat/vat_routes.dart';
import 'package:oblik/modules.dart';

/// The modules of `lib/modules.dart` against the server they are clients of:
/// their codes and labels are those of `docs/api/<module>.md` (made from the
/// OpenRPC document of the full build), they come in the order of the server's
/// modules, and their pages are the route lists of their folders.
/// test/architecture/module_boundaries_test.dart checks the folders themselves.
void main() {
  // The test runs in `engine/app/`.
  final labels = <String, String>{
    for (final f in Directory('../docs/api').listSync().whereType<File>())
      if (RegExp(
            r'^# `([a-z_]+)` — (.+)$',
            multiLine: true,
          ).firstMatch(f.readAsStringSync())
          case final m?)
        m[1]!: m[2]!.trim(),
  };

  test('every client module is a module of the server, with its label', () {
    expect(clientModules, isNotEmpty);
    final wrong = [
      for (final m in clientModules)
        if (labels[m.code] != m.label)
          '${m.code}: «${m.label}», the server says «${labels[m.code]}»',
    ];
    expect(wrong, isEmpty);
  });

  test('the modules come in the order of the server', () {
    // The server's modules in its order, taken from `x-modules` of the OpenRPC
    // document (the table «Модулі» of docs/api/README.md), not from the
    // server's source, which may move.
    final readme = File('../docs/api/README.md').readAsStringSync();
    final table = RegExp(
      r'^## Модулі\n(.*?)\n## ',
      multiLine: true,
      dotAll: true,
    ).firstMatch(readme)![1]!;
    final order = [
      for (final m in RegExp(
        r'^\| \[`([a-z_]+)`\]',
        multiLine: true,
      ).allMatches(table))
        m[1]!,
    ];
    expect(order, containsAll({for (final m in clientModules) m.code}));
    final indices = [for (final m in clientModules) order.indexOf(m.code)];
    expect(indices, orderedEquals([...indices]..sort()));
  });

  test('a module of a folder brings the pages of that folder', () {
    final pages = {
      productionModule: productionRoutes,
      retailModule: retailRoutes,
      bankModule: bankRoutes,
      vatModule: vatRoutes,
      payrollModule: payrollRoutes,
      hrModule: hrRoutes,
      diiaCityModule: diiaCityRoutes,
      fopModule: fopRoutes,
      localTaxModule: localTaxRoutes,
      statementsModule: statementsRoutes,
      migrationModule: migrationRoutes,
      // The pages of their processors.
      assetsModule: assetsRoutes,
      inventoryModule: inventoryRoutes,
    };
    for (final MapEntry(key: module, value: routes) in pages.entries) {
      expect(identical(module.routes, routes), isTrue, reason: '$module');
      expect(clientModules, contains(module));
    }
    // The folders without their own pages.
    expect([
      for (final m in clientModules)
        if (!pages.containsKey(m) && m.routes.isNotEmpty) m,
    ], isEmpty);
  });

  test('a module is listed once', () {
    expect(clientModules.toSet().length, clientModules.length);
  });
}
