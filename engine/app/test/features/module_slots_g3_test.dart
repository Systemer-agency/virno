// Checks what the real modules (`lib/modules.dart`) add to the slots (who adds
// what, in which order) and the merge rules: one screen per processor, the
// «Закриття» reports by their order, the dashboard panels by place in module
// order, the panels of a regulated form by the form's module.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/org_profile.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/modules/slot.dart';
import 'package:oblik/features/closing/closing_slots.dart';
import 'package:oblik/features/dashboard/dashboard_slots.dart';
import 'package:oblik/features/regforms/regform_slots.dart';
import 'package:oblik/features/sections/section_slots.dart';
import 'package:oblik/modules.dart';

/// `<module> <code or *>` for every addition of the real modules to [slot], in
/// module order.
List<String> _additions(Slot<Object> slot) => [
  for (final m in clientModules)
    for (final c in m.contributes)
      if (identical(c.slot, slot)) '${m.code} ${c.code ?? '*'}',
];

final _all = ActiveModules(clientModules);

void main() {
  group('processorScreen', () {
    test('the screens of inventory and assets, one per processor', () {
      expect(_additions(processorScreen), [
        'inventory inventory.costing.check',
        'inventory inventory.costing.recalculate',
        'assets assets.depreciation.preview',
      ]);
      final check = processorScreenOf(_all, 'inventory.costing.check')!;
      expect(check.button?.id, 'costingCheck');
      expect(check.button?.label, 'Перевірити собівартість');
      expect(
        processorScreenOf(_all, 'inventory.costing.recalculate')!.button,
        isNull,
      );
      final preview = processorScreenOf(_all, 'assets.depreciation.preview')!;
      expect(preview.button?.id, 'depreciation-preview-open');
      expect(preview.button?.label, 'Розрахунок за активами');
      // Pages of the shell: the month in the address of a step's one.
      expect(preview.location(), '/assets/depreciation');
      expect(
        preview.location(period: Period(2026, 3)),
        '/assets/depreciation?period=2026-03',
      );
      expect(check.location(), '/inventory/costing-check');
      expect(
        processorScreenOf(_all, 'inventory.costing.recalculate')!.route,
        check.route,
      );
      expect(processorScreenOf(_all, 'stock.revaluation'), isNull);
    });

    test('two screens for one processor are an error of the build', () {
      final twice = ActiveModules([
        ClientModule(
          'a',
          label: 'A',
          contributes: [
            processorScreen.on('x.y', const ProcessorScreen(route: '/x')),
          ],
        ),
        ClientModule(
          'b',
          label: 'B',
          contributes: [
            processorScreen.on('x.y', const ProcessorScreen(route: '/x')),
          ],
        ),
      ]);
      expect(() => processorScreenOf(twice, 'x.y'), throwsStateError);
      expect(processorScreenOf(twice, 'x.z'), isNull);
    });
  });

  group('closingPage', () {
    test('statements and closing add the reports; closing the buttons of a '
        'month', () {
      expect(_additions(closingPage), ['statements *', 'closing *']);
      expect(
        [for (final r in closingExtensionsOf(_all).reports) r.code],
        [
          'closing.journal',
          'trial_balance',
          'statements.balance_sheet',
          'statements.income_statement',
        ],
      );
    });

    test('without modules the page keeps its own report', () {
      expect(
        [
          for (final r in closingExtensionsOf(ActiveModules(const [])).reports)
            r.label,
        ],
        ['Оборотно-сальдова відомість'],
      );
    });

    test('the reports of one order keep the order of the page, then of '
        'the modules', () {
      final merged = ClosingExtensions(const [
        ClosingExtension(reports: [ClosingReport('b', 'B', order: 20)]),
        ClosingExtension(
          reports: [
            ClosingReport('c', 'C', order: 5),
            ClosingReport('d', 'D', order: 20),
          ],
        ),
      ]);
      expect(
        [for (final r in merged.reports) r.code],
        ['c', 'trial_balance', 'b', 'd'],
      );
    });
  });

  group('dashboardPanel', () {
    test('vat beside the unposted documents, fop over the balances, in the '
        'order of the modules', () {
      expect(_additions(dashboardPanel), ['vat *', 'fop *']);
      final panels = dashboardPanelsOf(_all);
      expect(
        [for (final p in panels) p.place],
        [DashboardPlace.besideUnposted, DashboardPlace.underOverview],
      );
      const llc = OrgProfile(vatPayer: true);
      const fop = OrgProfile(
        kind: OrgKind.fop,
        taxSystem: OrgTaxSystem.single3,
      );
      const singleTaxLlc = OrgProfile(taxSystem: OrgTaxSystem.single3);
      const general = OrgProfile();
      expect([for (final p in panels) p.applies(llc)], [true, false]);
      expect([for (final p in panels) p.applies(fop)], [false, true]);
      expect([for (final p in panels) p.applies(singleTaxLlc)], [false, true]);
      expect([for (final p in panels) p.applies(general)], [false, false]);
      // «Оновити» asks both again; each also follows changes on its own.
      expect([for (final p in panels) p.refresh != null], [true, true]);
    });
  });

  group('regformPanel', () {
    test('vat adds the warning of its return to the forms of vat', () {
      expect(_additions(regformPanel), ['vat vat']);
      expect(regformPanelsOf(_all, 'vat'), hasLength(1));
      expect(regformPanelsOf(_all, 'payroll'), isEmpty);
    });
  });
}
