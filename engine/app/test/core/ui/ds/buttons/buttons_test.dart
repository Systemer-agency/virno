// Guards the design system's buttons («Кнопки»): every button kind, side by
// side in one toolbar, has the height of a field and the same icon size, and
// keeps its key on the Material button it builds. A theme change that makes
// outlined buttons a pixel taller than filled ones fails here.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/print/print_button.dart';

import '../../../../harness_core/harness.dart';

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

const _buttonKeys = [
  'filled',
  'filled-icon',
  'tonal',
  'outlined',
  'outlined-icon',
  'text',
  'text-icon',
  'icon',
  'danger',
  'danger-outlined',
  'danger-text',
  'busy-idle',
  'busy',
  'create',
  'generate',
  'print-default',
  'print-menu',
  'segmented',
];

/// The gallery widget with key [k] itself (the Material button the
/// component built, the `TextField`).
WidgetHarness _keyed(WidgetTester tester, String k) =>
    ScreenHarness(tester).byKey(WidgetHarness.kind, Key(k));

void main() {
  // Runs for every theme of the client.
  for (final (name, theme) in [
    for (final v in AppThemeVariant.values) (v.name, AppTheme.of(v)),
  ]) {
    testWidgets('every button kind has the height of a field; in a bar of '
        'commands they are all a little lower, on one line ($name)', (
      tester,
    ) async {
      Map<String, double> heights() => {
        for (final k in _buttonKeys) k: _keyed(tester, k).size.height,
      };
      // In a form: as high as the field beside them.
      await _pump(
        tester,
        Wrap(spacing: DsSpace.md, runSpacing: DsSpace.md, children: _gallery()),
        theme: theme,
      );
      expect(heights().values.toSet(), {
        DsSize.button,
      }, reason: 'button heights: ${heights()}');
      // The name of a field stands over its box.
      const field = DsSize.button + DsSize.fieldLabel;
      expect(_keyed(tester, 'field').size.height, field);
      // In a bar.
      await _pump(tester, ActionBar(children: _gallery()), theme: theme);
      expect(heights().values.toSet(), {
        DsSize.barButton,
      }, reason: 'button heights in a bar: ${heights()}');
      expect(_keyed(tester, 'field').size.height, field);
      // All on one line, the middle of the box of the field included: the bar
      // does not stagger what stands on it.
      final middles = {
        for (final k in _buttonKeys) _keyed(tester, k).rect.center.dy,
        _keyed(tester, 'field').rect.bottom - DsSize.button / 2,
      };
      expect(middles, hasLength(1), reason: 'middles: $middles');
    });
  }

  testWidgets('every button icon has the theme size', (tester) async {
    await _pump(tester, ActionBar(children: _gallery()));
    for (final k in _buttonKeys.where(
      (k) => k != 'busy' && k != 'print-menu',
    )) {
      for (final icon in _keyed(tester, k).all(WidgetHarness.ofType<Icon>())) {
        expect(icon.size.height, DsSize.iconMd, reason: 'icon of $k');
      }
    }
  });

  testWidgets('components keep the key on the Material button', (tester) async {
    await _pump(tester, ActionBar(children: _gallery()));
    Widget keyedWidget(String k) => _keyed(tester, k).widgetAs<Widget>();
    expect(keyedWidget('danger'), isA<FilledButton>());
    expect(keyedWidget('danger-outlined'), isA<OutlinedButton>());
    expect(keyedWidget('danger-text'), isA<TextButton>());
    expect(keyedWidget('icon'), isA<IconButton>());
    expect(keyedWidget('create'), isA<FilledButton>());
    expect(keyedWidget('busy'), isA<OutlinedButton>());
  });

  testWidgets('a design-system button is `action:<key>` in the semantics '
      'tree', (tester) async {
    await _pump(tester, ActionBar(children: _gallery()));
    final screen = ScreenHarness(tester);
    for (final k in [
      'icon',
      'danger',
      'danger-outlined',
      'danger-text',
      'busy-idle',
      'busy',
      'create',
      'generate',
      'print-default',
      'print-menu',
    ]) {
      expect(screen.hasId('action:$k'), isTrue, reason: k);
      // The identifier leads to the same button that has the key.
      expect(screen.button(Key(k)).label, _keyed(tester, k).text, reason: k);
    }
    // A plain Material button of a screen has no identifier: found by key.
    expect(screen.hasId('action:filled'), isFalse);
    expect(screen.button(const Key('filled')).label, 'Записати');
  });

  testWidgets('the tooltip of a disabled button with a reason is read', (
    tester,
  ) async {
    await _pump(
      tester,
      Row(
        children: [
          // ActionButtons: `Tooltip` around a disabled button, the
          // identifier around both.
          withSemanticsId(
            'action:post',
            const Tooltip(
              message: 'Період закрито',
              child: OutlinedButton(
                key: Key('action-post'),
                onPressed: null,
                child: Text('Провести'),
              ),
            ),
          ),
          Tooltip(
            message: 'Документ проведено',
            child: DangerButton.outlined(
              key: const Key('unpost'),
              onPressed: null,
              label: const Text('Скасувати проведення'),
            ),
          ),
          // A tooltip of a whole group is not the tooltip of its buttons.
          const Tooltip(
            message: 'Група',
            child: Row(
              children: [
                OutlinedButton(
                  key: Key('in-group'),
                  onPressed: null,
                  child: Text('Одна'),
                ),
                OutlinedButton(onPressed: null, child: Text('Друга')),
              ],
            ),
          ),
        ],
      ),
    );
    final screen = ScreenHarness(tester);
    final post = screen.button(const Key('action-post'));
    expect(post.isEnabled, isFalse);
    expect(post.tooltip, 'Період закрито');
    expect(screen.button(const Key('unpost')).tooltip, 'Документ проведено');
    expect(screen.button(const Key('in-group')).tooltip, isNull);
  });
}
