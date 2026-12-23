import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

/// The standard dialog sizes («Діалоги»).
///
/// A dialog never sets its width in pixels. It takes one of these sizes
/// (through `AppDialog(size:)`), and the size follows the window: a wide screen
/// gets more rows, and a small one does not overflow.
enum DialogSize {
  /// A short question or one or two fields: a confirmation without
  /// details, a name, the month picker. 400 px wide, as high as the
  /// content.
  small(maxWidth: 400),

  /// A question with an explanation, a form of a few fields, a short
  /// list: 560 px wide, as high as the content.
  medium(maxWidth: 560),

  /// Two panes side by side, each holding a medium dialog's content: the preset
  /// periods beside a two-month calendar (a period field's window). 800 px
  /// wide, as tall as the content.
  wide(maxWidth: 800),

  /// A list, a table, a picker, a catalog card, XML, a document snapshot:
  /// 80 % of the window up to 1100 px, 85 % of its height.
  large(maxWidth: 1100, widthFactor: 0.8, heightFactor: 0.85),

  /// The whole window, only for viewing a print or a file: a print preview with
  /// its own toolbar, an attachment, a screenshot being marked. A screen that
  /// shows data is a shell page with «←»
  /// (`test/architecture/full_window_dialog_test.dart`).
  full(maxWidth: double.infinity, heightFactor: 1);

  const DialogSize({
    required this.maxWidth,
    this.widthFactor = 1,
    this.heightFactor,
  });

  /// The dialog's maximum width.
  final double maxWidth;

  /// Share of the window's width.
  final double widthFactor;

  /// The share of the window height the dialog takes; `null` means as tall as
  /// its content, up to [contentMaxHeightFactor] of the window.
  final double? heightFactor;

  /// Whether the dialog has its own height (filled by a list or table) rather
  /// than its content's height.
  bool get fixedHeight => heightFactor != null;

  /// How tall a content-sized dialog ([small], [medium]) can get before its
  /// body scrolls.
  static const double contentMaxHeightFactor = 0.85;

  /// The minimum dialog width, unless the window itself is narrower.
  static const double minWidth = 360;

  /// The minimum height of a dialog with its own height, unless the window
  /// itself is shorter.
  static const double minHeight = 240;

  /// Space between the dialog and the edges of the window, on each side.
  static const double inset = 24;
}

/// The box of a dialog of [size] in the current window: `width` is its width;
/// `height` is its height for a [DialogSize.fixedHeight] size and the most it
/// may grow to otherwise.
({double width, double height}) dialogSize(
  BuildContext context, [
  DialogSize size = DialogSize.large,
]) {
  final window = MediaQuery.sizeOf(context);
  if (size == DialogSize.full) {
    return (width: window.width, height: window.height);
  }
  final availW = math.max(0.0, window.width - 2 * DialogSize.inset);
  final availH = math.max(0.0, window.height - 2 * DialogSize.inset);
  final w = math.min(size.maxWidth, window.width * size.widthFactor);
  final h =
      window.height * (size.heightFactor ?? DialogSize.contentMaxHeightFactor);
  return (
    width: math.min(availW, math.max(math.min(DialogSize.minWidth, availW), w)),
    height: math.min(
      availH,
      math.max(math.min(DialogSize.minHeight, availH), h),
    ),
  );
}
