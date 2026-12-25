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
  // The main action of the place with its variants: «Провести ▾».
  SplitButton(
    filled: true,
    label: const Text('Провести'),
    onPressed: () {},
    mainKey: const Key('post'),
    menuKey: const Key('post-menu'),
    menuEnabled: true,
    menuChildren: [
      MenuItemButton(onPressed: () {}, child: const Text('Записати')),
    ],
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

/// The button with key [k].
ButtonHarness _button(WidgetTester tester, String k) =>
    ScreenHarness(tester).button(Key(k));

void main() {
  testWidgets('the split button has the control radius on both parts', (
    tester,
  ) async {
    await _pump(tester, ActionBar(children: _gallery()));
    for (final k in ['print-default', 'print-menu', 'post', 'post-menu']) {
      final shape = _button(tester, k).shape! as RoundedRectangleBorder;
      final radius = shape.borderRadius.resolve(TextDirection.ltr);
      expect(
        {
          radius.topLeft.x,
          radius.topRight.x,
          radius.bottomLeft.x,
          radius.bottomRight.x,
        },
        containsAll(<double>[DsRadius.control]),
        reason: k,
      );
      expect(
        [
          radius.topLeft.x,
          radius.topRight.x,
        ].every((r) => r == 0 || r == DsRadius.control),
        isTrue,
        reason: k,
      );
    }
  });

  testWidgets('a filled split button: both parts filled, one height, a '
      'hairline between them (its menu: action_buttons_test)', (tester) async {
    await _pump(tester, ActionBar(children: _gallery()));
    final split = ScreenHarness(tester).first(SplitButtonHarness.kind);
    expect(split.mainKey, const Key('print-default'));
    final post = ScreenHarness(tester).all(SplitButtonHarness.kind)[1];
    expect(post.label, 'Провести');
    expect(post.look, ButtonLook.filled);
    expect(post.arrow.look, ButtonLook.filled);
    expect(post.main.rect.height, post.arrow.rect.height);
    expect(post.arrow.rect.left - post.main.rect.right, 1);
    expect(post.canOpenMenu, isTrue);
  });
}
