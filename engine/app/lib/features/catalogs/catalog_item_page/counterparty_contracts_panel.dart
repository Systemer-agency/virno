import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/catalog_columns.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../shell/routes.dart';
import '../../../core/ui/actions/push_page.dart';

/// Catalog types of the counterparty card's «Договори» panel.
const counterpartyCatalog = 'counterparty';
const contractCatalog = 'contract';

/// The field of a contract that names its counterparty: the owner of the
/// subordinate catalog (`CatalogTypeMeta.owner`).
String _ownerField(CatalogTypeMeta? contract) =>
    contract?.owner?.field ?? counterpartyCatalog;

/// Address of a new contract of [counterparty]: the contract form fills
/// «Контрагент» from the query (`?counterparty=<id>`), as «Створити» in the
/// counterparty card of BAS does.
String newContractOf(String counterparty) =>
    Uri.parse(AppRoutes.newCatalogItem(contractCatalog))
        .replace(queryParameters: {'counterparty': counterparty})
        .toString();

/// The contracts of a counterparty with an organization
/// (`catalog.list {dataIn}`), read again when a catalog changes.
final _contractsProvider = FutureProvider.autoDispose
    .family<ChoicePaged<CatalogItem>, ({String counterparty, String? org})>((
      ref,
      key,
    ) async {
      reloadOnChanges(ref, (c) => c.isCatalog || c.entity == contractCatalog);
      final meta = await ref.watch(catalogTypeProvider(contractCatalog).future);
      return ref
          .watch(apiProvider)
          .catalogList(
            type: contractCatalog,
            org: key.org,
            dataIn: {
              _ownerField(meta): [key.counterparty],
            },
            limit: 500,
          );
    });

/// «Договори» beside a saved counterparty card: the contracts of the
/// counterparty with the active organization. Enter or a double click opens
/// a contract; Ins or «Створити договір» opens a new one with the
/// counterparty filled in.
class CounterpartyContractsPanel extends ConsumerWidget {
  const CounterpartyContractsPanel({super.key, required this.counterparty});

  final String counterparty;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (
      counterparty: counterparty,
      org: ref.watch(activeOrgIdProvider),
    );
    final value = ref.watch(_contractsProvider(key));
    final meta = ref.watch(catalogTypeProvider(contractCatalog)).value;
    final items = value.value?.items ?? const <CatalogItem>[];
    // The contract list's «Створити» comes from the server (`availableActions`
    // of `catalog.list`): without the right it is disabled, with the reason.
    final list = value.value?.actions ?? AvailableActions.unknown;
    final createId = StandardCommand.create.id;
    final total = value.value?.total ?? 0;
    // Every row has this counterparty, so its column would tell nothing.
    final own = meta?.fields
        .where((f) => f.name == _ownerField(meta))
        .firstOrNull
        ?.label;
    final columns = [
      for (final c in catalogColumns(meta))
        if (c.label != own) c,
    ];
    final org = ref.watch(activeOrganizationProvider).value?.name;
    final more = total > items.length
        ? ' (показано ${items.length} з $total)'
        : '';
    return ActionHost(
      actions: [
        AppAction(
          id: 'createContract',
          label: 'Створити договір',
          icon: DsIcons.add,
          shortcut: AppCommands.create,
          enabled: list.isEnabled(createId),
          disabledReason: list.reasonOf(createId),
          run: () async {
            await pushPage(context, newContractOf(counterparty));
            return null;
          },
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(
              DsSpace.xl,
              DsSpace.md,
              DsSpace.xl,
              DsSpace.xs,
            ),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    org == null
                        ? 'Договори$more'
                        : 'Договори з організацією $org$more',
                    style: SectionTitle.styleOf(context),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                const ActionButtons(),
              ],
            ),
          ),
          Expanded(
            child: AsyncView<ChoicePaged<CatalogItem>>(
              value: value,
              onRetry: () => ref.invalidate(_contractsProvider(key)),
              data: (page) => DenseTable<CatalogItem>(
                key: const Key('counterparty-contracts'),
                columns: columns,
                rows: page.items,
                sortPrefsId: 'counterpartyCard.contracts',
                rowKey: (c) => c.id,
                emptyText:
                    'Договорів немає. '
                    '${AppCommands.withKey(context, 'Створіть договір', AppCommands.create)}.',
                rowTextStyle: (context, c) => c.deletionMark
                    ? GridStyle.of(context).deletedRowText
                    : null,
                onActivate: (_, c) => unawaited(
                  context.push(AppRoutes.catalogItem(contractCatalog, c.id!)),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
