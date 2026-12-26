import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/input_mode/input_mode.dart';

/// A press area of the side menu: an entry, the logo («Головне») and «Вийти».
///
/// On hover, a barely visible fill appears immediately, in the panel's own text
/// colour whatever the panel's fill; none on the [selected] entry or during a
/// press ([DsHover.navItem]). The keyboard focus is a ring in the colour of the
/// text: the focus fill of the theme is made for a sheet, and the text of a dark
/// panel would vanish on it.
///
/// A finger's long press is not a tap, even when a busy page delivers its press
/// and release late and together ([InputModeScope.heldLong]): it shows the
/// tooltip and does nothing.
class NavInk extends StatefulWidget {
  const NavInk({
    super.key,
    required this.inkKey,
    required this.onTap,
    this.selected = false,
    this.borderRadius,
    required this.child,
  });

  /// The key of the `InkWell`: `nav-<code>` of a section.
  final Key inkKey;
  final VoidCallback onTap;
  final bool selected;
  final BorderRadius? borderRadius;
  final Widget child;

  @override
  State<NavInk> createState() => _NavInkState();
}

class _NavInkState extends State<NavInk> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    return DecoratedBox(
      position: DecorationPosition.foreground,
      decoration: BoxDecoration(
        borderRadius: widget.borderRadius,
        border: _focused
            ? Border.all(
                color: widget.selected
                    ? colors.navSelectedForeground
                    : colors.navForeground,
                width: DsWorkspace.focusRing,
              )
            : null,
      ),
      child: InkWell(
        key: widget.inkKey,
        borderRadius: widget.borderRadius,
        onTap: () {
          if (InputModeScope.heldLong(context)) return;
          widget.onTap();
        },
        onFocusChange: (focused) => setState(() => _focused = focused),
        overlayColor: DsHover.navItem(
          colors.navForeground,
          selected: widget.selected,
        ),
        hoverDuration: DsHover.fade,
        child: widget.child,
      ),
    );
  }
}
