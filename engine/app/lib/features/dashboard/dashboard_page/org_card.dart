import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/data_display.dart';
import '../../../shell/routes.dart';

// --- organization ------------------------------------------------------------

class DashboardOrgCard extends ConsumerWidget {
  const DashboardOrgCard({super.key, required this.org, this.opens = true});

  final CatalogItem org;

  /// The user may view the organizations catalog, so the organization's card
  /// opens from here (what the user cannot view is not offered).
  final bool opens;

  /// The key details the card shows; the rest are in the organization's card
  /// («Усі реквізити →»). Each entry is a list of alternatives, and the first
  /// filled field is shown.
  static const keyFields = [
    ['edrpou'],
    ['ipn'],
    ['vatPayer'],
    ['taxSystem'],
    ['taxOffice'],
    ['director', 'directorName'],
    ['accountantName'],
  ];

  /// Labels shorter than the catalog's own ones (two columns of them).
  static const _labels = {
    'edrpou': 'ЄДРПОУ / РНОКПП',
    'ipn': 'ІПН',
    'taxOffice': 'ДПІ',
    'director': 'Керівник',
    'directorName': 'Керівник',
    'accountantName': 'Головний бухгалтер',
  };

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final meta = ref.watch(catalogTypeProvider(organizationCatalog)).value;
    final byName = {
      for (final f in meta?.fields ?? const <FieldMeta>[]) f.name: f,
    };
    final lines = <(String, String)>[
      ('Найменування', org.name),
      for (final names in keyFields)
        if (_first(names, byName) case (final f, final v))
          (_labels[f.name] ?? f.label, v),
    ];
    void open() => unawaited(
      context.push(AppRoutes.catalogItem(organizationCatalog, org.id!)),
    );
    return TitledCard(
      key: const Key('dash-org'),
      title: 'Організація',
      icon: Icons.business_outlined,
      actions: [
        if (opens)
          keyedAction(
            TextButton(
              key: const Key('dash-org-all'),
              onPressed: open,
              child: const Text('Усі реквізити →'),
            ),
          ),
      ],
      child: LayoutBuilder(
        builder: (context, box) {
          Widget part(List<(String, String)> lines) => KeyValueList(
            items: [for (final (label, value) in lines) KeyValue(label, value)],
          );
          if (box.maxWidth < _twoColumnsFrom) return part(lines);
          final half = (lines.length + 1) ~/ 2;
          return Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Expanded(child: part(lines.sublist(0, half))),
              const SizedBox(width: DsSpace.xxl),
              Expanded(child: part(lines.sublist(half))),
            ],
          );
        },
      ),
    );
  }

  /// The width from which the details take two columns, so the card is a strip
  /// under the panels and not a tall column of short lines.
  static const double _twoColumnsFrom = 700;

  (FieldMeta, String)? _first(List<String> names, Map<String, FieldMeta> meta) {
    for (final n in names) {
      final f = meta[n];
      if (f == null) continue;
      final v = displayFieldValue(f, org.data);
      if (v.isNotEmpty) return (f, v);
    }
    return null;
  }
}
