import 'dart:async';
import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../../app_dialog/app_dialog.dart' show DialogHost;
import '../../page/page_style.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../app_dialog/app_dialog.dart';
import '../arrow_focus/arrow_focus.dart';
import '../dialog_style.dart';
import '../dialog_transition/dialog_transition.dart';

/// A bottom sheet on a phone («Нижній аркуш»): a short choice that belongs at
/// the bottom of the screen, near the thumb, such as «Створити» of a section
/// page opened by its floating button.
///
/// It opens through the seam like every dialog
/// (`showAppDialog(builder: (_) => AppSheet(…))`; `showModalBottomSheet` is not
/// used). On a phone (`DsDialog.fillsScreen`) it is a sheet at the bottom edge
/// of the window: as high as its content (at most [DsSheet.maxHeightShare] of
/// the window, then the content scrolls), at most [DsSheet.maxWidth] wide,
/// rounded at the top, with the drag handle and the [title]. It slides up and
/// back down with its route ([DialogTransition], [DialogMotionKind.sheet]);
/// with «less motion» it appears immediately. It closes with `null`:
/// * when pulled down by the handle, the title or the content that does not
///   scroll (or past the top of content that does) further than
///   [DsSheet.dismissShare] of its height, or flicked down faster than
///   [DsSheet.dismissVelocity]; a shorter pull goes back up;
/// * on a tap on the handle (its button «Закрити», `action:dismiss`), a tap on
///   the dimmed page above it, Esc, the system «Назад».
///
/// The keyboard does not wait for the motion: the route takes the focus
/// immediately and the content gives it to its first entry (`autofocus`);
/// arrows move between the entries ([ArrowFocus]).
///
/// On a tablet and a desktop it is the window of [AppDialog]: the same [title],
/// [child] and identifier, with «Закрити» in the action row.
class AppSheet extends StatefulWidget {
  const AppSheet({
    super.key,
    required this.title,
    required this.child,
    this.semanticsId,
    this.size = DialogSize.medium,
    this.padded = false,
    this.scrollable = true,
  });

  final String title;
  final Widget child;

  /// `dialog:<semanticsId>` in the semantics tree, on a phone and in a
  /// window alike.
  final String? semanticsId;

  /// The size of the window on a tablet and a desktop.
  final DialogSize size;

  /// Whether the content keeps the side padding of a dialog; if `false`, the
  /// rows of a list reach the edges.
  final bool padded;

  /// Whether the content is put into a scroll view; `false` if it scrolls
  /// itself (it has its own `ListView`).
  final bool scrollable;

  /// The key of the drag handle (its button «Закрити»).
  static const handleKey = Key('sheet-handle');

  @override
  State<AppSheet> createState() => _AppSheetState();
}

class _AppSheetState extends State<AppSheet>
    with SingleTickerProviderStateMixin {
  /// How far the sheet is pulled down from its place, in logical pixels.
  final _pull = ValueNotifier<double>(0);

  /// The sheet itself: its height decides how far a pull closes it.
  final _sheet = GlobalKey(debugLabel: 'AppSheet');

  /// The content keeps its state when the sheet switches with a window (a
  /// phone turned).
  final _body = GlobalKey(debugLabel: 'AppSheet body');

  late final AnimationController _back = AnimationController(vsync: this)
    ..addListener(_onBack);
  double _backFrom = 0;

  @override
  void dispose() {
    _back.dispose();
    _pull.dispose();
    super.dispose();
  }

  void _onBack() =>
      _pull.value = _backFrom * (1 - DsMotion.standard.transform(_back.value));

  double get _height => _sheet.currentContext?.size?.height ?? 0;

  void _drag(double dy) {
    if (_back.isAnimating) _back.stop();
    _pull.value = math.max(0, _pull.value + dy);
  }

  void _release(double velocity) {
    final pulled = _pull.value;
    if (pulled <= 0) return;
    if (velocity > DsSheet.dismissVelocity ||
        pulled > _height * DsSheet.dismissShare) {
      unawaited(_close());
    } else {
      _settle();
    }
  }

  /// Back up into place, timed as a pane folding back ([DsDuration.collapse]),
  /// or immediately with «less motion».
  void _settle() {
    _backFrom = _pull.value;
    _back.duration = DsMotion.of(context, DsDuration.collapse);
    if (_back.duration == Duration.zero) {
      _pull.value = 0;
      return;
    }
    unawaited(_back.forward(from: 0));
  }

  /// Closes as Esc does; if the sheet does not close (its content asks first),
  /// it goes back up.
  Future<void> _close() async {
    await Navigator.of(context).maybePop();
    if (!mounted) return;
    if (ModalRoute.of(context)?.isCurrent ?? false) _settle();
  }

  /// The content pulled past its top, as the sheet itself.
  bool _onScroll(ScrollNotification n) {
    if (n.metrics.axis != Axis.vertical) return false;
    switch (n) {
      case OverscrollNotification(:final overscroll, dragDetails: _?)
          when overscroll < 0:
        _drag(-overscroll);
      case ScrollUpdateNotification(:final scrollDelta?, dragDetails: _?)
          when _pull.value > 0 && scrollDelta > 0:
        _drag(-scrollDelta);
      case ScrollEndNotification(:final dragDetails):
        _release(dragDetails?.primaryVelocity ?? 0);
      default:
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final window = MediaQuery.sizeOf(context);
    final content = KeyedSubtree(key: _body, child: widget.child);
    if (!DsDialog.fillsScreen(window)) {
      return AppDialog(
        title: widget.title,
        size: widget.size,
        dismiss: DialogDismiss.close,
        padded: widget.padded,
        semanticsId: widget.semanticsId,
        child: content,
      );
    }
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    // Not under the buttons the shell keeps over the dialogs.
    final room =
        window.height -
        DialogHost.topEndBottom.value -
        (DialogHost.topEndBottom.value > 0 ? DsSpace.md : 0);
    final maxHeight = math.min(window.height * DsSheet.maxHeightShare, room);
    final body = Padding(
      padding: EdgeInsets.symmetric(
        horizontal: widget.padded ? DsPage.gutter : 0,
      ),
      child: content,
    );
    final sheet = Material(
      key: _sheet,
      color:
          DialogTheme.of(context).backgroundColor ??
          scheme.surfaceContainerHigh,
      elevation: shape.elevationDialog,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(
          top: Radius.circular(shape.radiusDialog),
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: DsDialog.covered(
        context,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _Handle(onTap: () => unawaited(_close())),
            Padding(
              padding: const EdgeInsets.fromLTRB(
                DsPage.gutter,
                0,
                DsPage.gutter,
                DsSpace.md,
              ),
              child: Text(
                widget.title,
                style: DsText.title(context).strong,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            const Divider(height: 1),
            Flexible(
              child: NotificationListener<ScrollNotification>(
                onNotification: _onScroll,
                child: ArrowFocus(
                  child: widget.scrollable
                      ? SingleChildScrollView(
                          padding: const EdgeInsets.only(bottom: DsSpace.md),
                          child: body,
                        )
                      : body,
                ),
              ),
            ),
          ],
        ),
      ),
    );
    final pulled = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onVerticalDragUpdate: (d) => _drag(d.delta.dy),
      onVerticalDragEnd: (d) => _release(d.primaryVelocity ?? 0),
      onVerticalDragCancel: () => _release(0),
      child: ValueListenableBuilder<double>(
        valueListenable: _pull,
        builder: (context, pull, child) =>
            Transform.translate(offset: Offset(0, pull), child: child),
        child: sheet,
      ),
    );
    Widget result = Align(
      alignment: Alignment.bottomCenter,
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: DsSheet.maxWidth,
          maxHeight: maxHeight,
        ),
        child: DialogTransition(kind: DialogMotionKind.sheet, child: pulled),
      ),
    );
    result = Semantics(
      scopesRoute: true,
      namesRoute: true,
      explicitChildNodes: true,
      label: widget.title,
      child: result,
    );
    final id = widget.semanticsId;
    if (id == null) return result;
    return Semantics(
      identifier: id.startsWith('dialog:') ? id : 'dialog:$id',
      container: true,
      explicitChildNodes: true,
      child: result,
    );
  }
}

/// The drag handle: a pill on the top edge, and the button «Закрити» for a
/// tap and a screen reader.
class _Handle extends StatelessWidget {
  const _Handle({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => withSemanticsId(
    'action:dismiss',
    Semantics(
      button: true,
      label: DialogDismiss.close.label,
      onTap: onTap,
      excludeSemantics: true,
      child: GestureDetector(
        key: AppSheet.handleKey,
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: SizedBox(
          height: DsSheet.handleArea,
          child: Center(
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: Theme.of(context).colorScheme.outline,
                borderRadius: BorderRadius.circular(DsSheet.handleHeight),
              ),
              child: const SizedBox(
                width: DsSheet.handleWidth,
                height: DsSheet.handleHeight,
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
