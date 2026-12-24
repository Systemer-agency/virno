import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../../input_mode/input_mode.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../page_style.dart';

/// A «Створити» cell of the workplace of a section («Робоче місце розділу»): an
/// icon, the name of what it creates on up to [lines] lines and, for mouse and keyboard users, the key that does the same (1…5) as
/// a small key cap at its end. It fills the width of its grid cell and is at
/// least [DsWorkspace.actionHeight] high (squarer than a toolbar button, but
/// not one of the «величезні» cards). The line under the name («видаткова
/// накладна, акт») is its tooltip.
///
/// [primary] marks the first action of the area, drawn as a tonal button; the
/// others are quiet outlined ones. A click, Enter or Space runs it. The grid
/// picks a width that holds every name whole. A cell narrower than its name
/// ends it with «…» after the last line, and the whole name is in the tooltip
/// and in the label read aloud.
///
/// A finger has no keys, so in touch mode the key is not shown and the semantic
/// label does not name it.
class ActionTile extends StatelessWidget {
  const ActionTile({
    super.key,
    required this.label,
    required this.onPressed,
    this.hint,
    this.shortcut,
    this.icon = Icons.note_add_outlined,
    this.primary = false,
    this.showIcon = true,
    this.lines = DsWorkspace.actionGridLines,
    this.verb = 'Створити',
    this.tall = false,
    this.focusNode,
    this.semanticsId,
  }) : more = false;

  /// «Ще N ▾» in the last cell of the grid: the actions that did not fit
  /// open in a menu under it (or in the sheet of a phone).
  const ActionTile.more({
    super.key,
    required int count,
    this.verb = 'Створити',
    this.tall = false,
    required this.onPressed,
    this.focusNode,
    this.semanticsId,
  }) : label = count > 0 ? 'Ще $count' : 'Ще',
       hint = null,
       shortcut = null,
       icon = Icons.expand_more,
       primary = false,
       showIcon = false,
       lines = DsWorkspace.actionGridLines,
       more = true;

  /// Whether this is a cell of a phone grid: at least as high as a finger
  /// ([DsSize.touchTarget]).
  final bool tall;

  /// The button «Ще N ▾» of a row ([ActionTile.more]).
  final bool more;

  final String label;

  /// The line under the name, shown as the tooltip.
  final String? hint;

  /// The key of the button as the user reads it («1»); `null` for none.
  final String? shortcut;
  final IconData icon;

  /// The main action of the area: a tonal button.
  final bool primary;

  /// The icon before the name; the grid keeps it on its main cell alone,
  /// so the names have more room.
  final bool showIcon;

  /// The most lines of the name.
  final int lines;

  /// What the button does, read aloud before its name: the title of the block.
  final String verb;
  final VoidCallback? onPressed;
  final FocusNode? focusNode;

  /// `tile:create.<code>`.
  final String? semanticsId;

  /// The width a cell takes around its name, exactly as the cell lays it out:
  /// the paddings, the icon and, with a [key], its key cap (at least
  /// [DsWorkspace.keyCap], wider with larger text). The grid measures it to
  /// tell whether a name fits whole in a cell. The focus ring is drawn over the
  /// edge and takes no width.
  static double chrome(
    BuildContext context, {
    String? key,
    bool hasIcon = true,
  }) {
    var cap = 0.0;
    if (key != null) {
      final p = TextPainter(
        text: TextSpan(text: key, style: _KeyCap.styleOf(context)),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: 1,
      )..layout();
      cap = math.max(DsWorkspace.keyCap, p.width + 2 * DsSpace.xs);
      p.dispose();
    }
    return DsSpace.lg +
        (hasIcon ? DsSize.iconMd + DsSpace.md : 0) +
        (key != null ? DsSpace.md + cap : DsSpace.sm) +
        DsSpace.sm;
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final touch = InputModeScope.of(context) == InputMode.touch;
    final key = touch ? null : shortcut;
    final radius = BorderRadius.circular(DsShape.of(context).radiusControl);
    final height = tall ? DsSize.touchTarget : DsWorkspace.actionHeight;
    // The cell fills its column, so the key caps of a column line up one under
    // the other.
    final foreground = primary ? scheme.onPrimaryContainer : scheme.onSurface;
    final style = ButtonStyle(
      minimumSize: WidgetStatePropertyAll(Size(0, height)),
      // A two-line name in larger text makes the cell taller.
      maximumSize: const WidgetStatePropertyAll(
        Size(double.infinity, double.infinity),
      ),
      padding: const WidgetStatePropertyAll(
        EdgeInsetsDirectional.only(
          start: DsSpace.lg,
          end: DsSpace.sm,
          top: DsSpace.xs,
          bottom: DsSpace.xs,
        ),
      ),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(borderRadius: radius),
      ),
      foregroundColor: WidgetStatePropertyAll(foreground),
      textStyle: WidgetStatePropertyAll(DsText.strong(context)),
    );
    final content = Row(
      children: [
        if (showIcon) ...[
          Icon(
            icon,
            size: DsSize.iconMd,
            color: primary ? scheme.onPrimaryContainer : scheme.primary,
          ),
          const SizedBox(width: DsSpace.md),
        ],
        Expanded(
          child: Text(label, maxLines: lines, overflow: TextOverflow.ellipsis),
        ),
        if (more) ...[
          const SizedBox(width: DsSpace.xs),
          Icon(Icons.expand_more, size: DsSize.iconMd, color: scheme.primary),
        ] else if (key != null) ...[
          const SizedBox(width: DsSpace.md),
          _KeyCap(key, primary: primary),
        ] else
          const SizedBox(width: DsSpace.sm),
      ],
    );
    // The keyboard sees where it is: a ring of the accent around the focused
    // button (the overlay alone is too quiet on a tonal fill).
    final side = WidgetStateProperty.resolveWith<BorderSide?>(
      (states) => states.contains(WidgetState.focused)
          ? BorderSide(color: scheme.primary, width: DsWorkspace.focusRing)
          : primary
          ? BorderSide.none
          : BorderSide(color: scheme.outlineVariant),
    );
    final Widget button = primary
        ? FilledButton.tonal(
            focusNode: focusNode,
            onPressed: onPressed,
            style: style.copyWith(
              backgroundColor: WidgetStatePropertyAll(scheme.primaryContainer),
              side: side,
            ),
            child: content,
          )
        : OutlinedButton(
            focusNode: focusNode,
            onPressed: onPressed,
            style: style.copyWith(
              side: side,
              backgroundColor: WidgetStatePropertyAll(scheme.surface),
            ),
            child: content,
          );
    final tip = hint;
    return withSemanticsId(
      semanticsId,
      Semantics(
        button: true,
        label: more
            ? '$verb: ${label.toLowerCase()}'
            : key == null
            ? '$verb: $label'
            : '$verb: $label, клавіша $key',
        excludeSemantics: true,
        onTap: onPressed,
        child: tip == null || tip.isEmpty
            ? button
            : Tooltip(message: '$label — $tip', child: button),
      ),
    );
  }
}

/// The key of a button, drawn as a small key cap.
class _KeyCap extends StatelessWidget {
  const _KeyCap(this.text, {required this.primary});

  final String text;
  final bool primary;

  /// The text of a key cap: what [ActionTile.chrome] measures.
  static TextStyle styleOf(BuildContext context) =>
      DsText.caption(context).copyWith(fontFeatures: DsFont.tabularFigures);

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final color = primary ? scheme.onPrimaryContainer : scheme.onSurfaceVariant;
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border.all(
          color: color.withValues(alpha: DsWorkspace.keyCapEdge),
        ),
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minWidth: DsWorkspace.keyCap),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xs),
          child: Text(
            text,
            textAlign: TextAlign.center,
            style: styleOf(context).copyWith(color: color),
          ),
        ),
      ),
    );
  }
}
