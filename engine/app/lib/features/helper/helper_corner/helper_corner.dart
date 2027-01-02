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
import '../../../core/ui/page_frame/compact_window.dart';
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

/// The button of the helper in the corner of the page: its face and its name; on
/// a phone and in a low window the face alone. A press opens the window of the
/// helper ([dock]); it can be dragged up and down, and its menu hides it. A phone
/// held sideways has no room for it ([fitsIn]): the button is on the bar at the
/// top there.
///
/// A button or the total ([KeepClear]) of the page under it stays the page's: it
/// steps aside, up or down, and comes back when the button is gone.
///
/// It speaks first when the person has paused ([HelperHints]), in a card over
/// the button: one thing at a time, not oftener than [rest], a few times a day,
/// and never over a dialog.
class HelperCorner extends ConsumerStatefulWidget {
  const HelperCorner({super.key, required this.dock});

  /// The id of the dock with the panel of the helper.
  final String dock;

  /// The person has pressed nothing for so long: it is not in the way now.
  static const pause = Duration(seconds: 20);

  /// Between two things it says first.
  static const rest = Duration(minutes: 5);

  /// What it says stays for so long, and longer while the person is away or
  /// reads it.
  static const stay = Duration(seconds: 30);

  /// Its height; on a phone also its width.
  static const height = 64.0;

  /// Its height and its width in a low window ([DsBreakpoint.isLowWindow]), where
  /// the page under it has no room to spare.
  static const lowHeight = 48.0;

  /// The face on it, and the face in the bubble.
  static const face = 50.0;
  static const lowFace = 38.0;

  static double heightIn(Size window) =>
      DsBreakpoint.isLowWindow(window) ? lowHeight : height;

  /// Whether a page of this [window] has room for it.
  static bool fitsIn(Size window) => !DsBreakpoint.isPhoneAside(window);

  /// The widest bubble.
  static const bubble = 320.0;

  @override
  ConsumerState<HelperCorner> createState() => _HelperCornerState();
}

class _HelperCornerState extends ConsumerState<HelperCorner> {
  HelperHint? _hint;
  bool _hovered = false;
  bool _pressed = false;

  /// The keyboard is on it.
  bool _focusSeen = false;

  /// The place while it is dragged.
  double? _dragged;

  /// Its middle beside the buttons of the page that lie at [_home], the middle
  /// the person has given it.
  double? _aside;
  double? _home;

  /// The buttons that the last frame had under it.
  List<Rect> _under = const [];

  final _page = GlobalKey();
  final _button = GlobalKey();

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

  static const _margin = DsSpace.xxl;

  double get _height => HelperCorner.heightIn(MediaQuery.sizeOf(context));

  /// The way the middle of the button has in a page of this [height].
  double _room(double height) => height - _height - _margin * 2;

  double _middle(double height, double place) =>
      _margin + _height / 2 + _room(height) * place;

  double _place(double height, double middle) =>
      ((middle - _margin - _height / 2) / _room(height)).clamp(0.0, 1.0);

  /// It stays where it is: the person has it under the hand or reads over it.
  bool get _held => _hint != null || _hovered || _dragged != null;

  /// After every frame, as the page changes without the character: whether it
  /// lies on a button. It moves only when the page stands still, so it does not
  /// jump while the page is scrolled.
  void _look(Duration _) {
    if (!mounted) return;
    WidgetsBinding.instance.addPostFrameCallback(_look);
    final page = _page.currentContext?.findRenderObject();
    final button = _button.currentContext?.size;
    if (page is! RenderPageBelow || button == null || _held) return;
    final height = page.size.height;
    if (_room(height) <= 0) return;
    final home = _middle(height, ref.read(helperHabitsProvider).place);
    final aside = _home == home ? _aside : null;
    final atHome = _buttons(page, button, home);
    final beside = aside == null
        ? const <Rect>[]
        : _buttons(page, button, aside);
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
      next = _free(page, button, home);
    }
    if (next == aside) return;
    setState(() {
      _home = home;
      _aside = next;
    });
  }

  /// Whether the button stands at the start of the page: on a phone, where the
  /// sums of the lists are at its end.
  bool get _atStart => CompactWindow.of(context);

  /// The controls of the page that a [button] of the helper would hide with its
  /// middle at [middle]. One wide enough to be seen and pressed beside it does
  /// not count.
  List<Rect> _buttons(RenderPageBelow page, Size button, double middle) {
    const looks = 4;
    final own = Rect.fromCenter(
      center: Offset(
        _atStart
            ? _margin + button.width / 2
            : page.size.width - _margin - button.width / 2,
        middle,
      ),
      width: button.width,
      height: button.height,
    ).deflate(1);
    final found = <Rect>{};
    for (var x = 0; x < looks; x++) {
      for (var y = 0; y < looks; y++) {
        final control = page.controlAt(
          own.topLeft +
              Offset(own.width * x / (looks - 1), own.height * y / (looks - 1)),
        );
        if (control == null) continue;
        final (:place, :whole) = control;
        if (whole || own.intersect(place).width * 4 > place.width) {
          found.add(place);
        }
      }
    }
    return found.toList();
  }

  /// The nearest middle to [home] with no button under it; `null` if
  /// the whole edge has them.
  double? _free(RenderPageBelow page, Size button, double home) {
    const steps = 12;
    final height = page.size.height;
    double? towards({required bool up}) {
      var middle = home;
      for (var i = 0; i < steps; i++) {
        final under = _buttons(page, button, middle);
        if (under.isEmpty) return middle;
        final away = button.height / 2 + DsSpace.xs;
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
    return _hint != null ||
        ref.read(helperHabitsProvider).hidden ||
        !ref.read(helperHintsProvider).maySpeak ||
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

  /// The person put the hint away.
  void _later(HelperHint hint) {
    ref.read(helperHintsProvider).later(hint);
    _close();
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
        ref.read(helperHabitsProvider.notifier).useful(hint.key);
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
          for (final level in HelperLevel.values)
            ActionMenuEntry(
              id: 'helper_corner_${level.name}',
              label: level.label,
              icon: habits.level == level ? DsIcons.tick : null,
              dividerBefore: level == HelperLevel.values.first,
              onPressed: () {
                if (_hint is! NewsHint) _close();
                change.speak(level);
              },
            ),
          ActionMenuEntry(
            id: 'helper_corner_hide',
            label: 'Сховати кнопку',
            icon: DsIcons.hide,
            dividerBefore: true,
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
        !HelperCorner.fitsIn(MediaQuery.sizeOf(context)) ||
        ref.watch(helperOpenProvider) ||
        ShellDockArea.isOverPage(context) ||
        // The keyboard of a phone leaves the page no room to spare.
        MediaQuery.viewInsetsOf(context).bottom > 0;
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
    if (_room(page.height) <= 0) return const SizedBox.shrink();
    final home = _middle(page.height, place);
    final middle = _home == home ? _aside ?? home : home;
    final motion = DsMotion.of(
      context,
      _dragged == null ? DsDuration.expand : Duration.zero,
    );
    final height = _height;
    final half = height / 2;
    final low = middle > page.height / 2;
    return Stack(
      children: [
        // On the side of the button where there is more room.
        Positioned(
          right: _margin,
          left: _margin,
          top: low ? null : middle + half + DsSpace.md,
          bottom: low ? page.height - middle + half + DsSpace.md : null,
          child: Align(
            alignment: Alignment(_atStart ? -1 : 1, low ? 1 : -1),
            heightFactor: 1,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: HelperCorner.bubble,
                maxHeight:
                    (low ? middle : page.height - middle) - half - _margin,
              ),
              child: DsAppear(
                child: hint == null
                    ? null
                    : _Bubble(
                        key: ValueKey(hint.key),
                        hint: hint,
                        above: low,
                        onRead: (read) => _read = read,
                        onFocus: (focused) => _focused = focused,
                        onAct: () => unawaited(_act(hint)),
                        onLater: () => _later(hint),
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
          left: _atStart ? _margin : null,
          right: _atStart ? null : _margin,
          top: middle - half,
          height: height,
          child: _launcher(
            context,
            page: page.height,
            middle: middle,
            mood: _mood(thinks: thinks, refused: refused),
            sign: thinks
                ? AvatarSign.busy
                : hint != null
                ? AvatarSign.news
                : null,
            words: _words(thinks: thinks, refused: refused),
          ),
        ),
      ],
    );
  }

  AvatarMood _mood({required bool thinks, required bool refused}) {
    if (thinks) return AvatarMood.thinking;
    return switch (_hint) {
      NewsHint(entry: ChatFailure(:final offline)) =>
        offline ? AvatarMood.away : AvatarMood.concerned,
      NewsHint() => AvatarMood.pleased,
      TipHint() || TaskHint() => AvatarMood.idea,
      null => refused ? AvatarMood.concerned : AvatarMood.calm,
    };
  }

  /// The line under the name: what it is doing or has to say.
  String _words({required bool thinks, required bool refused}) {
    if (thinks) return 'Думаю';
    return switch (_hint) {
      NewsHint(entry: ChatFailure()) => 'Немає відповіді',
      NewsHint() => 'Є відповідь',
      TipHint() || TaskHint() => 'Є підказка',
      null => refused ? 'Пояснити помилку?' : 'Є запитання?',
    };
  }

  /// How far it rises under the mouse, and how large it is under a press.
  static const _lift = 2.0;
  static const _small = 0.95;

  /// The button of the window: the mouse, a tap, Tab with Enter and a screen
  /// reader open it.
  Widget _launcher(
    BuildContext context, {
    required double page,
    required double middle,
    required AvatarMood mood,
    required AvatarSign? sign,
    required String words,
  }) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    final motion = DsMotion.of(context, DsDuration.collapse);
    final compact = CompactWindow.of(context) || CompactWindow.lowOf(context);
    final height = _height;
    final side = height == HelperCorner.height
        ? HelperCorner.face
        : HelperCorner.lowFace;
    // The paper of the button around the face.
    final around = (height - side) / 2;
    final face = HelperAvatar(size: side, mood: mood, sign: sign, rests: true);
    return Semantics(
      button: true,
      label: 'Помічник',
      onTap: _open,
      excludeSemantics: true,
      child: MenuClick(
        onMenu: _menu,
        child: FocusableActionDetector(
          onShowFocusHighlight: (seen) => setState(() => _focusSeen = seen),
          actions: {
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) {
                _open();
                return null;
              },
            ),
          },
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
                onTapDown: (_) => setState(() => _pressed = true),
                onTapCancel: () => setState(() => _pressed = false),
                onTap: () {
                  setState(() => _pressed = false);
                  _open();
                },
                onVerticalDragUpdate: (d) => setState(() {
                  // From where it is seen, also when that is beside a button.
                  final at = _dragged ?? _place(page, middle);
                  _dragged = (at + d.delta.dy / _room(page)).clamp(0.0, 1.0);
                }),
                onVerticalDragEnd: (_) => _drop(),
                onVerticalDragCancel: _drop,
                child: AnimatedSlide(
                  duration: motion,
                  curve: DsMotion.standard,
                  offset: Offset(
                    0,
                    _hovered && !_pressed ? -_lift / height : 0,
                  ),
                  child: AnimatedScale(
                    duration: motion,
                    curve: DsMotion.standard,
                    scale: _pressed ? _small : 1,
                    child: DecoratedBox(
                      key: _button,
                      decoration: ShapeDecoration(
                        color: _hovered
                            ? scheme.surfaceContainerLow
                            : scheme.surface,
                        shape: StadiumBorder(
                          side: _focusSeen
                              ? BorderSide(
                                  color: scheme.onSurface,
                                  width: DsLine.focus,
                                )
                              : shape.overlaySide(scheme),
                        ),
                        shadows: shape.overlayShadow(scheme),
                      ),
                      child: Padding(
                        padding: EdgeInsets.all(compact ? around : 0),
                        child: compact
                            ? face
                            : Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Padding(
                                    padding: EdgeInsets.all(around),
                                    child: face,
                                  ),
                                  SizedBox(width: DsSpace.lg - around),
                                  Column(
                                    mainAxisSize: MainAxisSize.min,
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        'Помічник',
                                        style: DsText.strong(context),
                                      ),
                                      Text(
                                        words,
                                        key: const Key('helper-corner-words'),
                                        style: DsText.captionMuted(context),
                                      ),
                                    ],
                                  ),
                                  const SizedBox(width: DsSpace.lg),
                                ],
                              ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  void _drop() {
    final place = _dragged;
    if (place == null) return;
    setState(() => _dragged = null);
    ref.read(helperHabitsProvider.notifier).move(place);
  }
}

/// What the helper says, over its button. Esc puts it away.
class _Bubble extends StatelessWidget {
  const _Bubble({
    super.key,
    required this.hint,
    required this.above,
    required this.onRead,
    required this.onFocus,
    required this.onAct,
    required this.onLater,
    this.onMute,
  });

  final HelperHint hint;

  /// It is over the button, and not under it.
  final bool above;
  final ValueChanged<bool> onRead;
  final ValueChanged<bool> onFocus;
  final VoidCallback onAct;
  final VoidCallback onLater;

  /// Never of this again.
  final VoidCallback? onMute;

  /// The lines of the sentence of the server before «…».
  static const _lines = 4;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    final detail = hint.detail;
    final mute = onMute;
    // The corner by the button is almost straight: the words come from there.
    final round = Radius.circular(shape.radiusDialog);
    const straight = Radius.circular(DsSpace.md);
    final corners = BorderRadius.only(
      topLeft: round,
      topRight: above ? round : straight,
      bottomLeft: round,
      bottomRight: above ? straight : round,
    );
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): onLater},
      child: Focus(
        skipTraversal: true,
        canRequestFocus: false,
        onFocusChange: onFocus,
        child: MouseRegion(
          onEnter: (_) => onRead(true),
          onExit: (_) => onRead(false),
          child: Material(
            color: scheme.surface,
            elevation: shape.overlayElevation,
            shadowColor: shape.overlayShadowColor(scheme),
            shape: RoundedRectangleBorder(
              borderRadius: corners,
              side: shape.overlaySide(scheme),
            ),
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(DsSpace.lg),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const HelperAvatar(
                        size: HelperCorner.face,
                        mood: AvatarMood.idea,
                        still: true,
                      ),
                      const SizedBox(width: DsSpace.md),
                      Expanded(
                        child: Column(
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
                          ],
                        ),
                      ),
                      ToolbarIconButton(
                        key: const Key('helper-hint-close'),
                        icon: DsIcons.close,
                        tooltip: 'Закрити',
                        dense: true,
                        touchTarget: true,
                        onPressed: onLater,
                      ),
                    ],
                  ),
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
                      if (hint is! NewsHint)
                        keyedAction(
                          TextButton(
                            key: const Key('helper-hint-later'),
                            onPressed: onLater,
                            child: const Text('Пізніше'),
                          ),
                        ),
                      if (mute != null)
                        keyedAction(
                          TextButton(
                            key: const Key('helper-hint-mute'),
                            onPressed: mute,
                            child: const Text('Не нагадувати про таке'),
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
