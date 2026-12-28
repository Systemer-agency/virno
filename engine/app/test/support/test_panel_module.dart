// A client module of the tests that adds to the slots of the shell
// (`shell.dock`, `shell.topBarAction`): «Тестова панель» with a text field, and
// the top bar action that opens it; an action beside each place on the forms
// (`forms.refusal`, `documents.post`) that opens the panel with what the place
// passed it; and a key for a panel action from anywhere ([testPanelActionKey]).
// The program itself has one dock, the helper (`features/helper/`); a test
// passes this module in its place to `pumpApp(modules: …)`.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/screen_edits.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/modules/slot.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/helper/helper_module.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';
import 'package:oblik/shell/place_actions/place_slots.dart';
import 'package:oblik/shell/screen_context.dart';

/// Ctrl+Shift+L: opens «Тестова панель».
const testPanelKey = SingleActivator(
  LogicalKeyboardKey.keyL,
  control: true,
  shift: true,
);

/// Alt+Shift+J: the key of the «Тестова панель» action from anywhere in the
/// shell ([DockKey]); each press is counted in [testPanelKeyRuns].
const testPanelActionKey = SingleActivator(
  LogicalKeyboardKey.keyJ,
  alt: true,
  shift: true,
);

/// How many times the action of [testPanelActionKey] ran.
int testPanelKeyRuns = 0;

/// What is typed in the field of «Тестова панель» (the field is the first
/// in its Tab order).
final testPanelText = TextEditingController();

/// «Тестова панель»: a text field and a line of text; its mark is a square in
/// the AI colour of the theme.
final testPanel = testPanelStarting(null);

/// «Тестова панель», which opens by itself as [start] says ([ShellDock.start]);
/// with `null` it waits for its key.
ShellDock testPanelStarting(Provider<DockStart?>? start) => ShellDock(
  id: 'test_panel',
  label: 'Тестова панель',
  activator: testPanelKey,
  build: (_) => const _TestPanelBody(),
  mark: ShellMark((context, size) => _TestMark(size: size)),
  start: start,
  keys: [
    DockKey(activator: testPanelActionKey, run: (_) => testPanelKeyRuns++),
  ],
);

/// The face of the «Тестова панель» button.
class _TestMark extends StatelessWidget {
  const _TestMark({required this.size});

  final double size;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: size,
    child: ColoredBox(color: DsColors.of(context).aiMark),
  );
}

/// A second dock, for one open at a time. Its key is one the program does
/// not take (`ShellKeys.taken`): Ctrl+Shift+F is the search of the help.
final otherTestPanel = ShellDock(
  id: 'other_test_panel',
  label: 'Інша тестова панель',
  activator: const SingleActivator(
    LogicalKeyboardKey.f12,
    control: true,
    shift: true,
  ),
  build: (_) => const Text('Вміст іншої тестової панелі'),
);

/// «Тестова панель»: the field, a line of text, «Застосувати зміни (тест)», «До
/// поля (тест)» and a separate layer over its content (like the assistant's
/// list of conversations): «Відкрити список» (`test-panel-inner-open`) lays
/// «Список тестової панелі» (`test-panel-inner`) over it as a «назад» layer
/// inside the panel ([ShellDockArea.openLayer]); «Закрити список»
/// (`test-panel-inner-close`) and «назад» close it. «⋮» (`test-panel-menu`)
/// opens a popup menu with «Пункт панелі».
class _TestPanelBody extends ConsumerStatefulWidget {
  const _TestPanelBody();

  @override
  ConsumerState<_TestPanelBody> createState() => _TestPanelBodyState();
}

/// What the last «Застосувати зміни (тест)» answered, as JSON; the code
/// of the last «До поля (тест)».
String testPanelResult = '';

class _TestPanelBodyState extends ConsumerState<_TestPanelBody> {
  DockLayer? _list;

  void _openList() {
    if (_list != null) return;
    setState(() {
      _list = ShellDockArea.openLayer(context, onBack: _closeList);
    });
  }

  void _closeList() {
    _list?.close();
    if (mounted) setState(() => _list = null);
  }

  @override
  void dispose() {
    _list?.close();
    super.dispose();
  }

  /// «Застосувати зміни (тест)»: applies the field's JSON as [ScreenEdits]; a
  /// missing `target` or `stamp` is taken from the current screen, the way a
  /// module reads it and gives it back.
  Future<void> _apply() async {
    final reader = ref.read(screenContextProvider);
    final object = reader.read().object;
    JsonMap json;
    try {
      json = asJsonMap(jsonDecode(testPanelText.text));
    } on Object {
      setState(() => testPanelResult = 'Не JSON');
      return;
    }
    final edits = ScreenEdits.fromJson({
      if (object != null)
        'target': {
          'kind': object.kind.name,
          'type': object.type,
          'id': ?object.id,
        },
      'stamp': ?object?.stamp,
      'by': 'Помічник',
      ...json,
    });
    final result = await reader.applyEdits(edits);
    if (mounted) setState(() => testPanelResult = jsonEncode(result.toJson()));
  }

  /// «До поля (тест)»: moves the keyboard to the field, on the current form, at
  /// the path typed in the panel's field, the way a module reads it and gives
  /// it back.
  void _focus() {
    final reader = ref.read(screenContextProvider);
    final object = reader.read().object;
    final code = object == null
        ? ScreenFocusCode.closed
        : reader.focusField(
            ScreenEditTarget(
              kind: object.kind.name,
              type: object.type,
              id: object.id,
            ),
            testPanelText.text.trim(),
          );
    setState(() => testPanelResult = code.wire);
  }

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      Padding(
        padding: const EdgeInsets.all(8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TextField(
              key: const Key('test-panel-input'),
              controller: testPanelText,
            ),
            const Text('Вміст тестової панелі'),
            TextButton(
              key: const Key('test-panel-apply'),
              onPressed: _apply,
              child: const Text('Застосувати зміни (тест)'),
            ),
            TextButton(
              key: const Key('test-panel-focus'),
              onPressed: _focus,
              child: const Text('До поля (тест)'),
            ),
            Text(testPanelResult, key: const Key('test-panel-result')),
            TextButton(
              key: const Key('test-panel-inner-open'),
              onPressed: _openList,
              child: const Text('Відкрити список'),
            ),
            // «⋮» of the panel (as the menu of the assistant's panel): a
            // popup menu, a layer of «назад» over the panel.
            PopupMenuButton<String>(
              key: const Key('test-panel-menu'),
              itemBuilder: (_) => const [
                PopupMenuItem(value: 'one', child: Text('Пункт панелі')),
              ],
              child: const Text('⋮'),
            ),
          ],
        ),
      ),
      if (_list != null)
        Positioned.fill(
          child: ColoredBox(
            key: const Key('test-panel-inner'),
            color: Theme.of(context).colorScheme.surface,
            child: Column(
              children: [
                const Text('Список тестової панелі'),
                TextButton(
                  key: const Key('test-panel-inner-close'),
                  onPressed: _closeList,
                  child: const Text('Закрити список'),
                ),
              ],
            ),
          ),
        ),
    ],
  );
}

/// What the place actions of «Тестова панель» received, in the order of the
/// presses: a [RefusalPlace] or a [PostPlace].
final testPlaceRuns = <Object>[];

/// Opens «Тестова панель» with [place] in its field, as JSON: what a module
/// would send to its service.
void _openWith(PlaceActionContext<Object> ctx, JsonMap json) {
  testPlaceRuns.add(ctx.place);
  testPanelText.text = jsonEncode(json);
  ShellDockArea.open(ctx.context, testPanel.id);
}

/// «Пояснити відмову (тест)» beside the refusal: for every refusal.
final testRefusalAction = PlaceAction<RefusalPlace>(
  id: 'explain',
  label: 'Пояснити відмову (тест)',
  icon: DsIcons.help,
  mark: ShellMark((context, size) => _TestMark(size: size)),
  run: (ctx) => _openWith(ctx, ctx.place.toJson()),
);

/// «Перевірити перед проведенням (тест)» beside «Провести», for a document that
/// is not posted.
final testPostAction = PlaceAction<PostPlace>(
  id: 'review',
  label: 'Перевірити перед проведенням (тест)',
  icon: DsIcons.docPosted,
  mark: ShellMark((context, size) => _TestMark(size: size)),
  shown: (place) => !place.posted,
  run: (ctx) => _openWith(ctx, ctx.place.toJson()),
);

/// The «Тестова панель» module: the dock and its top bar action, an action
/// beside each place on the forms ([places]), then [extra]; [dock] is the panel
/// used in place of [testPanel] ([testPanelStarting]).
ClientModule testPanelModule({
  List<Contribution> extra = const [],
  bool places = true,
  ShellDock? dock,
}) => ClientModule(
  'test_panel',
  label: 'Тестова панель',
  contributes: [
    shellDock.add(dock ?? testPanel),
    shellTopBarAction.add(
      TopBarAction.openDock(dock ?? testPanel, icon: DsIcons.module),
    ),
    if (places) ...[
      refusalPlace.add(testRefusalAction),
      postPlace.add(testPostAction),
    ],
    ...extra,
  ],
);

/// The modules of the program without the helper: a shell with no dock.
final withoutDocks = [
  for (final m in clientModules)
    if (m != helperModule) m,
];

/// The modules of the program with «Тестова панель» in the place of the helper,
/// so the shell has one dock, as in the program.
List<ClientModule> withTestPanel({
  List<Contribution> extra = const [],
  bool places = true,
  ShellDock? dock,
}) => [
  ...withoutDocks,
  testPanelModule(extra: extra, places: places, dock: dock),
];
