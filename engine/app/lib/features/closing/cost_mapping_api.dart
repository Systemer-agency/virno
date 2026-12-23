import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/meta.dart';
import '../../core/models/meta_model.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/session_epoch.dart';
import '../../core/rpc/rpc_client.dart';

/// The method that writes a row of «Відповідність витрат класу 8» from a
/// date (`costs.mapping.set`); without a cost address the row stops acting
/// from the date.
const costMappingSetMethod = 'costs.mapping.set';

/// The method that reads the rows (`costs.mapping.list`): those in force on a
/// date or, without a date, every change of every row.
const costMappingListMethod = 'costs.mapping.list';

/// The catalogs used in a row's key.
const expenseItemCatalog = 'expense_item';
const divisionCatalog = 'division';

/// The catalog of the values of an address's analytic types.
const analyticObjectCatalog = 'analytic_object';

/// The value of a record, «Адреса витрат»: the account and the analytic-type
/// values keyed by type code
/// (`{"account": "93", "analytics": {"user.t1": id}}`).
const costMappingAddress = 'expense';

/// The information register of the rows (`meta.infoRegisters`): its
/// dimensions and value are the fields of a row, with the choice the
/// register declares (the form `register:cost_mapping`).
const costMappingRegister = 'cost_mapping';

/// A row's fields as the model describes them: «Стаття витрат» (an item or a
/// group of items), «Підрозділ (центр витрат)», «Адреса витрат» (a subaccount
/// under 23, 91–94 and the analytic types on it), with the server's labels and
/// choices.
final costMappingFieldsProvider = FutureProvider.autoDispose<List<FieldMeta>>((
  ref,
) async {
  keepForSession(ref);
  return infoRegisterForm(await metaModelOf(ref), costMappingRegister);
});

/// One record of «Відповідність витрат класу 8» (the dated information register
/// `cost_mapping`): the expense item and (or) the division → the cost address
/// to which month closing writes off class 8 expenses from [validFrom]. The
/// address is the function account and the values of the analytic types the
/// organization keeps on it (closing puts them on the account's side). A record
/// without [account] makes the row stop acting from [validFrom] (Інструкція
/// № 291, клас 8).
class CostMappingRow {
  const CostMappingRow({
    required this.validFrom,
    this.expenseItem,
    this.division,
    this.account,
    this.analytics = const {},
    this.expenseItemName,
    this.divisionName,
    this.analyticsNames = const {},
  });

  /// A row of `costs.mapping.list` / `costs.mapping.set`.
  factory CostMappingRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final address = switch (json[costMappingAddress]) {
      final Map<String, Object?> m => m,
      _ => const <String, Object?>{},
    };
    final a = JsonReader(address);
    return CostMappingRow(
      expenseItem: r.optString('expenseItem'),
      division: r.optString('division'),
      account: a.optString('account'),
      analytics: {
        for (final e in (switch (address['analytics']) {
          final Map<String, Object?> m => m,
          _ => const <String, Object?>{},
        }).entries)
          if (e.value case final String id) e.key: id,
      },
      validFrom: r.stringOr('validFrom', ''),
    );
  }

  /// The expense item or a group of items; `null` means any.
  final String? expenseItem;

  /// The division (cost centre); `null` means any.
  final String? division;

  /// The address's function account (23, 91–94); `null` means the row stops
  /// acting.
  final String? account;

  /// The address's analytic-type values: type code → value id.
  final Map<String, String> analytics;

  /// `YYYY-MM-DD`: the date the record acts from.
  final String validFrom;

  /// The names of [expenseItem] and [division] as the server shows them (`null`
  /// if there is no such item or the user may not see it).
  final String? expenseItemName;
  final String? divisionName;

  /// The names of the [analytics] values, keyed by id.
  final Map<String, String> analyticsNames;

  /// The record ends the row from [validFrom].
  bool get ended => account == null;

  /// The row key: the expense item and the division.
  (String?, String?) get key => (expenseItem, division);

  CostMappingRow named({
    String? expenseItemName,
    String? divisionName,
    Map<String, String> analyticsNames = const {},
  }) => CostMappingRow(
    validFrom: validFrom,
    expenseItem: expenseItem,
    division: division,
    account: account,
    analytics: analytics,
    expenseItemName: expenseItemName,
    divisionName: divisionName,
    analyticsNames: analyticsNames,
  );
}

/// Typed calls of `costs.mapping.*`.
class CostMappingApi {
  const CostMappingApi(this.rpc);

  final Rpc rpc;

  /// The rows of [org] in force on [date]; without a date, every record of
  /// every row (the history), by key and date.
  Future<List<CostMappingRow>> list(String org, {String? date}) async {
    final json = asJsonMap(
      await rpc.call(costMappingListMethod, {'org': org, 'date': ?date}),
      costMappingListMethod,
    );
    return [
      for (final r in JsonReader(json).mapList('rows'))
        CostMappingRow.fromJson(r),
    ];
  }

  /// Writes the row of [expenseItem] and (or) [division] from [validFrom]: the
  /// address [account] with the [analytics] values of its types; without
  /// [account] the row stops acting from that date. Writing the same key and
  /// date replaces the record (to fix a mistake). Field errors are 1001 at
  /// `validFrom`, `expenseItem`, `division`, `expense.account`,
  /// `expense.analytics.<код виду>`; a date in a closed period is 1002.
  Future<CostMappingRow> set(
    String org, {
    required String validFrom,
    String? expenseItem,
    String? division,
    String? account,
    Map<String, String> analytics = const {},
  }) async => CostMappingRow.fromJson(
    asJsonMap(
      await rpc.call(costMappingSetMethod, {
        'org': org,
        'validFrom': validFrom,
        'expenseItem': ?expenseItem,
        'division': ?division,
        if (account != null)
          costMappingAddress: {
            'account': account,
            if (analytics.isNotEmpty) 'analytics': analytics,
          },
      }),
      costMappingSetMethod,
    ),
  );
}

final costMappingApiProvider = Provider<CostMappingApi>(
  (ref) => CostMappingApi(ref.watch(rpcProvider)),
);

/// Key of [costMappingRowsProvider]: the organization and the date for the rows
/// in force (`null` for every change).
typedef CostMappingQuery = ({String org, String? date});

/// The rows of «Відповідність витрат класу 8» with the names of their expense
/// items, divisions and address values (`catalog.get`, once per item). Renaming
/// an item reloads them; after writing a row, the page reloads them itself (the
/// server sends no change notification for the register).
final costMappingRowsProvider = FutureProvider.autoDispose
    .family<List<CostMappingRow>, CostMappingQuery>((ref, q) async {
      reloadOnChanges(ref, (c) => c.isCatalog);
      final rows = await ref
          .watch(costMappingApiProvider)
          .list(q.org, date: q.date);
      final api = ref.watch(apiProvider);
      Future<String?> nameOf(String type, String id) async {
        try {
          return (await api.catalogGet(type, id)).display;
        } on RpcException catch (e) {
          if (e.isNotFound || e.isForbidden || e.isValidation) return null;
          rethrow;
        }
      }

      final wanted = {
        for (final r in rows) ...[
          if (r.expenseItem case final id?) (expenseItemCatalog, id),
          if (r.division case final id?) (divisionCatalog, id),
          for (final id in r.analytics.values) (analyticObjectCatalog, id),
        ],
      }.toList();
      final names = await Future.wait([
        for (final (type, id) in wanted) nameOf(type, id),
      ]);
      final byId = {for (final (i, k) in wanted.indexed) k: names[i]};
      return [
        for (final r in rows)
          r.named(
            expenseItemName: byId[(expenseItemCatalog, r.expenseItem)],
            divisionName: byId[(divisionCatalog, r.division)],
            analyticsNames: {
              for (final id in r.analytics.values)
                id: ?byId[(analyticObjectCatalog, id)],
            },
          ),
      ];
    });
