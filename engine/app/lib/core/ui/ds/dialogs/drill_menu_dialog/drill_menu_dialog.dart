// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../app_dialog/app_dialog.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../app_dialog/app_dialog.dart';
import '../dialog_style.dart';

/// One entry of a [DrillMenuDialog].
class DrillMenuOption<T> {
  const DrillMenuOption({
    required this.value,
    required this.label,
    this.subtitle,
    this.icon,
    this.selected = false,
    this.key,
  });

  /// What the dialog pops when the entry is chosen.
  final T value;
  final String label;

  /// The second line under [label]; none if `null` or empty (such as a key that
  /// the touch mode drops: `AppCommands.byInput` with `touch: ''`).
  final String? subtitle;
  final IconData? icon;

  /// The current choice: marked with ✓ and focused when the menu opens.
  final bool selected;
  final Key? key;
}

/// A short menu in a dialog: «what to open» on a drill-down, a choice of a
/// document type or a value. ↑↓ / Tab move, Enter or a click chooses (the
/// dialog pops the entry's value), Esc closes with `null`. Entries may be
/// grouped by [sections] headings.
class DrillMenuDialog<T> extends StatelessWidget {
  const DrillMenuDialog({
    Key? key,
    required this.title,
    this.options = const [],
    this.sections = const [],
    this.size = DialogSize.small,
  }) : _key = key;

  final Key? _key;
  final String title;
  final List<DrillMenuOption<T>> options;

  /// Grouped entries: heading → entries (after [options]).
  final List<(String, List<DrillMenuOption<T>>)> sections;
  final DialogSize size;

  @override
  Widget build(BuildContext context) {
    final all = [...options, for (final (_, entries) in sections) ...entries];
    final focused = all.where((o) => o.selected).firstOrNull ?? all.firstOrNull;
    Widget entry(DrillMenuOption<T> o) {
      return DrillMenuEntry(
        key: o.key,
        autofocus: identical(o, focused),
        label: o.label,
        subtitle: o.subtitle,
        icon: o.icon,
        selected: o.selected,
        onPressed: () => Navigator.of(context).pop(o.value),
      );
    }

    return AppDialog(
      key: _key,
      semanticsId: 'drill',
      // It is a choice from a few entries, so it stays a window in the middle
      // even on a phone.
      alert: true,
      title: title,
      size: size,
      dismiss: DialogDismiss.none,
      padded: false,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final o in options) entry(o),
          for (final (heading, entries) in sections) ...[
            DrillMenuHeading(heading),
            for (final o in entries) entry(o),
          ],
        ],
      ),
    );
  }
}

/// An entry of [DrillMenuDialog]: a full-width row, focusable, Enter and
/// a click press it.
class DrillMenuEntry extends StatelessWidget {
  const DrillMenuEntry({
    super.key,
    required this.label,
    required this.onPressed,
    this.subtitle,
    this.icon,
    this.selected = false,
    this.highlighted = false,
    this.autofocus = false,
  });

  final String label;

  /// The second line under [label]; none if `null` or empty (such as a key that
  /// the touch mode drops: `AppCommands.byInput` with `touch: ''`).
  final String? subtitle;
  final IconData? icon;
  final bool selected;

  /// The entry that Enter picks in a menu driven from a search field (the focus
  /// stays in the field); it is painted as the current row.
  final bool highlighted;
  final VoidCallback onPressed;
  final bool autofocus;

  @override
  Widget build(BuildContext context) {
    final icon = this.icon;
    final subtitle = this.subtitle;
    final entry = InkWell(
      autofocus: autofocus,
      onTap: onPressed,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: DsDialog.padding,
          vertical: DsSpace.md,
        ),
        child: Row(
          children: [
            if (icon != null) ...[
              Icon(icon, size: DsSize.iconMd),
              const SizedBox(width: DsSpace.lg),
            ],
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(label, style: selected ? DsText.strong(context) : null),
                  if (subtitle != null && subtitle.isNotEmpty)
                    Text(subtitle, style: DsText.captionMuted(context)),
                ],
              ),
            ),
            if (selected) ...[
              const SizedBox(width: DsSpace.lg),
              Icon(
                DsIcons.tick,
                size: DsSize.iconMd,
                color: Theme.of(context).colorScheme.primary,
              ),
            ],
          ],
        ),
      ),
    );
    return withSemanticsId(
      actionIdOf(key),
      highlighted
          ? ColoredBox(
              color: Theme.of(context).colorScheme.primaryContainer,
              child: entry,
            )
          : entry,
    );
  }
}

/// A group heading of a drill menu.
class DrillMenuHeading extends StatelessWidget {
  const DrillMenuHeading(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      DsDialog.padding,
      DsSpace.md,
      DsDialog.padding,
      DsSpace.xs,
    ),
    child: Text(
      text,
      style: DsText.caption(context).strong
          .copyWith(color: Theme.of(context).colorScheme.primary),
    ),
  );
}
