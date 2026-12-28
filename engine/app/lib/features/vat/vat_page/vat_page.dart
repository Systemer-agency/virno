import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../medoc_dialogs/medoc_dialogs.dart';
import '../vat_api.dart';
import 'sea_balance_view.dart';
import 'tax_invoice_registry.dart';
import 'vat_data_table_view.dart';
import 'vat_declaration_view.dart';
import 'vat_deadlines_view.dart';

/// Tabs of the VAT section; the wire names are used in `/vat?tab=…`.
enum VatTab {
  registry('Реєстр ПН', DsIcons.receipt),
  deadlines('Строки реєстрації', DsIcons.calendar),
  sea('Рахунок СЕА ПДВ', DsIcons.wallet),
  declaration('Декларація', DsIcons.doc),
  dataTable('Таблиця даних', DsIcons.table);

  const VatTab(this.label, this.icon);

  final String label;
  final IconData icon;

  static VatTab parse(String? wire) =>
      VatTab.values.where((t) => t.name == wire).firstOrNull ?? registry;
}

/// «ПДВ»: tax invoice registry with ЄРПН statuses, registration deadlines,
/// the СЕА ПДВ balance, the VAT declaration of the working period and the
/// payer's data table.
class VatPage extends ConsumerStatefulWidget {
  const VatPage({
    super.key,
    this.initialTab = VatTab.registry,
    this.initialAction,
  });

  final VatTab initialTab;

  /// The title bar action to run once the page opens (`action=` in the route):
  /// with `importIncoming`, the «Імпорт вхідних ПН і РК (XML)» processor of
  /// «Усе в розділі» and of Ctrl+K opens the page and the file picker together.
  /// An unknown value does nothing.
  final String? initialAction;

  @override
  ConsumerState<VatPage> createState() => _VatPageState();
}

class _VatPageState extends ConsumerState<VatPage> {
  /// [VatPage.initialAction] has not run yet: it runs once, after the frame in
  /// which the organization is known (the page may open before the list of
  /// organizations arrives).
  late bool _pendingImport = widget.initialAction == 'importIncoming';

  @override
  Widget build(BuildContext context) {
    final initialTab = widget.initialTab;
    final org = ref.watch(activeOrganizationProvider);
    if (org.value?.id case final id? when _pendingImport) {
      _pendingImport = false;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(_importIncoming(context, ref, id));
      });
    }
    final period = ref.watch(workingPeriodProvider);
    // The title bar actions: on a phone the import stays a button and the two
    // registers go into «⋮» (the page frame's `ActionFold`), because three
    // buttons would take two lines there.
    return AppTabController(
      length: VatTab.values.length,
      initialIndex: initialTab.index,
      child: Builder(
        builder: (context) {
          final tabs = AppTabController.of(context);
          return ListenableBuilder(
            listenable: tabs,
            builder: (context, page) => ActionHost(
              actions: _actions(
                context,
                ref,
                org.value?.id,
                registry: tabs.index == VatTab.registry.index,
              ),
              child: page!,
            ),
            child: PageFrame(
              title: 'ПДВ',
              subtitle: '${org.value?.name ?? ''} • ${period.label}',
              actions: const [ActionButtons()],
              child: AsyncView(
                value: org,
                onRetry: () => ref.invalidate(organizationsProvider),
                data: (o) {
                  final id = o?.id;
                  if (id == null) {
                    return const EmptyState(
                      icon: DsIcons.companyOff,
                      message: 'Немає організацій. Створіть організацію в довідниках.',
                    );
                  }
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      AppTabBar.page(
                        tabs: [
                          for (final t in VatTab.values)
                            AppTab(
                              t.label,
                              key: Key('vat-tab-${t.name}'),
                              icon: t.icon,
                            ),
                        ],
                      ),
                      Expanded(
                        child: AppTabView(
                          children: [
                            TaxInvoiceRegistry(org: id, period: period),
                            VatDeadlinesView(org: id, period: period),
                            SeaBalanceView(org: id, period: period),
                            VatDeclarationView(org: id, period: period),
                            VatDataTableView(org: id),
                          ],
                        ),
                      ),
                    ],
                  );
                },
              ),
            ),
          );
        },
      ),
    );
  }

  /// «Імпорт вхідних ПН і РК (XML)» (of the registry tab, with an organization;
  /// the main one of the title bar, outlined: the step of the period is the
  /// filled button of the registry) and the module's reports «Реєстр виданих
  /// ПН» and «Реєстр отриманих ПН».
  List<AppAction> _actions(
    BuildContext context,
    WidgetRef ref,
    String? org, {
    required bool registry,
  }) => [
    if (registry && org != null)
      AppAction(
        id: 'importIncoming',
        label: 'Імпорт вхідних ПН і РК (XML)',
        icon: DsIcons.upload,
        primary: true,
        quiet: true,
        run: () async {
          await _importIncoming(context, ref, org);
          return null;
        },
      ),
    AppAction(
      id: 'registerOut',
      label: 'Реєстр виданих ПН',
      run: () async {
        context.go(AppRoutes.report('vat.register_out', run: true));
        return null;
      },
    ),
    AppAction(
      id: 'registerIn',
      label: 'Реєстр отриманих ПН',
      run: () async {
        context.go(AppRoutes.report('vat.register_in', run: true));
        return null;
      },
    ),
  ];
}

/// «Імпорт вхідних ПН і РК (XML)»: the DPS XML files (or a ZIP of them) that
/// M.E.Doc or the Електронний кабінет provides for received documents → the
/// options → the check of the files (what the import will do with each) →
/// «Імпортувати» → a table of what was created.
Future<void> _importIncoming(
  BuildContext context,
  WidgetRef ref,
  String org,
) async {
  final files = await ref.read(incomingFilesPickerProvider)();
  if (files.isEmpty || !context.mounted) return;
  final api = ref.read(vatApiProvider);
  final checked = await showIncomingImportDialog(
    context,
    api: api,
    org: org,
    files: files,
  );
  if (checked == null || !context.mounted) return;
  final result = await showIncomingCheckDialog(
    context,
    api: api,
    org: org,
    checked: checked,
  );
  if (result == null || !context.mounted) return;
  await showIncomingImportResultDialog(context, result: result);
}
