// Tests what the core and the real client modules add to the cards of catalog
// items (`catalogCard`), in the order the card shows it: the core first, then
// the order of `lib/modules.dart`. Every type has at most one side panel, so
// the merge of each type's additions succeeds.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/catalogs/catalog_extensions.dart';
import 'package:oblik/features/catalogs/catalog_slots.dart';
import 'package:oblik/modules.dart';

/// The parts [e] has, in the order of [CatalogExtension].
String _parts(CatalogExtension e) => [
  if (e.side != null) 'side',
  if (e.tabs != null) 'tabs',
  if (e.actions != null) 'actions',
  if (e.wrap != null) 'wrap',
  if (e.afterSave != null) 'afterSave',
].join('+');

void main() {
  test('the core\'s own additions', () {
    expect(
      {
        for (final MapEntry(:key, :value) in coreCatalogExtensions.entries)
          key: _parts(value),
      },
      {
        'organization': 'afterSave',
        'counterparty': 'tabs',
        'currency': 'actions',
      },
    );
  });

  test('the additions of the modules to the cards', () {
    final found = [
      for (final m in clientModules)
        for (final c in m.contributes)
          if (identical(c.slot, catalogCard))
            '${m.code} ${c.code ?? '*'} ${_parts(c.value as CatalogExtension)}',
    ];
    expect(found, [
      'assets fixed_asset side',
      'payroll employee tabs',
      'payroll organization side',
      'finance contract wrap',
      'localtax fixed_asset actions',
    ]);
  });

  test('every type has at most one side panel', () {
    final modules = ActiveModules(clientModules);
    final types = {
      ...coreCatalogExtensions.keys,
      for (final m in clientModules)
        for (final c in m.contributes)
          if (identical(c.slot, catalogCard) && c.code != null) c.code!,
    };
    for (final t in types) {
      expect(() => catalogExtensionsOf(modules, t), returnsNormally, reason: t);
    }
    expect(catalogCard.name, 'catalogs.card');
  });
}
