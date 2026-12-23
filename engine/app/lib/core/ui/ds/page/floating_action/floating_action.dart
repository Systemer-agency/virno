import 'package:material_ui/material_ui.dart';

import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../page_style.dart';

/// The floating button of a phone page («Робоче місце розділу»): the main
/// action, «＋ Створити» of the workplace of a section, at the bottom right
/// under the thumb. The page puts it in the corner ([DsWorkspace.fabMargin])
/// and leaves room under its last block ([DsWorkspace.fabClearance]), so it
/// never covers the content.
///
/// With [extended] it shows the icon and the [label] (Material 3 extended FAB);
/// otherwise it is a circle with the icon alone ([DsWorkspace.fabHeight]) and
/// the label as its tooltip. The page folds it while the user scrolls down,
/// unfolds it on the way up, and keeps it a circle in a window as low as a
/// phone held in landscape. The icon stays in place; only the label slides in
/// and out ([DsDuration.expand], [DsDuration.collapse], [DsMotion.standard]).
///
/// With [shown] `false` it slides below the edge and takes no taps, no focus
/// and no place in the semantics tree (the on-screen keyboard is open, or
/// search results cover the page). With system animations off every change is
/// immediate.
class FloatingAction extends StatefulWidget {
  const FloatingAction({
    super.key,
    required this.label,
    required this.onPressed,
    this.icon = Icons.add,
    this.extended = true,
    this.shown = true,
    this.semanticsId,
  });

  final String label;
  final IconData icon;
  final VoidCallback? onPressed;
  final bool extended;
  final bool shown;

  /// `action:<id>`.
  final String? semanticsId;

  @override
  State<FloatingAction> createState() => _FloatingActionState();
}

class _FloatingActionState extends State<FloatingAction>
    with TickerProviderStateMixin {
  late final AnimationController _label = AnimationController(
    vsync: this,
    duration: DsDuration.expand,
    reverseDuration: DsDuration.collapse,
    value: widget.extended ? 1 : 0,
  );

  late final AnimationController _presence = AnimationController(
    vsync: this,
    duration: DsDuration.itemIn,
    reverseDuration: DsDuration.itemOut,
    value: widget.shown ? 1 : 0,
  );

  late final Animation<double> _width = CurvedAnimation(
    parent: _label,
    curve: DsMotion.standard,
    reverseCurve: DsMotion.standardReverse,
  );

  late final Animation<Offset> _slide =
      Tween(begin: const Offset(0, 2), end: Offset.zero).animate(
        CurvedAnimation(
          parent: _presence,
          curve: DsMotion.enter,
          reverseCurve: DsMotion.exitReverse,
        ),
      );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _label
      ..duration = DsMotion.of(context, DsDuration.expand)
      ..reverseDuration = DsMotion.of(context, DsDuration.collapse);
    _presence
      ..duration = DsMotion.of(context, DsDuration.itemIn)
      ..reverseDuration = DsMotion.of(context, DsDuration.itemOut);
  }

  @override
  void didUpdateWidget(FloatingAction old) {
    super.didUpdateWidget(old);
    if (widget.extended != old.extended) {
      widget.extended ? _label.forward() : _label.reverse();
    }
    if (widget.shown != old.shown) {
      widget.shown ? _presence.forward() : _presence.reverse();
    }
  }

  @override
  void dispose() {
    _label.dispose();
    _presence.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shown = widget.shown;
    final button = Material(
      color: scheme.primaryContainer,
      elevation: DsShape.of(context).elevationMenu,
      shape: const StadiumBorder(),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: widget.onPressed,
        child: SizedBox(
          height: DsWorkspace.fabHeight,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              // The icon sits in the middle of the circle and stays there while
              // the label slides out of the pill.
              const SizedBox(width: _iconInset),
              Icon(
                widget.icon,
                size: DsSize.iconLg,
                color: scheme.onPrimaryContainer,
              ),
              const SizedBox(width: _iconInset),
              SizeTransition(
                sizeFactor: _width,
                axis: Axis.horizontal,
                alignment: AlignmentDirectional.centerStart,
                child: Padding(
                  padding: const EdgeInsetsDirectional.only(end: _labelEnd),
                  child: Text(
                    widget.label,
                    key: const Key('floating-action-label'),
                    maxLines: 1,
                    style: DsText.strong(context)
                        .copyWith(color: scheme.onPrimaryContainer),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    return SlideTransition(
      position: _slide,
      child: IgnorePointer(
        ignoring: !shown,
        child: ExcludeFocus(
          excluding: !shown,
          child: ExcludeSemantics(
            excluding: !shown,
            child: withSemanticsId(
              widget.semanticsId,
              Semantics(
                button: true,
                label: widget.label,
                excludeSemantics: true,
                onTap: widget.onPressed,
                child: widget.extended
                    ? button
                    : Tooltip(message: widget.label, child: button),
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The circle is [DsWorkspace.fabHeight] wide: the icon and an equal
  /// inset on both sides.
  static const double _iconInset = (DsWorkspace.fabHeight - DsSize.iconLg) / 2;

  /// The inset after the label of the pill (Material 3: 20).
  static const double _labelEnd = DsSpace.xl + DsSpace.xs;
}
