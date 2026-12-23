// The entry point of a web build for the drive tests only: the program's client
// plus a test module with a panel at the right edge of the window
// (`shell.dock`) that holds two text fields. The program itself has no text
// field outside the pages that stays on screen while the address changes (the
// «Помічник» panel of the SaaS edition is one). This panel is such a field
// without the assistant (for the browser test of typing across pages of the
// drive sessions, `OBLIK_DOCK_WEB_DIR`).
//
// Built from engine/app/ (never shipped, never in a release):
//   flutter build web --no-web-resources-cdn -t e2e/web/dock_field_main.dart \
//     --dart-define=OBLIK_EMBEDDED=true -o $TMPDIR/web-dock
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/bootstrap.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/ds/semantics_id.dart';
import 'package:oblik/core/ui/typed_ahead.dart' show keepTypedKey;
import 'package:oblik/modules.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';
import 'package:web/web.dart' as web;

Future<void> main() {
  WidgetsFlutterBinding.ensureInitialized();
  _logFocus();
  return runOblik(modules: [...clientModules, _testDockModule]);
}

/// Records every change of the framework's focus for the test to read
/// (`window.oblikFocusLog`): the ms of `performance.now()`, the kind of the
/// focused node and the semantics identifier around it.
void _logFocus() {
  final log = JSArray<JSString>();
  globalContext['oblikFocusLog'] = log;
  FocusManager.instance.addListener(() {
    final focus = FocusManager.instance.primaryFocus;
    String? id;
    focus?.context?.visitAncestorElements((e) {
      final w = e.widget;
      if (w is Semantics && (w.properties.identifier ?? '').isNotEmpty) {
        id = w.properties.identifier;
        return false;
      }
      return true;
    });
    final kind = focus is FocusScopeNode ? 'scope' : 'node';
    final name = '$kind ${id ?? '-'}';
    log.callMethod(
      'push'.toJS,
      '${web.window.performance.now().round()} $name'.toJS,
    );
  });
}

/// Ctrl+Shift+L is the key of the «Помічник» panel, which this build does not
/// have (it is the one Ctrl+Shift+letter that the program and the browsers
/// leave free, `ShellKeys.taken`). It opens the panel and puts the focus in it.
const _panelKey = SingleActivator(
  LogicalKeyboardKey.keyL,
  control: true,
  shift: true,
);

final _dock = ShellDock(
  id: 'e2e_note',
  label: 'Нотатка тесту',
  activator: _panelKey,
  build: (_) => const _NotePanel(),
);

final _testDockModule = ClientModule(
  'e2e_note',
  label: 'Нотатка тесту',
  contributes: [
    shellDock.add(_dock),
    shellTopBarAction.add(TopBarAction.openDock(_dock, icon: Icons.edit_note)),
  ],
);

/// The text of the fields survives closing the panel and changing the page.
final _kept = TextEditingController();
final _plain = TextEditingController();

/// Two fields: `field:dockKept` types a key itself when the browser has not
/// delivered its text (`keepTypedKey`, as the question field of the «Помічник»
/// panel does); `field:dockPlain` is a bare `TextField`.
class _NotePanel extends StatefulWidget {
  const _NotePanel();

  @override
  State<_NotePanel> createState() => _NotePanelState();
}

class _NotePanelState extends State<_NotePanel> {
  final _keptFocus = FocusNode(debugLabel: 'dockKept');

  @override
  void dispose() {
    _keptFocus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(16),
    child: Column(
      children: [
        Focus(
          canRequestFocus: false,
          skipTraversal: true,
          includeSemantics: false,
          onKeyEvent: (node, event) {
            keepTypedKey(
              event,
              controller: _kept,
              typing: () => mounted && _keptFocus.hasFocus,
              fieldId: 'field:dockKept',
            );
            return KeyEventResult.ignored;
          },
          child: withSemanticsId(
            'field:dockKept',
            TextField(
              controller: _kept,
              focusNode: _keptFocus,
              autofocus: true,
              decoration: const InputDecoration(labelText: 'Нотатка'),
            ),
          ),
        ),
        const SizedBox(height: 16),
        withSemanticsId(
          'field:dockPlain',
          TextField(
            controller: _plain,
            decoration: const InputDecoration(labelText: 'Інша нотатка'),
          ),
        ),
      ],
    ),
  );
}
