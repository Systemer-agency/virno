import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import 'pickers_harness.dart';

// On desktop and web, a click outside the search field takes its focus away
// (EditableText.onTapOutside), which would lose ↑/↓ and Enter.
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null);

/// Opens the picker of items; what it returns lands in the list.
Future<(List<Object?>, PickerDialogHarness)> _openItems(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = const Size(1600, 1000);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final result = <Object?>[];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              key: const Key('open'),
              onPressed: () async =>
                  result.add(await pickCatalogItem(context, type: 'item')),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    ),
  );
  final screen = ScreenHarness(tester);
  await screen.button(const Key('open')).tap();
  return (result, screen.picker);
}

void main() {
  testWidgets('↑/↓ and Enter work after a click on a header (client sort)', (
    tester,
  ) async {
    final (result, picker) = await _openItems(tester, _rpc());
    // The cursor is on «Стілець офісний» (first), ↓ moves it to «Стіл».
    await picker.keys.arrowDown();
    await picker.table.sortBy('Назва');
    // Sorted by name, «Стіл письмовий» comes first and the cursor stays on it;
    // ↓ moves to «Стілець».
    expect(picker.table.isAbove('Стіл письмовий', 'Стілець офісний'), isTrue);
    await picker.keys.arrowDown();
    await picker.keys.enter();
    expect(result, hasLength(1));
    expect((result.single! as CatalogItem).name, 'Стілець офісний');
  }, variant: _desktop);

  testWidgets(
    '← → move the caret in the search, ↓ still moves the cursor of the list',
    (tester) async {
      final (result, picker) = await _openItems(tester, _rpc());
      await picker.search('Стіл');
      expect(picker.searchField.caret, 4);
      await picker.keys.arrowLeft();
      await picker.keys.arrowLeft();
      expect(picker.searchField.caret, 2);
      await picker.keys.arrowRight();
      expect(picker.searchField.caret, 3);
      expect(picker.searchField.hasFocus, isTrue);
      // The single-line search hands ↑ ↓ to its list.
      await picker.keys.arrowDown();
      expect(picker.searchField.hasFocus, isTrue);
      await picker.keys.enter();
      expect(result, hasLength(1));
    },
    variant: _desktop,
  );

  testWidgets('typing searches after a click on a header', (tester) async {
    final rpc = _rpc();
    final (_, picker) = await _openItems(tester, rpc);
    await picker.table.sortBy('Назва');
    await picker.keys.send(LogicalKeyboardKey.keyS);
    expect(picker.searchField.hasFocus, isTrue);
  }, variant: _desktop);

  testWidgets('Enter takes the same row after a server sort', (tester) async {
    final rpc = _rpc()
      ..on('catalog.list', (p) {
        final rows = [...items];
        if (p['orderBy'] == 'name') {
          rows.sort((a, b) => '${a['name']}'.compareTo('${b['name']}'));
          if (p['ascending'] == false) rows.setAll(0, rows.reversed.toList());
        }
        return {'items': rows, 'total': 500};
      });
    final (result, picker) = await _openItems(tester, rpc);
    await picker.keys.arrowDown();
    await picker.table.sortBy('Назва');
    expect(rpc.lastParams('catalog.list')['orderBy'], 'name');
    await picker.keys.enter();
    expect(result, hasLength(1));
    expect((result.single! as CatalogItem).name, 'Стіл письмовий');
  }, variant: _desktop);
}
