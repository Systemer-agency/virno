import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/print/print_button.dart';

import '../../../../../harness_core/harness.dart';

Future<void> _pump(WidgetTester tester, Widget child, {ThemeData? theme}) {
  // Wide enough for the whole gallery on one line.
  tester.view.physicalSize = const Size(3200, 400);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: theme ?? AppTheme.of(),
      home: Scaffold(
        body: Align(alignment: Alignment.topLeft, child: child),
      ),
    ),
  );
}

/// One button of each kind a toolbar may hold, named by its key.
List<Widget> _gallery() => [
  FilledButton(
    key: const Key('filled'),
    onPressed: () {},
    child: const Text('Записати'),
  ),
  FilledButton.icon(
    key: const Key('filled-icon'),
    onPressed: () {},
    icon: const Icon(DsIcons.tick),
    label: const Text('Провести'),
  ),
  FilledButton.tonal(
    key: const Key('tonal'),
    onPressed: () {},
    child: const Text('Тональна'),
  ),
  OutlinedButton(
    key: const Key('outlined'),
    onPressed: () {},
    child: const Text('Відбір'),
  ),
  OutlinedButton.icon(
    key: const Key('outlined-icon'),
    onPressed: () {},
    icon: const Icon(DsIcons.copy),
    label: const Text('Копіювати'),
  ),
  TextButton(
    key: const Key('text'),
    onPressed: () {},
    child: const Text('Скасувати'),
  ),
  TextButton.icon(
    key: const Key('text-icon'),
    onPressed: () {},
    icon: const Icon(DsIcons.close),
    label: const Text('Закрити'),
  ),
  ToolbarIconButton(
    key: const Key('icon'),
    icon: DsIcons.refresh,
    tooltip: 'Оновити (F5)',
    onPressed: () {},
  ),
  DangerButton(
    key: const Key('danger'),
    onPressed: () {},
    label: const Text('Видалити'),
  ),
  DangerButton.outlined(
    key: const Key('danger-outlined'),
    onPressed: () {},
    icon: DsIcons.delete,
    label: const Text('Видалити…'),
  ),
  DangerButton.text(
    key: const Key('danger-text'),
    onPressed: () {},
    label: const Text('Очистити'),
  ),
  BusyButton(
    key: const Key('busy-idle'),
    busy: false,
    onPressed: () {},
    icon: DsIcons.checks,
    label: const Text('Перевірити'),
  ),
  BusyButton(
    key: const Key('busy'),
    busy: true,
    onPressed: () {},
    icon: DsIcons.checks,
    label: const Text('Перевірити'),
    kind: DsButtonKind.outlined,
  ),
  CreateButton(key: const Key('create'), onPressed: () {}),
  GenerateButton(key: const Key('generate'), onPressed: () {}),
  PrintButton(
    forms: const [PrintFormMeta(code: 'trade.invoice', label: 'Рахунок')],
    onPrint: (_) {},
  ),
  SegmentedButton<int>(
    key: const Key('segmented'),
    segments: const [
      ButtonSegment(value: 0, label: Text('Пакети')),
      ButtonSegment(
        value: 1,
        label: Text('Журнал'),
        icon: Icon(DsIcons.journal),
      ),
    ],
    selected: const {0},
    onSelectionChanged: (_) {},
  ),
  const SizedBox(
    width: 160,
    child: TextField(
      key: Key('field'),
      decoration: InputDecoration(labelText: 'Поле'),
    ),
  ),
];

/// The gallery widget with key [k] itself (the Material button the
/// component built, the `TextField`).
WidgetHarness _keyed(WidgetTester tester, String k) =>
    ScreenHarness(tester).byKey(WidgetHarness.kind, Key(k));

/// The button with key [k].
ButtonHarness _button(WidgetTester tester, String k) =>
    ScreenHarness(tester).button(Key(k));

void main() {
  testWidgets('a busy button is disabled and spins in place of its icon', (
    tester,
  ) async {
    await _pump(tester, ActionBar(children: _gallery()));
    final busy = _keyed(tester, 'busy');
    expect(busy.widgetAs<ButtonStyleButton>().onPressed, isNull);
    expect(_button(tester, 'busy').isEnabled, isFalse);
    expect(busy.count(WidgetHarness.ofType<CircularProgressIndicator>()), 1);
    // The width is the same busy or idle, so nothing in the toolbar moves.
    expect(busy.size.width, _keyed(tester, 'busy-idle').size.width);
  });
}
