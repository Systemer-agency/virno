import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';

/// The accounting or tax amounts of an asset on a date.
class AssetBalances {
  const AssetBalances({
    required this.cost,
    required this.accumulated,
    required this.bookValue,
    this.method = '',
    this.usefulLife,
    this.residualValue,
    this.heldBookValue,
  });

  factory AssetBalances.fromJson(JsonReader r) => AssetBalances(
    cost: r.optString('cost') ?? '0.00',
    accumulated: r.optString('accumulated') ?? '0.00',
    bookValue: r.optString('bookValue') ?? '0.00',
    method: r.optString(r'method$') ?? r.stringOr('method', ''),
    usefulLife: r.optInt('usefulLife'),
    residualValue: r.optString('residualValue'),
    heldBookValue: r.optString('heldBookValue'),
  );

  /// The accounting data of a card without its own estimates
  /// (`estimates: false`): the write-off method, with no useful life and no
  /// residual value.
  factory AssetBalances.writtenOff(JsonReader r) => AssetBalances(
    cost: r.optString('cost') ?? '0.00',
    accumulated: r.optString('accumulated') ?? '0.00',
    bookValue: r.optString('bookValue') ?? '0.00',
    method: r.optString(r'method$') ?? '',
  );

  final String cost;
  final String accumulated;
  final String bookValue;

  /// Depreciation method label.
  final String method;

  /// Useful life, months.
  final int? usefulLife;
  final String? residualValue;

  /// Tax part of an asset held for sale: its book residual value on the day
  /// of the reclassification, kept for the row 1.1.2 of the disposal from
  /// 286; `null` otherwise.
  final String? heldBookValue;
}

/// `assets.card.get`: state of a fixed asset on a date.
class AssetCard {
  const AssetCard({
    required this.statusLabel,
    required this.accounting,
    required this.tax,
    this.inventoryNumber = '',
    this.commissionedOn,
    this.disposedOn,
    this.account = '',
    this.depreciationAccount = '',
    this.expenseAccount = '',
    this.monthsUsed = 0,
    this.taxGroup = '',
    this.capitalInvestments,
  });

  factory AssetCard.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final tax = JsonReader(r.mapOr('tax'));
    return AssetCard(
      statusLabel: r.optString(r'status$') ?? r.stringOr('status', ''),
      inventoryNumber: r.stringOr('inventoryNumber', ''),
      commissionedOn: r.optString('commissionedOn'),
      disposedOn: r.optString('disposedOn'),
      account: r.stringOr('account', ''),
      depreciationAccount: r.stringOr('depreciationAccount', ''),
      expenseAccount: r.stringOr('expenseAccount', ''),
      monthsUsed: r.intOr('monthsUsed', 0),
      capitalInvestments: r.optString('capitalInvestments'),
      // A card without its own estimates (111, 112, 101: `estimates`) has no
      // useful life and no residual value in accounting; `method$` says how its
      // cost is written off.
      accounting: r.boolOr('estimates', true)
          ? AssetBalances.fromJson(r)
          : AssetBalances.writtenOff(r),
      tax: AssetBalances.fromJson(tax),
      taxGroup: tax.optString(r'group$') ?? tax.stringOr('group', ''),
    );
  }

  final String statusLabel;
  final String inventoryNumber;
  final String? commissionedOn;
  final String? disposedOn;
  final String account;
  final String depreciationAccount;
  final String expenseAccount;
  final int monthsUsed;
  final String? capitalInvestments;
  final AssetBalances accounting;
  final AssetBalances tax;
  final String taxGroup;
}

/// One month of `assets.depreciationSchedule.get`.
class ScheduleRow {
  const ScheduleRow({
    required this.period,
    required this.accounting,
    required this.accountingAccumulated,
    required this.bookValue,
    required this.tax,
    required this.taxAccumulated,
    required this.taxBookValue,
  });

  factory ScheduleRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    String a(String k) => r.optString(k) ?? '0.00';
    return ScheduleRow(
      period: r.stringOr('period', ''),
      accounting: a('accounting'),
      accountingAccumulated: a('accountingAccumulated'),
      bookValue: a('bookValue'),
      tax: a('tax'),
      taxAccumulated: a('taxAccumulated'),
      taxBookValue: a('taxBookValue'),
    );
  }

  /// `YYYY-MM`.
  final String period;
  final String accounting;
  final String accountingAccumulated;
  final String bookValue;
  final String tax;
  final String taxAccumulated;
  final String taxBookValue;
}

/// `assets.depreciationSchedule.get`: planned depreciation by month.
class AssetSchedule {
  const AssetSchedule({required this.rows, this.planned = false, this.note});

  factory AssetSchedule.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AssetSchedule(
      rows: [for (final j in r.mapList('rows')) ScheduleRow.fromJson(j)],
      planned: r.boolOr('planned', false),
      note: r.optString('note'),
    );
  }

  final List<ScheduleRow> rows;

  /// The asset is not in use yet: the schedule is a plan from the
  /// commissioning.
  final bool planned;
  final String? note;
}

/// One asset of `assets.depreciation.preview`.
class DepreciationLine {
  const DepreciationLine({
    required this.assetId,
    required this.asset,
    required this.inventoryNumber,
    required this.method,
    required this.expenseAccount,
    required this.cost,
    required this.accumulatedBefore,
    required this.accounting,
    required this.tax,
  });

  factory DepreciationLine.fromJson(JsonMap json) {
    final r = JsonReader(json);
    String a(String k) => r.optString(k) ?? '0.00';
    return DepreciationLine(
      assetId: r.optString('asset'),
      asset: r.optString(r'asset$') ?? r.stringOr('asset', ''),
      inventoryNumber: r.stringOr('inventoryNumber', ''),
      method: r.optString(r'method$') ?? r.stringOr('method', ''),
      expenseAccount: r.stringOr('expenseAccount', ''),
      cost: a('cost'),
      accumulatedBefore: a('accumulatedBefore'),
      accounting: a('accounting'),
      tax: a('tax'),
    );
  }

  /// The id of the asset (`asset`): the row opens its card.
  final String? assetId;

  /// The name of the asset (`asset$`).
  final String asset;
  final String inventoryNumber;
  final String method;
  final String expenseAccount;
  final String cost;
  final String accumulatedBefore;
  final String accounting;
  final String tax;
}

/// `assets.depreciation.preview`: depreciation of a month, not recorded.
class DepreciationPreview {
  const DepreciationPreview({
    required this.rows,
    required this.totalAccounting,
    required this.totalTax,
    this.diagnostics = const [],
  });

  factory DepreciationPreview.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final totals = JsonReader(r.mapOr('totals'));
    return DepreciationPreview(
      rows: [for (final j in r.mapList('rows')) DepreciationLine.fromJson(j)],
      totalAccounting: totals.optString('accounting') ?? '0.00',
      totalTax: totals.optString('tax') ?? '0.00',
      diagnostics: [
        for (final d in r.mapList('diagnostics')) Diagnostic.fromJson(d),
      ],
    );
  }

  final List<DepreciationLine> rows;
  final String totalAccounting;
  final String totalTax;
  final List<Diagnostic> diagnostics;
}

/// Receipts, commissioning, depreciation, disposals and closing the month
/// change the card and the schedule of [asset].
bool _changesAsset(ChangeNotification c, String asset) =>
    c.isDocument || c.kind == AuditEntity.closing || c.id == asset;

final assetCardProvider = FutureProvider.autoDispose
    .family<AssetCard, ({String asset, String date})>((ref, key) async {
      reloadOnChanges(ref, (c) => _changesAsset(c, key.asset));
      final json = await ref.watch(rpcProvider).call('assets.card.get', {
        'asset': key.asset,
        'date': key.date,
      });
      return AssetCard.fromJson(asJsonMap(json, 'assets.card.get'));
    });

final assetScheduleProvider = FutureProvider.autoDispose
    .family<AssetSchedule, String>((ref, asset) async {
      reloadOnChanges(ref, (c) => _changesAsset(c, asset));
      final json = await ref.watch(rpcProvider).call(
        'assets.depreciationSchedule.get',
        {'asset': asset},
      );
      return AssetSchedule.fromJson(
        asJsonMap(json, 'assets.depreciationSchedule.get'),
      );
    });

final depreciationPreviewProvider = FutureProvider.autoDispose
    .family<DepreciationPreview, ({String org, String period})>((
      ref,
      key,
    ) async {
      final json = await ref.watch(rpcProvider).call(
        'assets.depreciation.preview',
        {'org': key.org, 'period': key.period},
      );
      return DepreciationPreview.fromJson(
        asJsonMap(json, 'assets.depreciation.preview'),
      );
    });
