// Tests `DsDataSwitcher`: the data replace the placeholder immediately, in the
// same frame, with no fade and no skeleton; a new state is a new subtree, while
// the same state with new data is an ordinary rebuild; the data get the
// constraints of the area.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

const _placeholder = Key('placeholder');
const _data = Key('data');

class _Data extends StatefulWidget {
  const _Data(this.text) : super(key: _data);

  final String text;

  @override
  State<_Data> createState() => _DataState();
}

class _DataState extends State<_Data> {
  @override
  Widget build(BuildContext context) => Text(widget.text);
}

Future<void> _pump(
  WidgetTester tester, {
  required Object state,
  String text = 'Дані',
}) => tester.pumpWidget(
  MaterialApp(
    theme: AppTheme.of(),
    home: Scaffold(
      body: SizedBox(
        width: 600,
        height: 400,
        child: DsDataSwitcher(
          state: state,
          child: state == 'loading'
              ? const Text('Заглушка', key: _placeholder)
              : _Data(text),
        ),
      ),
    ),
  ),
);

DsDataSwitcherHarness _switcher(WidgetTester tester) =>
    ScreenHarness(tester).first(DsDataSwitcherHarness.kind);

void main() {
  testWidgets('the data replace the placeholder in the same frame, no '
      'fade', (tester) async {
    await _pump(tester, state: 'loading');
    expect(_switcher(tester).countOf(_placeholder), 1);
    await _pump(tester, state: 'data');
    final s = _switcher(tester);
    expect(s.state, 'data');
    expect(s.countOf(_placeholder), 0);
    expect(s.countOf(_data), 1);
    // Nothing fades: the switcher puts no fade of its own around the data.
    expect(ScreenHarness(tester).has(DsFadeHarness.kind), isFalse);
  });

  testWidgets('a new state is a new subtree; the same state with new data '
      'rebuilds in place', (tester) async {
    await _pump(tester, state: 'data', text: 'Перші');
    final first = _switcher(tester).stateOf(_data);
    await _pump(tester, state: 'data', text: 'Другі');
    expect(_switcher(tester).stateOf(_data), same(first));
    expect(_switcher(tester).text, 'Другі');
    await _pump(tester, state: 'result', text: 'Треті');
    expect(_switcher(tester).stateOf(_data), isNot(same(first)));
  });

  testWidgets('the data get the very constraints of the place', (tester) async {
    await _pump(tester, state: 'data');
    expect(_switcher(tester).sizeOf(_data), const Size(600, 400));
  });
}
