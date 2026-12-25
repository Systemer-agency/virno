import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../app_dialog/app_dialog.dart' show DialogHost;
import '../page/page_style.dart';
import '../tokens/ds_colors.dart';
import '../tokens/ds_tokens.dart';
import 'app_dialog/app_dialog.dart';

/// Spacing of a dialog.
abstract final class DsDialog {
  /// Left and right padding of the header, the body and the action row.
  static const double padding = DsSpace.xxl;

  /// Header: space above the title.
  static const double headerTop = DsSpace.xl;

  /// Header: space under the title (before the body).
  static const double headerBottom = DsSpace.md;

  /// Header with the close icon: the icon's own padding replaces part of
  /// the right padding.
  static const double headerCloseRight = DsSpace.md;

  /// Space around the action row.
  static const double actionsTop = DsSpace.xl;
  static const double actionsBottom = DsSpace.xl;

  /// Gap between the buttons of the action row and between the header's
  /// commands.
  static const double actionGap = DsSpace.md;

  /// A dialog anchored at the top ([AppDialog.top], the command palette) is
  /// this far below the top edge of the window: under the top bar.
  static const double topOffset = 80;

  /// Space between paragraphs and blocks of a dialog's body.
  static const double gap = DsSpace.lg;

  /// The longest time a dialog takes to disappear: a phone page or a bottom
  /// sheet sliding down ([DsDuration.sheetClose]; a window fades out in
  /// [DsDuration.dialogClose]). Code that waits for a dialog to be gone (the
  /// page taking its focus back after the dialog handed it over) waits this
  /// long.
  static const Duration longestExit = DsDuration.sheetClose;

  /// Whether dialogs and cards fill a window of size [window] as pages: a phone
  /// window (`DsBreakpoint.isCompactWindow`), which is narrower than
  /// `DsBreakpoint.phone` or as low as a phone held landscape
  /// (`DsBreakpoint.compactHeight`). A tablet and a desktop keep the windows of
  /// the cascade.
  static bool fillsScreen(Size window) => DsBreakpoint.isCompactWindow(window);

  /// [dialog], filling the window, placed under the buttons the shell keeps
  /// over the dialogs ([DialogHost.topEndBottom]). With [always] (a frame with
  /// its own header: Ctrl+K, the print preview) this applies whenever there are
  /// such buttons, with a gap of at least the height of the top bar. Otherwise
  /// (a page whose header stays out of their strip, [DialogHost.topEndRoom]) it
  /// applies only when they reach lower than its header, because a banner above
  /// the top bar pushed them down.
  static Widget belowTopEnd(Widget dialog, {bool always = false}) =>
      ValueListenableBuilder<double>(
        valueListenable: DialogHost.topEndBottom,
        builder: (context, bottom, child) {
          final under = bottom <= 0
              ? 0.0
              : always
              ? math.max(DsPage.titleBarHeight, bottom + DsSpace.md)
              : bottom > DsPage.titleBarHeight
              ? bottom + DsSpace.md
              : 0.0;
          return Padding(
            padding: EdgeInsets.only(top: under),
            child: child,
          );
        },
        child: dialog,
      );

  /// Esc closes a dialog: the key of the close icon's tooltip.
  static const closeKey = SingleActivator(LogicalKeyboardKey.escape);

  /// «Назад» of a dialog shown as a phone page, when the dialog has no dismiss
  /// button.
  static const backLabel = 'Назад';

  /// The key of «Назад» of a dialog or a card shown as a phone page; a dismiss
  /// button with its own key keeps that key there.
  static const backKey = Key('dialog-back');

  /// The barrier of a dialog opened over another dialog: only the first dialog
  /// of the stack dims the page, so it does not get darker with every level.
  static const nestedBarrier = Colors.transparent;

  /// Veil over a dialog that has another dialog above it. With one scrim for
  /// the whole stack, the veil distinguishes the active dialog from those under
  /// it (inactive windows). It is a theme colour (`DsColors.coveredVeil`),
  /// because a black veil is invisible on a dark dialog.
  static Color coveredVeil(BuildContext context) =>
      DsColors.of(context).coveredVeil;

  /// Veil over the body of a card that has another card above it: only the
  /// header of a parent card stays readable in the cascade — its fields do
  /// not show from under a narrower card above.
  static Color coveredBodyVeil(BuildContext context) => surface(context);

  /// The fill of a dialog, a card of the cascade and a sheet: the layer over the
  /// page (`DsColors.overlay`, installed as `DialogThemeData.backgroundColor`).
  static Color surface(BuildContext context) =>
      DialogTheme.of(context).backgroundColor ?? DsColors.of(context).overlay;

  /// [child] (the box of a dialog) under [coveredVeil] while another
  /// dialog of the seam is open above it. The tree keeps its shape, so the
  /// dialog's state survives the change.
  static Widget covered(BuildContext context, {required Widget child}) =>
      _veiled(context, DialogHost.openCount, coveredVeil(context), child);

  /// Puts [coveredBodyVeil] over [child] (the body of a card) while another
  /// card (`showAppCard`) is above it; a question or a picker over the card
  /// leaves its fields visible.
  static Widget coveredByCard(BuildContext context, {required Widget child}) =>
      _veiled(context, DialogHost.topCard, coveredBodyVeil(context), child);

  /// Puts [veil] over [child] while [above] (the top layer) is above the layer
  /// of the dialog that holds [context]. The veil is beside [child] in a stack,
  /// not around it: the ink of list tiles and buttons stays on the dialog's
  /// `Material`, and the tree of [child] keeps its shape, so the dialog's state
  /// survives the change.
  static Widget _veiled(
    BuildContext context,
    ValueListenable<int> above,
    Color veil,
    Widget child,
  ) {
    final layer = DialogHost.layerOf(context);
    if (layer == null) return child;
    return Stack(
      fit: StackFit.passthrough,
      children: [
        child,
        Positioned.fill(
          child: IgnorePointer(
            child: ValueListenableBuilder<int>(
              valueListenable: above,
              builder: (context, top, _) => top > layer
                  ? ColoredBox(color: veil)
                  : const SizedBox.shrink(),
            ),
          ),
        ),
      ],
    );
  }
}

/// The bottom sheet of a phone (`AppSheet`, «Нижній аркуш»): Material 3 sizes.
abstract final class DsSheet {
  /// The drag handle on the top edge: a pill this wide and this thick.
  static const double handleWidth = 32;
  static const double handleHeight = 4;

  /// The tap area of the handle (its button «Закрити»): a finger's
  /// height.
  static const double handleArea = DsSize.touchTarget;

  /// A sheet is never wider than this (a phone held landscape): Material 3
  /// bottom sheets stop at 640.
  static const double maxWidth = 640;

  /// A sheet as high as its content takes at most this share of the window
  /// height; beyond it the content scrolls.
  static const double maxHeightShare = 0.9;

  /// A sheet pulled down further than this share of its height closes when
  /// released; otherwise it goes back up.
  static const double dismissShare = 0.3;

  /// A flick down faster than this (logical pixels a second) closes the
  /// sheet however little it was pulled (Material `BottomSheet`: 700).
  static const double dismissVelocity = 700;
}
