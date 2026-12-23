import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/routes.dart';

/// Kinds of objects of taxation a fixed asset can become, by the card's
/// account: 101, 103 or 105.
const taxObjectKinds = <(String, String, String)>[
  ('localtax.land_plot', 'Земельна ділянка', 'Плата за землю (рахунок 101)'),
  (
    'localtax.real_estate',
    'Об\'єкт нерухомості',
    'Податок на нерухоме майно, відмінне від земельної ділянки (рахунок 103)',
  ),
  ('vehicle', 'Легковий автомобіль', 'Транспортний податок (рахунок 105)'),
];

/// The address of a new object of taxation filled from the draft of
/// `localtax.taxObject.new` (`?asset=…&expenseAccount=…`, the prefill of
/// a new catalog item; flags as `true` / `false`).
String taxObjectLocation(String kind, JsonMap data) => Uri(
  path: '${AppRoutes.catalog(kind)}/new',
  queryParameters: {
    for (final e in data.entries)
      if (e.value is String && (e.value as String).isNotEmpty)
        e.key: e.value as String
      else if (e.value is bool)
        e.key: '${e.value}',
  },
).toString();

/// Where a `localtax.taxObject.new` draft opens: the existing card if the asset
/// already has one (a vehicle is a single card for the waybills and the
/// transport tax), otherwise a new card filled from the draft.
String taxObjectDraftLocation(String kind, JsonMap draft) {
  final id = draft['id'];
  if (id is String && id.isNotEmpty) return AppRoutes.catalogItem(kind, id);
  return taxObjectLocation(kind, asJsonMap(draft['data'] ?? const {}, 'data'));
}

/// «Створити об'єкт оподаткування» for a fixed asset [asset]: a choice of the
/// kind, then a new object card with the link to the asset and the asset's
/// expense account, item and division, or the existing card of a vehicle (a
/// single card for the waybills and the transport tax). Returns the snack bar
/// text (`null` if there is nothing to say or the choice was cancelled); a
/// server error is thrown, and the caller runs this as an action (`runAction`).
Future<String?> createTaxObject(
  BuildContext context,
  WidgetRef ref,
  String asset,
) async {
  final kind = await showAppDialog<String>(
    context,
    builder: (_) => DrillMenuDialog<String>(
      key: const Key('tax-object-kind'),
      title: 'Об\'єкт оподаткування з основного засобу',
      options: [
        for (final (code, label, hint) in taxObjectKinds)
          DrillMenuOption(value: code, label: label, subtitle: hint),
      ],
    ),
  );
  if (kind == null || !context.mounted) return null;
  final draft = asJsonMap(
    await ref.read(rpcProvider).call('localtax.taxObject.new', {
      'asset': asset,
      'kind': kind,
    }),
    'localtax.taxObject.new',
  );
  if (!context.mounted) return null;
  context.go(taxObjectDraftLocation(kind, draft));
  return draft['id'] is String
      ? 'Картка цього транспортного засобу вже є: позначте в ній '
            '«Транспортний податок» і заповніть розділ'
      : null;
}
