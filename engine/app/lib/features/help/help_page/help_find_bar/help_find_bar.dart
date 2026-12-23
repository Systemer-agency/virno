import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/ds/ds.dart';

/// F3 — the next match of the search on the page.
const helpFindNextKey = SingleActivator(LogicalKeyboardKey.f3);

/// Shift+F3 — the previous match.
const helpFindPreviousKey = SingleActivator(LogicalKeyboardKey.f3, shift: true);

/// Search within the open help page (Ctrl+F), at the top right over the text,
/// as in VS Code: the field, «3 з 12», the previous and next match, «Закрити».
///
/// Keys in the field: Enter and F3 go to the next match, Shift+Enter and
/// Shift+F3 to the previous one, Esc closes the bar (the page gives the
/// keyboard back to its text). The search itself (the matches, the current one,
/// the scrolling) belongs to the reader (`HelpReader`): the bar only shows it.
class HelpFindBar extends StatelessWidget {
  const HelpFindBar({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.found,
    required this.onChanged,
    required this.onNext,
    required this.onPrevious,
    required this.onClose,
  });

  final TextEditingController controller;
  final FocusNode focusNode;

  /// The current match (from 1) and the number of matches; `null` if the field
  /// is empty.
  final ({int at, int total})? found;
  final ValueChanged<String> onChanged;
  final VoidCallback onNext;
  final VoidCallback onPrevious;
  final VoidCallback onClose;

  /// The counter text: «3 з 12», «Немає збігів» or nothing.
  static String countText(({int at, int total})? found) => switch (found) {
    null => '',
    (total: 0, at: _) => 'Немає збігів',
    (:final at, :final total) => '$at з $total',
  };

  KeyEventResult _onKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter ||
        key == LogicalKeyboardKey.f3) {
      shift ? onPrevious() : onNext();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.escape && event is KeyDownEvent) {
      onClose();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final shape = DsShape.ofTheme(theme);
    final phone = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
    final count = countText(found);
    final none = found?.total == 0;
    final field = Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onKeyEvent: _onKey,
      child: DsSearchField(
        key: const Key('help-find-field'),
        controller: controller,
        focusNode: focusNode,
        hint: 'Знайти на сторінці',
        onChanged: onChanged,
      ),
    );
    final hasMatches = (found?.total ?? 0) > 0;
    return Material(
      key: const Key('help-find'),
      color: theme.colorScheme.surfaceContainerHigh,
      elevation: shape.elevationDialog,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(shape.radiusControl),
        side: BorderSide(color: theme.colorScheme.outlineVariant),
      ),
      child: Padding(
        padding: const EdgeInsets.all(DsSpace.xs),
        child: Row(
          mainAxisSize: phone ? MainAxisSize.max : MainAxisSize.min,
          children: [
            if (phone)
              Expanded(child: field)
            else
              SizedBox(width: helpFindFieldWidth, child: field),
            const SizedBox(width: DsSpace.md),
            ConstrainedBox(
              constraints: const BoxConstraints(minWidth: helpFindCountWidth),
              child: Text(
                count,
                key: const Key('help-find-count'),
                textAlign: TextAlign.center,
                style: none
                    ? DsText.muted(context)
                    : theme.textTheme.bodyMedium?.copyWith(
                        fontFeatures: DsFont.tabularFigures,
                      ),
              ),
            ),
            ToolbarIconButton(
              key: const Key('help-find-previous'),
              icon: Icons.keyboard_arrow_up,
              tooltip: AppCommands.withKey(
                context,
                'Попередній збіг',
                helpFindPreviousKey,
              ),
              inTabOrder: false,
              onPressed: hasMatches ? onPrevious : null,
            ),
            ToolbarIconButton(
              key: const Key('help-find-next'),
              icon: Icons.keyboard_arrow_down,
              tooltip: AppCommands.withKey(
                context,
                'Наступний збіг',
                helpFindNextKey,
              ),
              inTabOrder: false,
              onPressed: hasMatches ? onNext : null,
            ),
            ToolbarIconButton(
              key: const Key('help-find-close'),
              icon: Icons.close,
              tooltip: AppCommands.withKey(
                context,
                'Закрити пошук',
                const SingleActivator(LogicalKeyboardKey.escape),
              ),
              inTabOrder: false,
              onPressed: onClose,
            ),
          ],
        ),
      ),
    );
  }
}

/// The width of the [HelpFindBar] field beside the page (on a phone it takes
/// the window width).
const double helpFindFieldWidth = 260;

/// The least width of the counter «12 з 120»: the buttons do not jump as
/// the number grows.
const double helpFindCountWidth = 72;
