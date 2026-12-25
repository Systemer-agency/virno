import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../diagnostics/client_diagnostics.dart';
import '../../icons/ds_icons.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../notice_banner/notice_banner.dart';
import '../tooltip_escape/tooltip_escape.dart';

/// Durations of snack bars.
abstract final class DsSnack {
  /// An outcome: «Документ записано», «Відкрито …».
  static const plain = Duration(seconds: 4);

  /// An error: longer, it has to be read.
  static const error = Duration(seconds: 6);

  /// How long a snack bar with an action stays, to give time to reach the
  /// action. It still disappears by itself afterwards (by default a snack bar
  /// with an action stays until dismissed).
  static const withAction = Duration(seconds: 12);
}

/// The button of a snack bar: «Відкрити», «Скасувати».
final class SnackAction {
  const SnackAction(this.label, this.onPressed);

  final String label;
  final VoidCallback onPressed;
}

/// Where the snack bars of a screen go: the messenger, the colours and the
/// window width of a context, captured up front, because the page may be
/// replaced before an asynchronous action ends (the first save of a document
/// replaces the route).
///
/// In a phone window ([DsBreakpoint.isCompactWindow]: narrower than a phone, or
/// a phone turned on its side, lower than [DsBreakpoint.compactHeight]) the
/// message is not a bar floating over the bottom of the page, where it would
/// cover the buttons and fields under a table for seconds. It is a strip at the
/// top of the window ([Snack] in a `MaterialBanner`), over the program bar
/// ([DsSize.topBar]: the menu, the month, the search): the page under it stays
/// in place, so what the user is looking at does not move, and «←» and the
/// page's buttons stay under the finger. It starts to the right of «☰»
/// ([_menuPlace]), so after «Документ проведено» the menu opens immediately,
/// without waiting for the message to disappear. The strip disappears by itself
/// after the same time, and «×» closes it immediately.
///
/// Every message, including one with an action, disappears by itself after its
/// time and has «×»: a `SnackBar` with an action persists by default
/// (`persist ?? action != null` of `material_ui`: «If not provided, but the
/// snackbar action is not null, the snackbar will persist as well»), so [show]
/// sets `persist: false`; its «×» is a button of the message itself, with the
/// icon of virno. Esc closes the message shown if nothing under the focus took
/// the key ([SnackEscape]).
final class SnackHost {
  SnackHost._(this._messenger, this._scheme, this._phone);

  /// `null` when [context] has no `ScaffoldMessenger` (a test without one).
  static SnackHost? of(BuildContext context) {
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (messenger == null) return null;
    final window = MediaQuery.maybeSizeOf(context);
    return SnackHost._(
      messenger,
      Theme.of(context).colorScheme,
      window != null && DsBreakpoint.isCompactWindow(window),
    );
  }

  final ScaffoldMessengerState _messenger;
  final ColorScheme _scheme;
  final bool _phone;

  /// The space for «☰» at the start of the program's top bar, which the strip
  /// leaves free.
  static const double _menuPlace = DsSize.topBar + DsSpace.md;

  /// The messages of [show] on the screen or waiting in the queue of a
  /// messenger: the snack bars and the strips of a phone, by messenger.
  static final _snacks = <ScaffoldMessengerState, int>{};
  static final _strips = <ScaffoldMessengerState, int>{};

  static void _track(
    Map<ScaffoldMessengerState, int> open,
    ScaffoldMessengerState messenger,
    Future<Object?> closed,
  ) {
    open[messenger] = (open[messenger] ?? 0) + 1;
    unawaited(
      closed.whenComplete(() {
        final left = (open[messenger] ?? 1) - 1;
        if (left <= 0) {
          open.remove(messenger);
        } else {
          open[messenger] = left;
        }
      }),
    );
  }

  /// Closes the message from [show] that is currently shown under [context]
  /// (Esc, [SnackEscape]); returns `false` if there is none, and then the key
  /// is passed on.
  static bool closeShown(BuildContext context) {
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (messenger == null) return false;
    final snack = _snacks.containsKey(messenger);
    final strip = _strips.containsKey(messenger);
    if (snack) messenger.hideCurrentSnackBar();
    if (strip) messenger.hideCurrentMaterialBanner();
    return snack || strip;
  }

  /// Shows [message] in the colours of [tone]. [replace] hides the current
  /// snack bar (a result supersedes «Документ записано»). [selectable] lets the
  /// user copy the text (an address to open manually).
  void show(
    String message, {
    StatusTone tone = StatusTone.info,
    SnackAction? action,
    bool replace = false,
    bool selectable = false,
  }) {
    final (background, foreground) = switch (tone) {
      StatusTone.error => (_scheme.error, _scheme.onError),
      StatusTone.success || StatusTone.warning => (
        _scheme.toneContainer(tone),
        _scheme.onToneContainer(tone),
      ),
      // The theme's default snack bar: an ordinary message.
      StatusTone.info ||
      StatusTone.neutral ||
      StatusTone.pending => (null, null),
    };
    // `semanticsLabel`: without it a selectable text is a read-only text
    // field in the semantics tree, which the browser shows empty.
    final text = selectable
        ? SelectableText(
            message,
            style: TextStyle(color: foreground),
            semanticsLabel: message,
          )
        : Text(message, style: TextStyle(color: foreground));
    final marked =
        tone == StatusTone.error ||
        tone == StatusTone.success ||
        tone == StatusTone.warning;
    if (tone == StatusTone.error) {
      // The errors the user saw go into a bug report.
      ClientDiagnostics.instance.recordError('snack', message);
    }
    final duration = action != null
        ? DsSnack.withAction
        : tone == StatusTone.error
        ? DsSnack.error
        : DsSnack.plain;
    final icon = marked
        ? Icon(noticeIconOf(tone), size: DsSize.iconMd, color: foreground)
        : null;
    if (_phone) {
      _showOnTop(
        text,
        icon: icon,
        background: background ?? _scheme.inverseSurface,
        foreground: foreground ?? _scheme.onInverseSurface,
        duration: duration,
        action: action,
        replace: replace,
      );
      return;
    }
    if (replace) _messenger.removeCurrentSnackBar();
    final controller = _messenger.showSnackBar(
      SnackBar(
        backgroundColor: background,
        duration: duration,
        // Disappears by itself after [duration], with or without an action.
        persist: false,
        padding: const EdgeInsetsDirectional.only(
          start: DsSpace.xl,
          end: DsSpace.xs,
        ),
        content: Row(
          children: [
            if (icon != null) ...[icon, const SizedBox(width: DsNotice.gap)],
            Expanded(
              child: Padding(
                padding: const EdgeInsets.symmetric(vertical: DsSpace.lg),
                child: text,
              ),
            ),
            if (action != null) ...[
              const SizedBox(width: DsNotice.gap),
              SnackBarAction(
                label: action.label,
                textColor: foreground,
                onPressed: action.onPressed,
              ),
            ],
            IconButton(
              key: Snack.closeKey,
              tooltip: 'Закрити',
              color: foreground ?? _scheme.onInverseSurface,
              icon: const Icon(DsIcons.close, size: DsSize.iconMd),
              onPressed: _messenger.hideCurrentSnackBar,
            ),
          ],
        ),
      ),
    );
    _track(_snacks, _messenger, controller.closed);
  }

  /// The message on a phone: a strip at the top of the window.
  void _showOnTop(
    Widget text, {
    required Widget? icon,
    required Color background,
    required Color foreground,
    required Duration duration,
    required SnackAction? action,
    required bool replace,
  }) {
    // One at a time: a new message replaces the one shown, as the next snack
    // bar does after the current one.
    if (replace) {
      _messenger.removeCurrentMaterialBanner();
    } else {
      _messenger.hideCurrentMaterialBanner();
    }
    final messenger = _messenger;
    final controller = _messenger.showMaterialBanner(
      MaterialBanner(
        backgroundColor: background,
        // Over the page: a banner without an elevation pushes the page down.
        // Its shadow is not drawn.
        elevation: 1,
        shadowColor: Colors.transparent,
        margin: const EdgeInsetsDirectional.only(start: _menuPlace),
        // A one-line message is as tall as the bar it covers.
        minActionBarHeight: DsSize.topBar - DsSpace.xs,
        contentTextStyle: TextStyle(color: foreground),
        leading: icon,
        padding: const EdgeInsetsDirectional.only(
          start: DsSpace.xl,
          top: DsSpace.xs,
        ),
        content: Snack(
          duration: duration,
          actionLabel: action?.label,
          onTimeout: messenger.hideCurrentMaterialBanner,
          child: text,
        ),
        actions: [
          if (action != null)
            TextButton(
              key: Snack.actionKey,
              style: TextButton.styleFrom(foregroundColor: foreground),
              onPressed: () {
                messenger.hideCurrentMaterialBanner();
                action.onPressed();
              },
              child: Text(action.label),
            ),
          IconButton(
            key: Snack.closeKey,
            tooltip: 'Закрити',
            color: foreground,
            icon: const Icon(DsIcons.close, size: DsSize.iconMd),
            onPressed: messenger.hideCurrentMaterialBanner,
          ),
        ],
      ),
    );
    _track(_strips, _messenger, controller.closed);
  }
}

/// Esc closes the [SnackHost] message currently shown. It is the last handler
/// of Esc: a dialog, a menu, a field or a page with its «Назад»
/// (`PageBackKeys`) take the key first, and with a dialog or a menu in the
/// focus this widget does nothing either. It sits at the root of the app, under
/// the `ScaffoldMessenger` of `MaterialApp` (`OblikApp`).
///
/// The default shortcuts of `WidgetsApp` (Esc → [DismissIntent]) are above this
/// widget, so a key that reaches it has not been processed by them yet. An
/// enabled [DismissIntent] under the focus (a dialog's, an open menu with the
/// focus on its button, a list over a field) owns that Esc, and the key passes
/// on to it.
class SnackEscape extends StatelessWidget {
  const SnackEscape({super.key, required this.child});

  final Widget child;

  static const _key = SingleActivator(LogicalKeyboardKey.escape);

  KeyEventResult _onKey(BuildContext context, KeyEvent event) {
    if (event is! KeyDownEvent ||
        !_key.accepts(event, HardwareKeyboard.instance)) {
      return KeyEventResult.ignored;
    }
    // A dialog or a menu in the focus: its Esc (the shortcuts of the app,
    // above this widget), not the message's.
    final focused = FocusManager.instance.primaryFocus?.context;
    final route = focused == null ? null : ModalRoute.of(focused);
    if (route is PopupRoute<Object?>) return KeyEventResult.ignored;
    if (focused != null && escapeTakenUnder(focused)) {
      return KeyEventResult.ignored;
    }
    return SnackHost.closeShown(context)
        ? KeyEventResult.handled
        : KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    onKeyEvent: (_, event) => _onKey(context, event),
    child: child,
  );
}

/// A snack message on a phone, in the strip at the top of the window
/// ([SnackHost]): it is announced to screen readers as it appears and
/// disappears after [duration], the same time as a snack bar of the same kind.
class Snack extends StatefulWidget {
  const Snack({
    super.key,
    required this.duration,
    required this.onTimeout,
    required this.child,
    this.actionLabel,
  });

  /// The action of the message («Відкрити»).
  static const actionKey = Key('snack-action');

  /// «×»: closes the message immediately.
  static const closeKey = Key('snack-close');

  final Duration duration;
  final VoidCallback onTimeout;

  /// The label of the message's action, if any.
  final String? actionLabel;
  final Widget child;

  @override
  State<Snack> createState() => _SnackState();
}

class _SnackState extends State<Snack> {
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _timer = Timer(widget.duration, () {
      if (mounted) widget.onTimeout();
    });
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      Semantics(container: true, liveRegion: true, child: widget.child);
}

/// Shows a snack bar in [context] («Стани, банери, статуси»): [StatusTone.info]
/// for an ordinary outcome, [StatusTone.success] for success,
/// [StatusTone.warning] for success with a remark, [StatusTone.error] for
/// failure. Does nothing without a `ScaffoldMessenger`.
void showSnack(
  BuildContext context,
  String message, {
  StatusTone tone = StatusTone.info,
  SnackAction? action,
  bool replace = false,
}) =>
    SnackHost.of(context)
        ?.show(message, tone: tone, action: action, replace: replace);
