// Tests `DsRadioGroup`, a choice of one of a few options shown at once. The
// group is a single Tab stop, on the chosen option; ↑ / ↓ change the choice and
// Enter moves to the next field. An option is `option:<value>` in the semantics
// tree.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

/// A group of three kinds and a field after it.
class _Kinds extends StatefulWidget {
  const _Kinds({this.initial, this.readOnly = false});

  final String? initial;
  final bool readOnly;

  @override
  State<_Kinds> createState() => _KindsState();
}

class _KindsState extends State<_Kinds> {
  late String? _kind = widget.initial;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: 400,
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        const TextField(key: Key('before')),
        DsRadioGroup<String>(
          value: _kind,
          options: const [
            DsRadioOption('llc', 'ТОВ'),
            DsRadioOption('pe', 'ПП'),
            DsRadioOption('fop', 'ФОП'),
          ],
          onChanged: widget.readOnly ? null : (v) => setState(() => _kind = v),
        ),
        const TextField(key: Key('after')),
      ],
    ),
  );
}

void main() {
  testWidgets('a click chooses a variant; the variants are `option:<value>`', (
    tester,
  ) async {
    final screen = await pumpComponent(tester, const _Kinds(initial: 'llc'));
    final group = screen.first(DsRadioGroupHarness.kind);
    expect(group.values, ['llc', 'pe', 'fop']);
    expect(group.labels, ['ТОВ', 'ПП', 'ФОП']);
    expect(group.value, 'llc');
    expect(group.optionIds, ['option:llc', 'option:pe', 'option:fop']);
    await group.choose('fop');
    expect(group.value, 'fop');
  });

  testWidgets('the group is one Tab stop: the chosen variant; ↑ / ↓ change '
      'the choice; Enter goes to the next field', (tester) async {
    final screen = await pumpComponent(tester, const _Kinds(initial: 'pe'));
    final group = screen.first(DsRadioGroupHarness.kind);
    await screen.byKey(TextFieldHarness.kind, const Key('before')).focus();
    await screen.keys.tab();
    expect(group.focusedValue, 'pe');
    await screen.keys.arrowDown();
    expect((group.value, group.focusedValue), ('fop', 'fop'));
    await screen.keys.arrowUp();
    await screen.keys.arrowUp();
    expect((group.value, group.focusedValue), ('llc', 'llc'));
    await screen.keys.enter();
    expect(group.hasFocus, isFalse);
    expect(
      screen.byKey(TextFieldHarness.kind, const Key('after')).hasFocus,
      isTrue,
    );
    // Shift+Tab returns to the chosen option, not to the last one.
    await screen.keys.shiftTab();
    expect(group.focusedValue, 'llc');
    expect(group.value, 'llc');
  });

  testWidgets('without onChanged the group is read-only', (tester) async {
    final screen = await pumpComponent(
      tester,
      const _Kinds(initial: 'llc', readOnly: true),
    );
    final group = screen.first(DsRadioGroupHarness.kind);
    expect(group.isEnabled, isFalse);
    await group.choose('fop');
    expect(group.value, 'llc');
  });
}
