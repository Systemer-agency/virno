import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_tokens.dart';

/// A button inside a field: calendar, «…», clear. It is only a mouse helper:
/// the field has a key for the same action (F4, Shift+F4), so Tab and Enter
/// never stop on it.
///
/// The tooltip names the key ([shortcut]) for mouse and keyboard users,
/// «Вибрати (F4)»; in the touch mode it shows just [tooltip], «Вибрати»
/// ([AppCommands.withKey]).
class DsFieldButton extends StatelessWidget {
  const DsFieldButton({
    super.key,
    required this.id,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.shortcut,
  });

  /// Its address in the semantics tree: `action:<id>` (`action:date-calendar`
  /// is the calendar of the field «date»; the component sets the identifier,
  /// and screens add none). Unique on its screen.
  final String id;

  final IconData icon;

  /// What the button does, without its key.
  final String tooltip;

  /// The key of the field that does the same; `null` if there is none.
  final SingleActivator? shortcut;
  final VoidCallback? onPressed;

  /// The tooltip as shown in [context]: with the key for the mouse.
  String tooltipIn(BuildContext context) =>
      AppCommands.withKey(context, tooltip, shortcut);

  @override
  Widget build(BuildContext context) => ExcludeFocus(
    // Centered: the suffix box of a field is a little wider than a button.
    child: withSemanticsId(
      'action:$id',
      Center(
        widthFactor: 1,
        heightFactor: 1,
        child: IconButton(
          tooltip: tooltipIn(context),
          onPressed: onPressed,
          icon: Icon(icon),
          iconSize: DsSize.fieldIcon,
          padding: EdgeInsets.zero,
          visualDensity: VisualDensity.standard,
          style: IconButton.styleFrom(
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          ),
          constraints: const BoxConstraints.tightFor(
            width: DsSize.fieldButton,
            height: DsSize.fieldButton,
          ),
        ),
      ),
    ),
  );
}

/// The «ⓘ» button inside a field in the touch mode: a tap shows [message], the
/// whole hint of the field, which the mouse reads by hovering the field and a
/// finger cannot. The tooltip stays until the next touch anywhere. Like every
/// button inside a field, it is not a Tab / Enter stop.
class DsFieldInfoButton extends StatefulWidget {
  const DsFieldInfoButton({super.key, required this.message});

  /// The text the tap shows.
  final String message;

  /// The button's label for screen readers and the driver.
  static const label = 'Підказка';

  @override
  State<DsFieldInfoButton> createState() => _DsFieldInfoButtonState();
}

class _DsFieldInfoButtonState extends State<DsFieldInfoButton> {
  final _tooltip = GlobalKey<TooltipState>();

  void _show() => _tooltip.currentState?.ensureTooltipVisible();

  @override
  Widget build(BuildContext context) => ExcludeFocus(
    child: Center(
      widthFactor: 1,
      heightFactor: 1,
      child: Tooltip(
        key: _tooltip,
        message: widget.message,
        // Shown by the tap only: a long press of the field selects its
        // text, and a finger does not hover.
        triggerMode: TooltipTriggerMode.manual,
        excludeFromSemantics: true,
        // «Підказка», a button: a screen reader and the driver find it.
        child: Semantics(
          label: DsFieldInfoButton.label,
          button: true,
          child: IconButton(
            onPressed: _show,
            icon: const Icon(DsIcons.info),
            iconSize: DsSize.fieldIcon,
            padding: EdgeInsets.zero,
            visualDensity: VisualDensity.standard,
            style: IconButton.styleFrom(
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            ),
            constraints: const BoxConstraints.tightFor(
              width: DsSize.fieldButton,
              height: DsSize.fieldButton,
            ),
          ),
        ),
      ),
    ),
  );
}

/// Several [DsFieldButton]s as one suffix of a field.
class DsFieldActions extends StatelessWidget {
  const DsFieldActions({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: DsSpace.xxs),
    child: Row(mainAxisSize: MainAxisSize.min, children: children),
  );
}
