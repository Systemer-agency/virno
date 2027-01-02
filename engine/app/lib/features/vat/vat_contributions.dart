import 'dart:async';

import '../../core/models/sections.dart';
import '../../core/modules/slot.dart';
import '../../core/ui/ds/ds.dart';
import '../dashboard/dashboard_slots.dart';
import '../documents/document_extensions.dart';
import '../documents/document_slots.dart';
import '../regforms/regform_slots.dart';
import '../setup/setup_slots.dart';
import 'erpn_receipts.dart';
import 'erpn_strip/erpn_strip.dart';
import 'vat_api.dart';
import 'vat_correction_strip.dart';
import 'vat_dashboard_card.dart';
import 'vat_filed_banner.dart';
import 'vat_models.dart';
import 'vat_setup/vat_setup.dart';

/// Imports incoming tax invoices from the journals of incoming tax invoices and
/// adjustments: the accountant looks for it there (like «Завантажити з M.E.Doc»
/// in the BAS journal), and the «ПДВ» page does the import.
const importIncomingCommand = JournalCommand(
  id: 'importIncoming',
  label: 'Імпорт вхідних ПН і РК (XML)',
  location: '/vat?tab=registry&action=importIncoming',
  hint: 'XML або ZIP отриманих ПН і РК з M.E.Doc чи Електронного кабінету',
);

/// What the client module `vat` of `vat/` adds to the slots of the
/// generic screens (`vat_module.dart`).
final vatContributions = <Contribution>[
  for (final type in const [
    'vat.incoming_tax_invoice',
    'vat.incoming_tax_adjustment',
  ]) ...[
    documentJournal.on(type, importIncomingCommand),
    documentPicture.on(type, GlassIcons.docVatIn),
  ],
  // Shows the ЄРПН state (`extra.erpn`) of a saved tax invoice or adjustment of
  // any type: the server says which documents have one.
  documentForm.add(
    DocumentExtension(
      statusBanner: (ctx) {
        final doc = ctx.doc;
        final erpn = doc.erpn;
        if (erpn == null || doc.isNew) return null;
        return ErpnStrip(
          info: erpn,
          onReceipts: () => unawaited(
            showErpnReceipts(
              ctx.context,
              api: ctx.ref.read(vatApiProvider),
              docId: doc.id!,
              title: '${ctx.meta.label} ${doc.number ?? ''}',
            ),
          ),
        );
      },
    ),
  ),
  // Shows over a «Уточнюючий розрахунок з ПДВ» form what it comes to, with
  // «Створити» for the next period of the chain.
  documentForm.on(
    vatCorrectionType,
    DocumentExtension(
      banner: (ctx) => VatCorrectionStrip(
        doc: ctx.doc,
        onCreate: (period) => unawaited(
          openNewVatCorrection(
            ctx.context,
            ctx.ref,
            org: ctx.doc.org,
            period: period,
          ),
        ),
      ),
    ),
  ),
  // The step «ПДВ» of «Нове підприємство», its check of the start and the
  // tab «ПДВ» of the balances.
  for (final part in vatSetupParts) setupPart.add(part),
  // Adds «Реєстрація податкових накладних» to the dashboard, next to the
  // unposted documents: only VAT payers register tax invoices (ПКУ ст. 201.10).
  dashboardPanel.add(
    DashboardPanel(
      place: DashboardPlace.besideUnposted,
      applies: (profile) => profile.vatPayer,
      // The deadlines of the registration (`vat.deadline.list`).
      shows: const [(kind: MenuItemKind.processor, code: 'vat.deadline.list')],
      build: (ctx) =>
          DashboardVatCard(dashKey: (org: ctx.org, period: ctx.period)),
      // The deadlines follow the changes themselves (reloadOnChanges).
      refresh: (ref, ctx) => ref.invalidate(
        vatDashDeadlinesProvider((org: ctx.org, period: ctx.period)),
      ),
    ),
  ),
  // On the package of a month's VAT return: the books differ from the filed
  // return («Звітна нова»), and the warning is rebuilt once the return is
  // exported.
  regformPanel.on(
    'vat',
    RegformPanel(
      banner: (ctx) => switch (vatReturnPeriod(ctx)) {
        final p? => VatReturnFiled(
          org: ctx.org,
          period: p,
          onNewReturn: ctx.switchToNewReport,
        ),
        null => null,
      },
      afterExport: (ref, ctx) {
        if (vatReturnPeriod(ctx) case final p?) {
          final key = (org: ctx.org, period: p.toString());
          ref
            ..invalidate(vatDeclarationProvider(key))
            ..invalidate(vatCorrectionPlanProvider(key));
        }
      },
    ),
  ),
];
