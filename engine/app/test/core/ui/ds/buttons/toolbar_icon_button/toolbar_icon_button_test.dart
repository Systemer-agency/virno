import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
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
  testWidgets('a toolbar icon button always has its tooltip', (tester) async {
    await _pump(tester, ActionBar(children: _gallery()));
    expect(_keyed(tester, 'icon').widgetAs<IconButton>(), isA<IconButton>());
    expect(_button(tester, 'icon').tooltip, 'Оновити (F5)');
  });

  testWidgets('a dense icon button fits a grid row', (tester) async {
    await _pump(
      tester,
      Align(
        alignment: Alignment.topLeft,
        child: ToolbarIconButton(
          key: const Key('dense'),
          icon: DsIcons.close,
          tooltip: 'Вилучити (Del)',
          dense: true,
          onPressed: () {},
        ),
      ),
    );
    expect(
      _keyed(tester, 'dense').size,
      const Size.square(DsSize.iconButtonDense),
    );
    expect(DsSize.iconButtonDense, lessThanOrEqualTo(DsSize.gridRow));
  });

  testWidgets('a button for a finger (touchTarget) takes the square of '
      'DsSize.touchTarget in the touch mode and stays dense with the mouse', (
    tester,
  ) async {
    var clicks = 0;
    tester.view.physicalSize = const Size(400, 300);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      InputModeScope(
        child: MaterialApp(
          theme: AppTheme.of(),
          home: Scaffold(
            body: Align(
              alignment: Alignment.topLeft,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  ToolbarIconButton(
                    key: const Key('star'),
                    icon: DsIcons.star,
                    tooltip: 'Додати до обраного (Ctrl+D)',
                    dense: true,
                    touchTarget: true,
                    onPressed: () => clicks++,
                  ),
                  ToolbarIconButton(
                    key: const Key('plain'),
                    icon: DsIcons.close,
                    tooltip: 'Вилучити (Del)',
                    dense: true,
                    onPressed: () {},
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    expect(DsSize.touchTarget, kMinInteractiveDimension);
    expect(
      _keyed(tester, 'star').size,
      const Size.square(DsSize.iconButtonDense),
    );

    final star = ScreenHarness(tester)
        .byKey(ToolbarIconButtonHarness.kind, const Key('star'));
    await star.touch();
    expect(clicks, 1);
    expect(_keyed(tester, 'star').size, const Size.square(DsSize.touchTarget));
    // A button that did not ask keeps its square under a finger too.
    expect(
      _keyed(tester, 'plain').size,
      const Size.square(DsSize.iconButtonDense),
    );
    // The edge of the square responds to a press too.
    await star.touchCorner();
    expect(clicks, 2);

    await star.click();
    expect(
      _keyed(tester, 'star').size,
      const Size.square(DsSize.iconButtonDense),
    );
  });

  testWidgets('a button out of the Tab order (inTabOrder: false) is passed '
      'by Tab and still clicks', (tester) async {
    var clicks = 0;
    await _pump(
      tester,
      Row(
        children: [
          const SizedBox(width: 200, child: TextField(key: Key('before'))),
          ToolbarIconButton(
            key: const Key('row-remove'),
            tooltip: 'Видалити рядок (Del)',
            icon: DsIcons.delete,
            inTabOrder: false,
            onPressed: () => clicks++,
          ),
          const SizedBox(width: 200, child: TextField(key: Key('after'))),
        ],
      ),
    );
    final screen = ScreenHarness(tester);
    final before = screen.byKey(TextFieldHarness.kind, const Key('before'));
    await before.focus();
    await screen.keys.tab();
    expect(
      screen.byKey(TextFieldHarness.kind, const Key('after')).hasFocus,
      isTrue,
    );
    await screen
        .byKey(ToolbarIconButtonHarness.kind, const Key('row-remove'))
        .tap();
    expect(clicks, 1);
  });
}
