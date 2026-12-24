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
  const DashboardOrgCard({
    super.key,
    required this.org,
    this.opens = true,
    this.strip = false,
  });

  final CatalogItem org;

  /// The user may view the organizations catalog, so the organization's card
  /// opens from here (what the user cannot view is not offered).
  final bool opens;

  /// The details side by side over the whole width (a wide window), not one
  /// under another.
  final bool strip;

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

  /// Labels shorter than the catalog's own ones (the card is narrow).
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
    final all = keyedAction(
      TextButton(
        key: const Key('dash-org-all'),
        onPressed: open,
        child: const Text('Усі реквізити →'),
      ),
    );
    return TitledCard(
      key: const Key('dash-org'),
      title: 'Організація',
      icon: Icons.business_outlined,
      actions: [
        if (opens && strip) all,
        if (opens)
          ToolbarIconButton(
            key: const Key('dash-org-open'),
            tooltip: 'Відкрити картку організації',
            icon: Icons.open_in_new,
            onPressed: open,
          ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          KeyValueList(
            layout: strip ? KeyValueLayout.wrap : KeyValueLayout.lines,
            items: [for (final (label, value) in lines) KeyValue(label, value)],
          ),
          if (opens && !strip)
            Align(alignment: Alignment.centerLeft, child: all),
        ],
      ),
    );
  }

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
