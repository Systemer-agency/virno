import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../../app_dialog/app_dialog.dart';
import '../../buttons/action_bar/action_bar.dart';
import '../../buttons/danger_button/danger_button.dart';
import '../../buttons/key_label/key_label.dart';
import '../../dialogs/app_dialog/app_dialog.dart';
import '../../icons/ds_icons.dart';
import '../../tabs/app_segmented/app_segmented.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../marked_image/marked_image.dart';
import '../screenshot_marks.dart';

/// Lets the user mark a place on a screenshot (engine/docs/help/01-platform.md,
/// «Повідомлення про проблему»): the tools «Стрілка», «Овал», «Прямокутник»
/// above the picture, «Скасувати» to undo the last mark and «Очистити» to
/// remove them all. The picture takes the rest of the space, and dragging on it
/// draws with the chosen tool.
///
/// **Keyboard**: 1, 2, 3 choose the tool (a digit is the same key in every
/// layout, the numpad included); Ctrl+Z undoes the last change, «Очистити» too
/// (it is matched by the position of the Z key, so the Ukrainian layout works
/// as well). [onChanged] receives every change immediately, so closing the
/// editor in any way loses nothing.
class MarkupEditor extends StatefulWidget {
  const MarkupEditor({
    super.key,
    required this.png,
    this.initial = const [],
    required this.onChanged,
    this.autofocus = true,
  });

  final Uint8List png;

  /// The existing marks; Ctrl+Z undoes them one by one too.
  final List<ScreenshotMark> initial;
  final ValueChanged<List<ScreenshotMark>> onChanged;
  final bool autofocus;

  /// The tool keys: the digit row and the numpad.
  static final toolKeys = <LogicalKeyboardKey, MarkTool>{
    LogicalKeyboardKey.digit1: MarkTool.arrow,
    LogicalKeyboardKey.numpad1: MarkTool.arrow,
    LogicalKeyboardKey.digit2: MarkTool.oval,
    LogicalKeyboardKey.numpad2: MarkTool.oval,
    LogicalKeyboardKey.digit3: MarkTool.rect,
    LogicalKeyboardKey.numpad3: MarkTool.rect,
  };

  @override
  State<MarkupEditor> createState() => _MarkupEditorState();
}

class _MarkupEditorState extends State<MarkupEditor> {
  MarkTool _tool = MarkTool.arrow;
  late List<ScreenshotMark> _marks = List.unmodifiable(widget.initial);

  /// The marks before each change, the latest last. Marks that existed when the
  /// editor opened are undone one by one, as if just drawn.
  late final List<List<ScreenshotMark>> _history = [
    for (var i = 0; i < widget.initial.length; i++)
      List.unmodifiable(widget.initial.sublist(0, i)),
  ];

  void _set(List<ScreenshotMark> marks, {bool record = true}) {
    setState(() {
      if (record) _history.add(_marks);
      _marks = List.unmodifiable(marks);
    });
    widget.onChanged(_marks);
  }

  void _add(ScreenshotMark mark) => _set([..._marks, mark]);

  void _undo() {
    if (_history.isEmpty) return;
    _set(_history.removeLast(), record: false);
  }

  void _clear() {
    if (_marks.isEmpty) return;
    _set(const []);
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    final plain =
        !keyboard.isControlPressed &&
        !keyboard.isAltPressed &&
        !keyboard.isMetaPressed;
    final tool = MarkupEditor.toolKeys[event.logicalKey];
    if (tool != null && plain && event is KeyDownEvent) {
      setState(() => _tool = tool);
      return KeyEventResult.handled;
    }
    final z =
        event.logicalKey == LogicalKeyboardKey.keyZ ||
        event.physicalKey == PhysicalKeyboardKey.keyZ;
    if (z &&
        AppCommands.primaryHeld &&
        !keyboard.isShiftPressed &&
        !keyboard.isAltPressed) {
      _undo();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) => Focus(
    autofocus: widget.autofocus,
    onKeyEvent: _onKey,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ActionBar(
          compact: DsBreakpoint.isLowWindow(MediaQuery.sizeOf(context)),
          trailing: [
            Text(
              _marks.isEmpty
                  ? 'Перетягніть мишею, щоб позначити місце'
                  : 'Позначок: ${_marks.length}',
              key: const Key('markup-count'),
              style: DsText.captionMuted(context),
            ),
          ],
          children: [
            AppSegmented<MarkTool>(
              key: const Key('markup-tools'),
              segments: [
                for (final t in MarkTool.values)
                  AppSegment(
                    t,
                    '${t.label} (${t.key})',
                    icon: t.icon,
                    key: Key('markup-tool-${t.name}'),
                  ),
              ],
              selected: _tool,
              onChanged: (t) => setState(() => _tool = t),
            ),
            TextButton.icon(
              key: const Key('markup-undo'),
              onPressed: _history.isEmpty ? null : _undo,
              icon: const Icon(DsIcons.undo),
              label: KeyLabel(
                AppCommands.withKey(
                  context,
                  'Скасувати',
                  const PrimaryActivator(LogicalKeyboardKey.keyZ),
                ),
              ),
            ),
            DangerButton.text(
              key: const Key('markup-clear'),
              onPressed: _marks.isEmpty ? null : _clear,
              icon: DsIcons.delete,
              label: const Text('Очистити'),
            ),
          ],
        ),
        const SizedBox(height: DsSpace.md),
        Expanded(
          child: MarkedImage(
            key: const Key('markup-canvas'),
            png: widget.png,
            marks: _marks,
            tool: _tool,
            onMark: _add,
          ),
        ),
      ],
    ),
  );
}

/// Opens the [MarkupEditor] over the whole window for [png] with the existing
/// [marks] and returns the marks as they are when it closes, whether by
/// «Готово» (Ctrl+Enter), the close button or Esc: closing never discards marks
/// («Очистити» does).
Future<List<ScreenshotMark>> showMarkupEditor(
  BuildContext context, {
  required Uint8List png,
  List<ScreenshotMark> marks = const [],
}) async {
  var current = marks;
  await showAppDialog<void>(
    context,
    pageBound: false,
    builder: (context) {
      void done() => Navigator.of(context).pop();
      // The editor's keys; a finger has none of them.
      final legend = AppCommands.byInput(
        context,
        keys:
            '1 — стрілка, 2 — овал, 3 — прямокутник · '
            '${AppCommands.hint(AppCommands.undo)} — скасувати '
            '· Esc — закрити, позначки лишаться',
        touch: '',
      );
      return AppDialog(
        key: const Key('markup-dialog'),
        semanticsId: 'markup',
        size: DialogSize.full,
        title: 'Позначити на знімку екрана',
        icon: DsIcons.sign,
        closeButton: true,
        dismiss: DialogDismiss.none,
        footer: legend.isEmpty
            ? null
            : Text(legend, style: DsText.captionMuted(context)),
        primary: DialogPrimary.button(
          key: const Key('markup-done'),
          onPressed: done,
          icon: DsIcons.tick,
          label: KeyLabel(
            AppCommands.withKey(context, 'Готово', AppCommands.submit),
          ),
        ),
        scrollable: false,
        child: MarkupEditor(
          png: png,
          initial: marks,
          onChanged: (m) => current = m,
        ),
      );
    },
  );
  return current;
}
