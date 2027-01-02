import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/routes.dart';
import '../../documents/document_status.dart';

/// How many of a party's documents the card reads at a time.
const partyDocumentsLimit = 500;

/// The documents of a party read for a card ([partyDocumentsProvider]).
class PartyDocuments {
  const PartyDocuments({
    required this.items,
    required this.total,
    this.roles = true,
    this.supported = true,
  });

  final List<DocListItem> items;

  /// All the documents of the party; more than [items] when the card read
  /// the first [partyDocumentsLimit] only.
  final int total;

  /// Whether the server gives the party's role in each document
  /// (`doc.list {party}`); `false` for an older server: the documents where the
  /// counterparty is the party of the deal (`doc.list {counterparty}`), without
  /// the role.
  final bool roles;

  /// `false` if an older server cannot list the documents of this kind of party
  /// (an employee), so nothing was read.
  final bool supported;
}

/// The key of [partyDocumentsProvider]: the party (a counterparty or employee
/// id), the organization, and whether a server without `doc.list {party}` can
/// still find the documents by the party of the deal (for a counterparty,
/// `doc.list {counterparty}`).
typedef PartyDocumentsKey = ({String party, String? org, bool dealFallback});

/// The documents where the item is a party in any header or row field, in any
/// role (`doc.list {party}`), read again when a document changes. An older
/// server answers `party` with 1001; then the result is the documents where the
/// counterparty is the party of the deal, without roles, or none for an
/// employee.
final partyDocumentsProvider = FutureProvider.autoDispose
    .family<PartyDocuments, PartyDocumentsKey>((ref, key) async {
      reloadOnChanges(ref, (c) => c.isDocument);
      final api = ref.watch(apiProvider);
      try {
        final page = await api.docList(
          org: key.org,
          party: key.party,
          limit: partyDocumentsLimit,
        );
        return PartyDocuments(items: page.items, total: page.total);
      } on RpcException catch (e) {
        // «Невідомий параметр «party»» of a server before the roles
        if (!e.isValidation ||
            ValidationErrors.of(e).forField('party').isEmpty) {
          rethrow;
        }
      }
      if (!key.dealFallback) {
        return const PartyDocuments(items: [], total: 0, supported: false);
      }
      final page = await api.docList(
        org: key.org,
        counterparty: key.party,
        limit: partyDocumentsLimit,
      );
      return PartyDocuments(items: page.items, total: page.total, roles: false);
    }, retry: _noRetry);

/// An error is shown immediately with «Повторити», as everywhere in the app
/// (`main.dart`), even in a scope without that default.
Duration? _noRetry(int retryCount, Object error) => null;

/// «Документи» on a saved counterparty or employee card: every document of the
/// active organization where the item is a party, with its role in each
/// («Покупець», «Постачальник», «Працівник»). Enter, F2 or a double click opens
/// the document; clicking a column header sorts. Like «Документи по
/// контрагенту» on the card in BAS.
class PartyDocumentsPanel extends ConsumerWidget {
  const PartyDocumentsPanel({
    super.key,
    required this.party,
    this.org,
    this.dealFallback = false,
  });

  /// The id of the counterparty or the employee.
  final String party;

  /// The organization of the documents: the own one of an item of an
  /// `orgScoped` catalog (an employee); `null` means the active organization.
  final String? org;

  /// With an older server, list the documents of [party] as the party of
  /// the deal (a counterparty).
  final bool dealFallback;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final orgId = org ?? ref.watch(activeOrgIdProvider);
    final key = (party: party, org: orgId, dealFallback: dealFallback);
    final value = ref.watch(partyDocumentsProvider(key));
    final docs = value.value;
    final recorded = ref.watch(recordedTypesProvider);
    final orgName = ref
        .watch(organizationsProvider)
        .value
        ?.where((o) => o.id == orgId)
        .firstOrNull
        ?.name;
    final more = docs != null && docs.total > docs.items.length
        ? ' (показано ${docs.items.length} з ${docs.total})'
        : '';
    final notice = switch (docs) {
      PartyDocuments(supported: false) => const NoticeBanner(
        key: Key('party-documents-unsupported'),
        tone: StatusTone.info,
        dense: true,
        strip: true,
        text:
            'Документи працівника покаже оновлений сервер програми: ця '
            'версія не шукає документи за стороною.',
      ),
      PartyDocuments(roles: false) => const NoticeBanner(
        key: Key('party-documents-no-roles'),
        tone: StatusTone.info,
        dense: true,
        strip: true,
        text:
            'Сервер ще не повідомляє ролей сторін: показано документи, де '
            'контрагент — сторона угоди, без його ролі й без документів, де '
            'він стоїть в іншому полі чи в рядках.',
      ),
      _ => null,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            DsSpace.xl,
            DsSpace.md,
            DsSpace.xl,
            DsSpace.xs,
          ),
          child: Text(
            orgName == null
                ? 'Документи$more'
                : 'Документи з організацією $orgName$more',
            style: SectionTitle.styleOf(context),
            overflow: TextOverflow.ellipsis,
          ),
        ),
        ?notice,
        Expanded(
          // A table without buttons, like «Договори» beside it: focus arriving
          // with the tab (Ctrl+PgDn) lands in the rows, and Enter, F2 or a
          // double click opens the document (`DenseTable`).
          child: AsyncView<PartyDocuments>(
            value: value,
            onRetry: () => ref.invalidate(partyDocumentsProvider(key)),
            data: (docs) => DenseTable<DocListItem>(
              key: const Key('party-documents'),
              sortPrefsId: 'partyCard.documents',
              rows: docs.items,
              // A document may name the party in more than one field.
              rowKey: (d) => (d.id, d.partyField, d.partyRole),
              emptyText: docs.supported ? 'Документів немає' : '',
              rowTextStyle: (context, d) =>
                  d.deletionMark ? GridStyle.of(context).deletedRowText : null,
              onActivate: (_, d) =>
                  unawaited(pushPage(context, AppRoutes.document(d.id))),
              columns: [
                GridColumn(
                  role: docStateRole(
                    docs.items.any(
                      (d) =>
                          !d.deletionMark &&
                          docListState(
                            d.status,
                            postable: !recorded.contains(d.type),
                          ).isNotEmpty,
                    ),
                  ),
                  label: '',
                  title: 'Стан',
                  value: (d) => d.deletionMark
                      ? ''
                      : docListState(
                          d.status,
                          postable: !recorded.contains(d.type),
                        ),
                  tooltip: (d) => docStatusLook(
                    d.status,
                    deletionMark: d.deletionMark,
                    postable: !recorded.contains(d.type),
                  ).label,
                  id: 'status',
                  builder: (context, d) => DocStatusBadge(
                    status: d.status,
                    deletionMark: d.deletionMark,
                    postable: !recorded.contains(d.type),
                    listed: true,
                    withTooltip: false,
                  ),
                ),
                GridColumn(
                  role: ColumnRole.date,
                  label: 'Дата',
                  value: (d) => Fmt.date(d.date),
                  id: 'date',
                ),
                GridColumn(
                  role: ColumnRole.code,
                  label: DocNumber.label,
                  value: (d) => d.number,
                  id: 'number',
                ),
                GridColumn(
                  label: 'Вид документа',
                  value: (d) => d.typeLabel,
                  flex: 3,
                  id: 'type',
                ),
                if (docs.roles)
                  GridColumn(
                    label: 'Роль',
                    value: (d) => d.partyRoleLabel ?? '',
                    flex: 2,
                    id: 'role',
                  ),
                GridColumn(
                  role: ColumnRole.amount,
                  label: 'Сума',
                  value: (d) => Fmt.amountIn(d.total, d.currency),
                  id: 'total',
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
