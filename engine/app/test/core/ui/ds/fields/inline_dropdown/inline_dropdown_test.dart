// `DsInlineDropdown`: a list inside a line (a row of a table, a toolbar);
// enabled exactly when it has an action.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _items = [
  DropdownMenuItem(value: 'a', child: Text('Стаття')),
  DropdownMenuItem(value: 'b', child: Text('Рахунок')),
];

void main() {
  testWidgets('enabled with onChanged, disabled without', (tester) async {
    final screen = await pumpComponent(
      tester,
      Column(
        children: [
          DsInlineDropdown<String>(
            key: const Key('on'),
            value: 'a',
            items: _items,
            onChanged: (_) {},
          ),
          const DsInlineDropdown<String>(
            key: Key('off'),
            value: 'b',
            items: _items,
            onChanged: null,
          ),
        ],
      ),
    );
    final on = screen.byKey(DsInlineDropdownHarness.kind, const Key('on'));
    final off = screen.byKey(DsInlineDropdownHarness.kind, const Key('off'));
    expect(on.isEnabled, isTrue);
    expect(on.hasText('Стаття'), isTrue);
    expect(off.isEnabled, isFalse);
    expect(off.hasText('Рахунок'), isTrue);
  });
}
