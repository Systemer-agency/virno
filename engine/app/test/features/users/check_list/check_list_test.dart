// Checks a checkbox list in isolation: the groups with their headings; Space
// toggles the focused box, Enter goes to the next one; the codes are returned
// in the order of the items; `option:<code>` names each box; without
// `onChanged` it is read-only.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/users/check_list/check_list.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import 'check_list_harness.dart';

const _items = [
  CheckListItem('cash_work', 'Банк і каса: робота', group: 'Ділянки'),
  CheckListItem('gl_reports', 'Звіти ГК', group: 'Ділянки'),
  CheckListItem('treasurer', 'Казначей', hint: 'Банк і каса', group: 'Ролі'),
];

class _Host extends StatefulWidget {
  const _Host({required this.changes, this.readOnly = false});

  final List<List<String>> changes;
  final bool readOnly;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  List<String> _selected = const ['treasurer'];

  @override
  Widget build(BuildContext context) => CheckList(
    name: 'includes',
    items: _items,
    selected: _selected.toSet(),
    autofocus: true,
    errorText: _selected.isEmpty ? 'Виберіть щось' : null,
    onChanged: widget.readOnly
        ? null
        : (v) => setState(() {
            _selected = v;
            widget.changes.add(v);
          }),
  );
}

void main() {
  testWidgets('Space switches, Enter goes on; the codes in the order of the '
      'items', (tester) async {
    final changes = <List<String>>[];
    await pumpHost(tester, _Host(changes: changes));
    final list = ScreenHarness(tester).first(CheckListHarness.kind);
    expect(list, showsText('Ділянки'));
    expect(list, showsText('Ролі'));
    expect(list.labels, ['Банк і каса: робота', 'Звіти ГК', 'Казначей']);
    expect(list.checked, ['Казначей']);
    expect(list.hasId('option:cash_work'), isTrue);
    expect(list.hasId('field:includes'), isTrue);
    expect(list.box('cash_work').hasFocus, isTrue);

    await list.press(LogicalKeyboardKey.space);
    expect(changes.last, ['cash_work', 'treasurer']);
    await list.press(LogicalKeyboardKey.enter);
    expect(list.box('gl_reports').hasFocus, isTrue);
    await list.box('treasurer').toggle();
    await list.box('cash_work').toggle();
    expect(changes.last, isEmpty);
    expect(list.error, 'Виберіть щось');
  });

  testWidgets('read-only: the boxes do not switch', (tester) async {
    final changes = <List<String>>[];
    await pumpHost(tester, _Host(changes: changes, readOnly: true));
    final list = ScreenHarness(tester).first(CheckListHarness.kind);
    expect(list.box('cash_work').isEnabled, isFalse);
    await list.box('cash_work').toggle();
    expect(changes, isEmpty);
    expect(list.checked, ['Казначей']);
  });
}
