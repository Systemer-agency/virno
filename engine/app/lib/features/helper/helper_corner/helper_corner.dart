import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/input_mode/finger_long_press/finger_long_press.dart';
import '../../../core/ui/input_mode/menu_click/menu_click.dart';
import '../../../shell/app_shell/shell_dock_area/shell_dock_area.dart';
import '../../../shell/screen_context.dart';
import '../../../shell/target_place.dart';
import '../../sections/section_targets.dart';
import '../../support_desk/desk_panel.dart';
import '../helper_avatar/helper_avatar.dart';
import '../helper_chat.dart';
import '../helper_functions.dart';
import '../helper_habits.dart';
import '../helper_hints.dart';
import '../helper_screen.dart';
import 'page_below.dart';

/// The helper at the right edge of the page. It looks out from behind the edge,
/// so that it covers no sums; under the mouse, when it works on an answer and
/// when it has something to say, it comes out whole. A press opens the panel of
/// the helper ([dock]); it can be dragged up and down, and its menu hides it.
///
/// A button of the page under it stays the page's: the character steps aside,
/// up or down, and comes back when the button is gone.
///
/// It speaks first when the person has paused ([HelperHints]): one thing at a
/// time, not oftener than [rest], and never over a dialog.
class HelperCorner extends ConsumerStatefulWidget {
  const HelperCorner({super.key, required this.dock});

  /// The id of the dock with the panel of the helper.
  final String dock;

  /// The person has pressed nothing for so long: it is not in the way now.
  static const pause = Duration(seconds: 20);

  /// Between two things it says first.
  static const rest = Duration(minutes: 30);

  /// What it says stays for so long, and longer while the person is away or
  /// reads it.
  static const stay = Duration(seconds: 30);

  /// How much of it is seen while it looks out from behind the edge.
  static const seen = 30.0;

  /// Its size while it speaks: the hand is seen.
  static const speaking = 84.0;

  /// The widest bubble.
  static const bubble = 320.0;

  @override
  ConsumerState<HelperCorner> createState() => _HelperCornerState();
}

class _HelperCornerState extends ConsumerState<HelperCorner> {
  HelperHint? _hint;
  bool _hovered = false;

  /// The place while it is dragged.
  double? _dragged;

  /// Its middle beside the buttons of the page that lie at [_home], the middle
  /// the person has given it.
  double? _aside;
  double? _home;

  /// The buttons that the last frame had under it.
  List<Rect> _under = const [];

  final _page = GlobalKey();

  /// The person has pressed something since the last [_pause]. True at first:
  /// they have just come.
  bool _stirred = true;

  /// It is the first pause after a spell of work, if nothing is pressed.
  bool _worked = false;

  /// The same since [_hint] was shown.
  bool _present = false;

  /// The bubble is under the mouse or has the focus.
  bool _read = false;
  bool _focused = false;

  late Timer _pause;
  Timer? _leave;

  /// While it is active the helper says nothing first ([_said]) or does not
  /// count the tasks again ([_counted]).
  Timer? _said;
  Timer? _counted;

  @override
  void initState() {
    super.initState();
    GestureBinding.instance.pointerRouter.addGlobalRoute(_pointer);
    HardwareKeyboard.instance.addHandler(_key);
    _pause = Timer.periodic(HelperCorner.pause, (_) => _paused());
    WidgetsBinding.instance.addPostFrameCallback(_look);
  }

  @override
  void dispose() {
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_pointer);
    HardwareKeyboard.instance.removeHandler(_key);
    _pause.cancel();
    _leave?.cancel();
    _said?.cancel();
    _counted?.cancel();
    super.dispose();
  }

  void _pointer(PointerEvent event) {
    _stirred = true;
    _present = true;
  }

  bool _key(KeyEvent event) {
    _stirred = true;
    _present = true;
    return false;
  }

  /// The person has stopped to think, or went away; only the first is a moment
  /// to speak, so it comes once after each spell of work.
  void _paused() {
    if (_stirred) {
      _stirred = false;
      _worked = true;
      return;
    }
    if (!_worked) return;
    _worked = false;
    unawaited(_speak());
  }

  static const _margin = DsSpace.md;

  /// The way the middle of the character has in a page of this [height].
  static double _room(double height) =>
      height - HelperCorner.speaking - _margin * 2;

  static double _middle(double height, double place) =>
      _margin + HelperCorner.speaking / 2 + _room(height) * place;

  static double _place(double height, double middle) =>
      ((middle - _margin - HelperCorner.speaking / 2) / _room(height)).clamp(
        0.0,
        1.0,
      );

  /// It is whole on the page: under the mouse, at work or speaking.
  bool get _out =>
      _hint != null ||
      _hovered ||
      _dragged != null ||
      ref.read(helperChatProvider).thinking;

  /// After every frame, as the page changes without the character: whether it
  /// lies on a button. It moves only when the page stands still, so it does not
  /// jump while the page is scrolled.
  void _look(Duration _) {
    if (!mounted) return;
    WidgetsBinding.instance.addPostFrameCallback(_look);
    final page = _page.currentContext?.findRenderObject();
    if (page is! RenderPageBelow || _out) return;
    final height = page.size.height;
    if (_room(height) <= 0) return;
    final home = _middle(height, ref.read(helperHabitsProvider).place);
    final aside = _home == home ? _aside : null;
    final atHome = _buttons(page, home);
    final beside = aside == null ? const <Rect>[] : _buttons(page, aside);
    final under = [...atHome, ...beside];
    if (!listEquals(under, _under)) {
      _under = under;
      WidgetsBinding.instance.scheduleFrame();
      return;
    }
    final double? next;
    if (atHome.isEmpty) {
      next = null;
    } else if (aside != null && beside.isEmpty) {
      next = aside;
    } else {
      next = _free(page, home);
    }
    if (next == aside) return;
    setState(() {
      _home = home;
      _aside = next;
    });
  }

  /// The buttons of the page that the character would hide with its middle at
  /// [middle]. One wide enough to be seen and pressed beside it does not count.
  static List<Rect> _buttons(RenderPageBelow page, double middle) {
    const half = HelperAvatar.small / 2 - 1;
    const looks = 4;
    final edge = page.size.width - HelperCorner.seen;
    final found = <Rect>{};
    for (var i = 0; i < looks; i++) {
      final button = page.controlAt(
        Offset(
          page.size.width - HelperCorner.seen * 3 / 4,
          middle - half + 2 * half * i / (looks - 1),
        ),
      );
      if (button == null) continue;
      if ((button.right - edge) * 4 > button.width) found.add(button);
    }
    return found.toList();
  }

  /// The nearest middle to [home] with no button under the character; `null` if
  /// the whole edge has them.
  static double? _free(RenderPageBelow page, double home) {
    const steps = 12;
    final height = page.size.height;
    double? towards({required bool up}) {
      var middle = home;
      for (var i = 0; i < steps; i++) {
        final under = _buttons(page, middle);
        if (under.isEmpty) return middle;
        const away = HelperAvatar.small / 2 + DsSpace.xs;
        middle = up
            ? under.map((b) => b.top).reduce(math.min) - away
            : under.map((b) => b.bottom).reduce(math.max) + away;
        if (middle < _middle(height, 0) || middle > _middle(height, 1)) break;
      }
      return null;
    }

    final up = towards(up: true);
    final down = towards(up: false);
    if (up == null || down == null) return up ?? down;
    return home - up <= down - home ? up : down;
  }

  /// It is not the moment to speak, or the person asked for silence.
  bool get _silenced {
    final habits = ref.read(helperHabitsProvider);
    return _hint != null ||
        habits.hidden ||
        habits.silent ||
        (_said?.isActive ?? false) ||
        ref.read(helperOpenProvider) ||
        ref.read(helperChatProvider).thinking ||
        // The support desk covers the character, and the typing in its frame is
        // not heard here: it looks like a pause.
        ref.read(deskPanelProvider).shown ||
        DialogHost.openCount.value > 0 ||
        ShellDockArea.isOverPage(context);
  }

  Future<void> _speak() async {
    if (_silenced) return;
    final hints = ref.read(helperHintsProvider);
    HelperHint? hint = hints.tip();
    if (hint == null) {
      if (_counted?.isActive ?? false) return;
      _counted = Timer(HelperCorner.rest, () {});
      hint = await hints.task();
      if (hint == null || !mounted || _stirred || _silenced) return;
    }
    hints.said(hint);
    _said = Timer(HelperCorner.rest, () {});
    _say(hint);
  }

  void _say(HelperHint hint) {
    setState(() => _hint = hint);
    _present = false;
    _stayOn();
  }

  void _stayOn() {
    _leave?.cancel();
    // An answer waits until it is read.
    if (_hint == null || _hint is NewsHint) return;
    _leave = Timer(HelperCorner.stay, () {
      if (!_present || _read || _focused) {
        _present = false;
        _stayOn();
      } else {
        _close();
      }
    });
  }

  void _close() {
    _leave?.cancel();
    if (!mounted || _hint == null) return;
    setState(() {
      _hint = null;
      _read = false;
      _focused = false;
    });
  }

  void _open() {
    _close();
    ShellDockArea.open(context, widget.dock);
  }

  Future<void> _act(HelperHint hint) async {
    switch (hint) {
      case NewsHint():
        _open();
      case TipHint(:final function):
        _open();
        if (function != null) runHelperFunction(ref, function);
      case TaskHint(:final task):
        _close();
        final target = task.signal.target;
        if (target == null) return;
        switch (placeOfTarget(ref, target)) {
          case TargetRoute(:final location):
            await pushPage<void>(context, location);
          case TargetNowhere(:final reason):
            showErrorSnack(context, UserError(reason));
        }
    }
  }

  void _menu(Offset position) {
    final habits = ref.read(helperHabitsProvider);
    final change = ref.read(helperHabitsProvider.notifier);
    unawaited(
      showEntryMenu(
        context,
        position: position,
        entries: [
          ActionMenuEntry(
            id: 'helper_corner_open',
            label: 'Відкрити помічника',
            icon: DsIcons.question,
            onPressed: _open,
          ),
          ActionMenuEntry(
            id: 'helper_corner_silent',
            label: habits.silent
                ? 'Підказувати першим'
                : 'Не підказувати першим',
            icon: habits.silent ? DsIcons.idea : DsIcons.pause,
            onPressed: () {
              if (_hint is! NewsHint) _close();
              change.silence(silent: !habits.silent);
            },
          ),
          ActionMenuEntry(
            id: 'helper_corner_hide',
            label: 'Сховати з краю сторінки',
            icon: DsIcons.hide,
            hint: 'Помічник лишиться на верхній панелі',
            onPressed: () {
              _close();
              change.hide(hidden: true);
              showSnack(
                context,
                'Помічника сховано. Він лишився на верхній панелі',
                action: SnackAction(
                  'Повернути',
                  () => change.hide(hidden: false),
                ),
              );
            },
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    // An answer is said at once: the person waits for it.
    ref.listen(helperNewsProvider, (_, news) {
      if (news != null) {
        _say(NewsHint(news));
      } else if (_hint is NewsHint) {
        _close();
      }
    });
    ref.listen(helperOpenProvider, (_, open) {
      if (open) _close();
    });
    final habits = ref.watch(helperHabitsProvider);
    final gone =
        habits.hidden ||
        ref.watch(helperOpenProvider) ||
        ShellDockArea.isOverPage(context);
    if (gone) return const SizedBox.shrink();
    final thinks = ref.watch(helperChatProvider.select((c) => c.thinking));
    final reader = ref.watch(screenContextProvider);
    return ListenableBuilder(
      listenable: reader.changes,
      builder: (context, _) => LayoutBuilder(
        builder: (context, box) => PageBelow(
          key: _page,
          child: _draw(
            context,
            box.biggest,
            place: _dragged ?? habits.place,
            thinks: thinks,
            refused: freshError(reader.read()) != null,
          ),
        ),
      ),
    );
  }

  Widget _draw(
    BuildContext context,
    Size page, {
    required double place,
    required bool thinks,
    required bool refused,
  }) {
    final hint = _hint;
    final out = hint != null || thinks || _hovered || _dragged != null;
    final size = hint != null ? HelperCorner.speaking : HelperAvatar.small;
    const margin = _margin;
    // The middle of the character keeps its place when it grows.
    if (_room(page.height) <= 0) return const SizedBox.shrink();
    final home = _middle(page.height, place);
    final middle = _home == home ? _aside ?? home : home;
    final motion = DsMotion.of(
      context,
      _dragged == null ? DsDuration.expand : Duration.zero,
    );
    final low = middle > page.height / 2;
    return Stack(
      children: [
        // Between the character and the left edge of the page.
        Positioned(
          right: HelperCorner.speaking + margin * 2,
          left: margin,
          top: low ? null : middle - HelperCorner.speaking / 2,
          bottom: low ? page.height - middle - HelperCorner.speaking / 2 : null,
          child: Align(
            alignment: low ? Alignment.bottomRight : Alignment.topRight,
            heightFactor: 1,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: HelperCorner.bubble,
                maxHeight: low ? middle : page.height - middle,
              ),
              child: DsAppear(
                child: hint == null
                    ? null
                    : _Bubble(
                        key: ValueKey(hint.key),
                        hint: hint,
                        onRead: (read) => _read = read,
                        onFocus: (focused) => _focused = focused,
                        onAct: () => unawaited(_act(hint)),
                        onClose: _close,
                        onMute: hint is TaskHint
                            ? () {
                                ref
                                    .read(helperHabitsProvider.notifier)
                                    .mute(hint.key);
                                _close();
                              }
                            : null,
                      ),
              ),
            ),
          ),
        ),
        AnimatedPositioned(
          duration: motion,
          curve: DsMotion.standard,
          // Up to the edge of the page when it is out: the mouse that brought it
          // out stays on it.
          right: out ? 0 : HelperCorner.seen - HelperAvatar.small,
          top: middle - size / 2,
          width: out ? size + margin : size,
          height: size,
          child: _character(
            context,
            page: page.height,
            middle: middle,
            size: size,
            mood: _mood(thinks: thinks, refused: refused),
            rests: !out,
          ),
        ),
      ],
    );
  }

  AvatarMood _mood({required bool thinks, required bool refused}) {
    if (thinks) return AvatarMood.thinking;
    return switch (_hint) {
      NewsHint(entry: ChatFailure()) => AvatarMood.concerned,
      NewsHint() => AvatarMood.pleased,
      TipHint() => AvatarMood.calm,
      TaskHint() => AvatarMood.listening,
      null => refused ? AvatarMood.concerned : AvatarMood.calm,
    };
  }

  /// Not a stop of Tab and without an address of its own: the button of the top
  /// bar and its keys do the same.
  Widget _character(
    BuildContext context, {
    required double page,
    required double middle,
    required double size,
    required AvatarMood mood,
    required bool rests,
  }) => Semantics(
    button: true,
    label: 'Помічник',
    onTap: _open,
    excludeSemantics: true,
    child: MenuClick(
      onMenu: _menu,
      child: FingerLongPress(
        onLongPressStart: (d) => _menu(d.globalPosition),
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          onEnter: (_) => setState(() => _hovered = true),
          onExit: (_) => setState(() => _hovered = false),
          child: GestureDetector(
            key: const Key('helper-corner'),
            behavior: HitTestBehavior.opaque,
            excludeFromSemantics: true,
            dragStartBehavior: DragStartBehavior.down,
            onTap: _open,
            onVerticalDragUpdate: (d) => setState(() {
              // From where it is seen, also when that is beside a button.
              final at = _dragged ?? _place(page, middle);
              _dragged = (at + d.delta.dy / _room(page)).clamp(0.0, 1.0);
            }),
            onVerticalDragEnd: (_) => _drop(),
            onVerticalDragCancel: _drop,
            child: TweenAnimationBuilder(
              tween: Tween<double>(end: size),
              duration: DsMotion.of(context, DsDuration.avatarMood),
              curve: DsMotion.standard,
              builder: (context, size, _) => OverflowBox(
                alignment: Alignment.centerLeft,
                minWidth: 0,
                minHeight: 0,
                maxWidth: HelperCorner.speaking,
                maxHeight: HelperCorner.speaking,
                child: HelperAvatar(
                  size: size,
                  mood: mood,
                  rests: rests,
                  greets: _hint is TipHint || _hint is TaskHint,
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );

  void _drop() {
    final place = _dragged;
    if (place == null) return;
    setState(() => _dragged = null);
    ref.read(helperHabitsProvider.notifier).move(place);
  }
}

/// What the helper says, beside it. Esc puts it away.
class _Bubble extends StatelessWidget {
  const _Bubble({
    super.key,
    required this.hint,
    required this.onRead,
    required this.onFocus,
    required this.onAct,
    required this.onClose,
    this.onMute,
  });

  final HelperHint hint;
  final ValueChanged<bool> onRead;
  final ValueChanged<bool> onFocus;
  final VoidCallback onAct;
  final VoidCallback onClose;

  /// Never of this again.
  final VoidCallback? onMute;

  /// The lines of the sentence of the server before «…».
  static const _lines = 4;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final detail = hint.detail;
    final mute = onMute;
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClose},
      child: Focus(
        skipTraversal: true,
        canRequestFocus: false,
        onFocusChange: onFocus,
        child: MouseRegion(
          onEnter: (_) => onRead(true),
          onExit: (_) => onRead(false),
          child: Material(
            color: scheme.surfaceContainerLowest,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(
                DsShape.of(context).radiusCard,
              ),
              side: BorderSide(color: scheme.onSurface),
            ),
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(DsSpace.lg),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      hint.text,
                      key: const Key('helper-hint'),
                      style: DsText.strong(context),
                    ),
                  ),
                  if (detail != null) ...[
                    const SizedBox(height: DsSpace.xs),
                    Text(
                      detail,
                      key: const Key('helper-hint-detail'),
                      maxLines: _lines,
                      overflow: TextOverflow.ellipsis,
                      style: DsText.muted(context),
                    ),
                  ],
                  const SizedBox(height: DsSpace.lg),
                  Wrap(
                    spacing: DsSpace.md,
                    runSpacing: DsSpace.md,
                    children: [
                      keyedAction(
                        FilledButton(
                          key: const Key('helper-hint-act'),
                          onPressed: onAct,
                          child: Text(hint.action),
                        ),
                      ),
                      keyedAction(
                        TextButton(
                          key: const Key('helper-hint-later'),
                          onPressed: onClose,
                          child: Text(
                            hint is TaskHint ? 'Нагадати завтра' : 'Не зараз',
                          ),
                        ),
                      ),
                      if (mute != null)
                        keyedAction(
                          TextButton(
                            key: const Key('helper-hint-mute'),
                            onPressed: mute,
                            child: const Text('Не нагадувати про це'),
                          ),
                        ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
