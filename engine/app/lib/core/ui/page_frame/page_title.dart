part of 'page_frame.dart';

/// The title and subtitle of a page, each a line that copies itself: the name
/// of a document, a report or a card, and the number with the date under it,
/// can be pasted into a letter or a note without retyping them.
///
/// - The right button on a line opens its menu at the pointer: «Копіювати
///   назву» and the entry of the subtitle (`PageFrame.subtitleCopyLabel`, by
///   default «Копіювати «…»» with the text). A finger opens the same menu with
///   a long press.
/// - Nothing appears under the mouse (DsHover): there is no copy button after
///   the text, the right-button menu does the same, and the keyboard copies
///   from the menu of the page (the «⋮» of a document).
/// - The « *» of unsaved changes is drawn after the title but is not part of it
///   and is never copied (`PageFrame.dirty`).
///
/// There is no double click: elsewhere it selects a word of a text, so it would
/// only surprise here.
class _PageTitle extends StatelessWidget {
  const _PageTitle({
    required this.title,
    required this.dirty,
    required this.subtitle,
    required this.subtitleCopyLabel,
    required this.copySubtitle,
    required this.status,
    required this.narrow,
    required this.phone,
  });

  final String title;
  final bool dirty;
  final String? subtitle;
  final String? subtitleCopyLabel;
  final bool copySubtitle;

  /// Beside the subtitle.
  final Widget? status;
  final bool narrow;
  final bool phone;

  @override
  Widget build(BuildContext context) {
    final sub = subtitle;
    final entries = [
      ActionMenuEntry(
        id: PageFrame.copyTitleId,
        label: PageFrame.copyTitleLabel,
        icon: DsIcons.copy,
        onPressed: () => unawaited(PageFrame.copy(context, title)),
      ),
      if (sub != null && sub.isNotEmpty && copySubtitle)
        ActionMenuEntry(
          id: PageFrame.copySubtitleId,
          label: subtitleCopyLabel ?? PageFrame.copyLabelOf(sub),
          icon: DsIcons.copy,
          onPressed: () => unawaited(PageFrame.copy(context, sub)),
        ),
    ];
    // A subtitle that only tells (`PageFrame.copySubtitle`) is a plain line.
    Widget subtitleLine(Widget text) => copySubtitle && sub != null
        ? _CopyLine(entries: entries, child: text)
        : text;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        _CopyLine(
          entries: entries,
          child: OverflowText(
            dirty ? '$title${PageFrame.dirtyMark}' : title,
            style: PageFrame._titleStyle(context, narrow: narrow, phone: phone),
            // A long report name next to the buttons of its page takes two
            // smaller lines instead of being cut off with «…».
            wrapStyle: DsText.title(context),
          ),
        ),
        if (sub != null)
          // In the window of a phone the subtitle wraps: the whole of a
          // long description is read.
          if (phone)
            subtitleLine(
              Text(
                sub,
                key: PageFrame.subtitleKey,
                style: DsText.muted(context),
              ),
            )
          else
            Row(
              spacing: DsSpace.md,
              children: [
                Flexible(
                  child: subtitleLine(
                    OverflowText(
                      sub,
                      key: PageFrame.subtitleKey,
                      style: DsText.muted(context),
                    ),
                  ),
                ),
                ?status,
              ],
            ),
      ],
    );
  }
}

/// One line of [_PageTitle]: [child] (the text) with the menu of the right
/// button and of a long press of a finger.
class _CopyLine extends StatelessWidget {
  const _CopyLine({required this.entries, required this.child});

  /// The menu of the line.
  final List<ActionMenuEntry> entries;
  final Widget child;

  void _menu(BuildContext context, Offset position) =>
      unawaited(showEntryMenu(context, position: position, entries: entries));

  @override
  Widget build(BuildContext context) => MenuClick(
    behavior: HitTestBehavior.opaque,
    // The menu is for the mouse and touch: in the semantics tree the title
    // stays the text of the `page:<route>` node rather than a button (a screen
    // reader and the driver read it as the page). The right button opens the
    // menu on press.
    onMenu: (at) => _menu(context, at),
    // Touch: a long press opens the same menu. Touch only: holding the mouse
    // button down does not.
    child: FingerLongPress(
      behavior: HitTestBehavior.opaque,
      onLongPressStart: (d) => _menu(context, d.globalPosition),
      // A truncated title shows its tooltip on hover only: a finger's long
      // press opens the line's menu, not the tooltip. Otherwise the first
      // press, still in mouse mode, goes to the tooltip and the menu does not
      // open.
      child: TooltipTheme(
        data: TooltipTheme.of(context)
            .copyWith(triggerMode: TooltipTriggerMode.manual),
        child: child,
      ),
    ),
  );
}
