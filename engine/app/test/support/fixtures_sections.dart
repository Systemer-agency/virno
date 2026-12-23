// `meta.sections` of a fake server: the menu the real ledgerd returns.
//
// `meta/sections_trade.json` and `meta/sections_fop.json` are the
// `meta.sections {org, all: true}` responses for the demo databases
// `demo_trade` (ТОВ, VAT payer, general system) and `demo_fop3` (ФОП, the 3rd
// group), recorded from ledgerd. Without `all` the server leaves out the hidden
// sections and the hidden items ([visibleOnly]); the fake does the same.
import 'dart:convert';
import 'dart:io';

import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/catalog.dart';
import 'package:oblik/core/models/org_profile.dart';

import 'fake_rpc.dart';
import 'fixtures.dart';
import 'support_dir.dart';

final _recorded = <String, List<JsonMap>>{};

/// `meta.sections {org, all: true}` of a demo database: `trade` or `fop`.
List<JsonMap> recordedSections(String profile) => _recorded[profile] ??= [
  for (final s in jsonDecode(
    File('$supportDir/meta/sections_$profile.json').readAsStringSync(),
  ) as List<Object?>)
    asJsonMap(s),
];

/// The answer without `all`: the sections and items the organization uses.
List<JsonMap> visibleOnly(List<JsonMap> all) => [
  for (final s in all)
    if (s['visible'] != false)
      {
        ...s,
        'groups': [
          for (final g in asJsonList(s['groups'], 'groups'))
            if (_visibleItems(asJsonMap(g)) case final items
                when items.isNotEmpty)
              {...asJsonMap(g), 'items': items},
        ],
      },
];

List<Object?> _visibleItems(JsonMap group) => [
  for (final i in asJsonList(group['items'], 'items'))
    if (asJsonMap(i)['visible'] != false) i,
];

/// Answers `meta.sections` as the server does for the organizations of the fake
/// (`catalog.list` of `organization`): a ФОП gets the menu of `demo_fop3`, any
/// other one gets that of `demo_trade`.
void fakeSections(FakeRpc rpc) {
  rpc.on('meta.sections', (p) async {
    final list = rpc.handlerOf('catalog.list');
    final orgs = list == null
        ? organizations
        : [
            for (final o in asJsonList(
              asJsonMap(await list({'type': 'organization'}))['items'],
              'items',
            ))
              asJsonMap(o),
          ];
    final org = orgs
        .where((o) => o['id'] == p['org'])
        .map(CatalogItem.fromJson)
        .firstOrNull;
    final all = recordedSections(OrgProfile.of(org).isFop ? 'fop' : 'trade');
    return p['all'] == true ? all : visibleOnly(all);
  });
}
