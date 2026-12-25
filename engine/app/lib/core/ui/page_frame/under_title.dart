part of 'page_frame.dart';

/// The content under the title bar with a thin line on its top edge while a part
/// of it is scrolled away under the title. The line takes no room.
class _UnderTitle extends StatefulWidget {
  const _UnderTitle({required this.child});

  final Widget child;

  @override
  State<_UnderTitle> createState() => _UnderTitleState();
}

class _UnderTitleState extends State<_UnderTitle> {
  bool _scrolled = false;

  /// Only what scrolls right under the title counts: a list whose top edge is the
  /// edge of the content (a table in a sheet has a header of its own).
  bool _onScroll(ScrollUpdateNotification n) {
    final at = n.context;
    if (n.metrics.axis != Axis.vertical || at == null) return false;
    final list = at.findRenderObject();
    final own = context.findRenderObject();
    if (list is! RenderBox ||
        own is! RenderBox ||
        !list.attached ||
        !list.hasSize) {
      return false;
    }
    if (list.localToGlobal(Offset.zero, ancestor: own).dy > 1) return false;
    final scrolled = n.metrics.extentBefore > 0;
    if (scrolled == _scrolled) return false;
    // A list that shrinks corrects its place during the layout.
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) setState(() => _scrolled = scrolled);
      });
    } else {
      setState(() => _scrolled = scrolled);
    }
    return false;
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollUpdateNotification>(
        onNotification: _onScroll,
        child: DecoratedBox(
          position: DecorationPosition.foreground,
          decoration: BoxDecoration(
            border: _scrolled
                ? Border(
                    top: BorderSide(
                      color: Theme.of(context).colorScheme.outlineVariant,
                    ),
                  )
                : null,
          ),
          child: widget.child,
        ),
      );
}
