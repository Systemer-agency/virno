// Tests merging the additions to the card of one catalog type
// (`CatalogExtensions.merge`): the card has one place on the right, so two side
// panels for one type are a build error, not a choice made by the order of the
// modules.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/features/catalogs/catalog_extensions.dart';
import 'package:oblik/features/catalogs/catalog_slots.dart';

CatalogExtension _side() =>
    CatalogExtension(side: (_) => const SizedBox.shrink());

void main() {
  test('two side panels for one type are an error', () {
    expect(() => CatalogExtensions.merge([_side(), _side()]), throwsStateError);
  });

  test('a side panel and tabs of another addition for one type are an '
      'error: the panel shows the movement of the item itself', () {
    final tabs = CatalogExtension(
      tabs: (_) => const [CatalogSideTab('Документи', SizedBox.shrink())],
    );
    expect(() => CatalogExtensions.merge([_side(), tabs]), throwsStateError);
    final merged = CatalogExtensions.merge([tabs, tabs]);
    expect(merged.hasSide, isFalse);
    expect(CatalogExtensions.merge([_side()]).hasSide, isTrue);
  });

  test('one side panel with other additions merges', () {
    final merged = CatalogExtensions.merge([
      _side(),
      CatalogExtension(actions: (_) => const []),
      CatalogExtension(afterSave: (_) {}),
    ]);
    expect(merged.isEmpty, isFalse);
    expect(CatalogExtensions.merge(const []).isEmpty, isTrue);
  });

  test('two modules with a side panel for one type break the card of the '
      'type, not the others', () {
    final modules = ActiveModules([
      ClientModule(
        'test_a',
        label: 'A',
        contributes: [catalogCard.on('vehicle', _side())],
      ),
      ClientModule(
        'test_b',
        label: 'B',
        contributes: [catalogCard.on('vehicle', _side())],
      ),
    ]);
    expect(() => catalogExtensionsOf(modules, 'vehicle'), throwsStateError);
    expect(catalogExtensionsOf(modules, 'counterparty').isEmpty, isFalse);
    expect(catalogExtensionsOf(modules, 'warehouse').isEmpty, isTrue);
  });
}
