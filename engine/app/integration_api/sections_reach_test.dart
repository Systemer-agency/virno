// Everything that a module places in a section (`meta.sections`) is reachable
// from the client: documents, catalogs and reports exist in the metadata; a
// processor has a screen of the client (its route), a dialog of the client, or
// a method from whose input schema the client can build a form
// (`ProcessorPage`); and «Регламентована звітність» is linked from «Звітність».
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/validation/livr_rules.dart';
import 'package:oblik/features/sections/processor_page/processor_page.dart';
import 'package:oblik/features/sections/section_slots.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/client_screens.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  test('every item of every section opens in the client', () async {
    final s = server!;
    final org = await s.orgId();
    final sections = [
      for (final j in await s.callList('meta.sections', {
        'org': org,
        'all': true,
      }))
        SectionInfo.fromJson(j),
    ];
    final docs = {for (final d in await s.api.documentTypes()) d.code};
    final catalogs = {for (final c in await s.api.catalogTypes()) c.code};
    final reports = {for (final r in await s.api.reports()) r.code};
    // The OpenRPC document: the LIVR schema of a processor's params is
    // rebuilt from its Method Object, as the processor page does.
    final discovered = JsonReader(await s.callMap('rpc.discover'));
    final methods = {
      for (final m
          in discovered.mapList('methods').map(DiscoveredMethod.fromJson))
        m.name: m.input,
    };
    final modules = ActiveModules(clientModules);
    final screens = clientScreensOf(modules);
    // 15 standard sections + «Місцеві податки» (mod-localtax)
    expect(sections.length, 16);
    var processors = 0;
    for (final section in sections) {
      for (final i in section.items) {
        final where = '${section.code}/${i.code}';
        switch (i.kind) {
          case MenuItemKind.document:
            expect(docs, contains(i.code), reason: where);
          case MenuItemKind.catalog:
            expect(catalogs, contains(i.code), reason: where);
          case MenuItemKind.report:
            expect(reports, contains(i.code), reason: where);
          case MenuItemKind.processor:
            processors++;
            final route = i.route;
            final first = route == null || route.isEmpty
                ? null
                : Uri.parse(route).pathSegments.firstOrNull ?? '';
            // The screens of this client (`clientScreensProvider`).
            if (first != null && screens.contains(first)) {
              expect(isClientRoute(route!, screens), isTrue, reason: where);
            } else if (processorScreenOf(modules, i.code) == null) {
              // Not a page a module draws (processorScreen) A screen of a newer
              // client, or no screen at all: the form built from the method's
              // schema opens instead.
              expect(
                i.method,
                isNotNull,
                reason: '$where → ${route ?? 'без маршруту'}: немає методу',
              );
              final input = methods[i.method];
              expect(input, isNotNull, reason: '$where: метод ${i.method}');
              expect(
                apiValidator(input!),
                isNotNull,
                reason: '$where: схема параметрів ${i.method}',
              );
            }
        }
      }
    }
    expect(processors, greaterThan(0));
    // The owning modules place these screens in the menu, not the client: the
    // statements, the costing and the screens of «Адміністрування» (the panels
    // of the single tax depend on the profile).
    final placed = {
      for (final section in sections)
        for (final i in section.items)
          if (i.kind == MenuItemKind.processor) '${section.code}/${i.code}',
    };
    expect(
      placed,
      containsAll([
        'reporting/statements.packageScreen',
        'production/production.costingScreen',
        'admin/admin.usersScreen',
        'admin/admin.agentConnectScreen',
        'admin/admin.auditScreen',
        'admin/admin.networkScreen',
        'admin/admin.bugReportScreen',
        'admin/admin.apiDocsScreen',
        'reporting/reporting.regforms',
        'vat/vat.regforms',
      ]),
    );
    final reporting = sections.firstWhere((s) => s.code == 'reporting');
    expect(
      reporting.items.any((i) => (i.route ?? '').startsWith('/regforms')),
      isTrue,
    );
  }, skip: skip);

  test('the screens of processors of the modules are processors of the '
      'server; the processors of «Закриття» have one', () async {
    final s = server!;
    final org = await s.orgId();
    final codes = {
      for (final j in await s.callList('meta.sections', {
        'org': org,
        'all': true,
      }))
        for (final i in SectionInfo.fromJson(j).items)
          if (i.kind == MenuItemKind.processor) i.code,
    };
    final modules = ActiveModules(clientModules);
    final drawn = [
      for (final m in clientModules)
        for (final c in m.contributes)
          if (identical(c.slot, processorScreen)) c.code!,
    ];
    expect(drawn, isNotEmpty);
    expect([
      for (final c in drawn)
        if (!codes.contains(c)) c,
    ], isEmpty);
    // The buttons of «Закриття»: the processors of the steps and of the year,
    // as the server names them (`meta.closingSteps`).
    final closing = [
      for (final j in await s.callList('meta.closingSteps')) ...[
        ...JsonReader(j).stringList('processors'),
        ...JsonReader(j).stringList('yearProcessors'),
      ],
    ];
    expect(closing, isNotEmpty);
    expect([
      for (final c in closing)
        if (processorScreenOf(modules, c) == null) c,
    ], isEmpty);
  }, skip: skip);
}
