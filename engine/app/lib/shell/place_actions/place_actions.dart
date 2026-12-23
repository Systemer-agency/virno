// Module actions at a place in a form, as the form draws and runs them («Дії
// біля місця»): each is an action of the form's `ActionHost` (with its key,
// busy state, failure snack bar and «⋮» entry on a phone), and [PlaceActions]
// draws their buttons at the place. Everything a module provides is guarded, so
// its failure never breaks the form.
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import '../../core/ui/actions/action_host/action_host.dart';
import '../../core/ui/actions/action_target/action_target.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import '../app_shell/shell_slots.dart' show ShellMark;
import 'place_slots.dart';

export 'place_slots.dart';

/// One of the two places: its slot, its name in widget keys (`place-<name>-…`)
/// and its keyboard shortcut.
final class Place<C extends Object> {
  const Place._(this.slot, this.name, this.key);

  final Slot<PlaceAction<C>> slot;
  final String name;
  final SingleActivator key;

  /// Beside the rejection of a form action ([refusalPlace], Ctrl+Shift+F8).
  static const refusal = Place<RefusalPlace>._(
    refusalPlace,
    'refusal',
    PlaceKeys.refusal,
  );

  /// Beside «Провести» ([postPlace], Alt+Enter).
  static const post = Place<PostPlace>._(postPlace, 'post', PlaceKeys.post);

  /// The id of the action [id] of a module as an action of the host and the
  /// key of its button: `place-<name>-<id>`.
  String idOf(String id) => 'place-$name-$id';

  /// The actions that [modules] put at this place, as actions of the form's
  /// host; the first one gets the key of the place. [read] returns what is at
  /// the place according to the form state, or `null` if there is no place now.
  /// It is called as the form is built, for [PlaceAction.shown], and again on
  /// press, so an action gets the place as it is at that moment, after the
  /// field being typed in has committed its value, not as of the last frame.
  /// [context] and [ref] are those of the form; an action receives them, with
  /// the place, when it runs. If a module throws in [PlaceAction.shown], its
  /// action is left out; if it throws in [PlaceAction.run], a snack bar says
  /// «не вдалася». Each failure is reported once ([FlutterError.reportError]).
  List<PlaceButton> actionsOf(
    ActiveModules modules,
    C? Function() read, {
    required BuildContext context,
    required WidgetRef ref,
  }) {
    final data = read();
    if (data == null) return const [];
    final out = <PlaceButton>[];
    for (final a in modules.of(slot)) {
      if (!_shown(a, data)) continue;
      final first = out.isEmpty;
      out.add(
        PlaceButton._(
          AppAction(
            id: idOf(a.id),
            label: a.label,
            icon: a.icon,
            shortcut: first ? key : null,
            run: () => _run(a, context, ref, read),
          ),
          a.mark,
        ),
      );
    }
    return out;
  }

  bool _shown(PlaceAction<C> a, C data) {
    final shown = a.shown;
    if (shown == null) return true;
    try {
      return shown(data);
    } on Object catch (e, stack) {
      _report(a, 'shown', e, stack);
      return false;
    }
  }

  Future<String?> _run(
    PlaceAction<C> a,
    BuildContext context,
    WidgetRef ref,
    C? Function() read,
  ) async {
    if (!context.mounted) return null;
    // The place as of the press; if it has disappeared since the last frame, do
    // nothing.
    final data = read();
    if (data == null) return null;
    try {
      await a.run(PlaceActionContext(context: context, ref: ref, place: data));
    } on Object catch (e, stack) {
      _report(a, 'run', e, stack, always: true);
      throw UserError(
        'Дія «${a.label}» не вдалася. Подробиці потраплять у повідомлення '
        'про проблему',
      );
    }
    return null;
  }

  void _report(
    PlaceAction<C> a,
    String part,
    Object e,
    StackTrace stack, {
    bool always = false,
  }) {
    // A part called while the form is built fails on every build, so report it
    // only once.
    if (!always && !(_reported[a] ??= <String>{}).add(part)) return;
    FlutterError.reportError(
      FlutterErrorDetails(
        exception: e,
        stack: stack,
        library: 'place actions',
        context: ErrorDescription(
          'in $part of the action «${a.id}» a module put at ${slot.name}',
        ),
      ),
    );
  }

  static final _reported = Expando<Set<String>>('reported place actions');
}

/// An action of a module at a place: the action of the form's host and the
/// face of its button.
final class PlaceButton {
  const PlaceButton._(this.action, this.mark);

  final AppAction action;
  final ShellMark? mark;

  String get id => action.id;
}

/// How [PlaceActions] draws its buttons.
enum PlaceLook {
  /// Text buttons with an icon and the key in the label: used in the error
  /// banner, beside «Наступна помилка».
  text,

  /// Icon buttons with the label and key in the tooltip: used beside «Провести»
  /// on the title bar, where a text label would take up the line.
  icon,
}

/// The buttons for [actions] at their place: the visible targets of these
/// actions in the nearest `ActionHost` (`ActionTarget`, so «⋮» does not repeat
/// them). A press runs the action through the host, with its busy state and
/// snack bar. Each button has the key `place-<place>-<id>` and the semantics
/// `action:place-<place>-<id>`. With no actions, it draws nothing and takes no
/// space.
class PlaceActions extends StatelessWidget {
  const PlaceActions({
    super.key,
    required this.actions,
    this.look = PlaceLook.text,
  });

  final List<PlaceButton> actions;
  final PlaceLook look;

  @override
  Widget build(BuildContext context) {
    if (actions.isEmpty) return const SizedBox.shrink();
    final host = ActionHost.of(context);
    return ActionTarget(
      ids: {for (final a in actions) a.id},
      child: Wrap(
        spacing: DsSpace.xs,
        runSpacing: DsSpace.xs,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [for (final a in actions) _button(context, host, a)],
      ),
    );
  }

  Widget _button(BuildContext context, ActionHostState host, PlaceButton b) {
    final a = b.action;
    final key = Key(a.id);
    final label = AppCommands.withKey(context, a.label, a.shortcut);
    final onPressed = host.busy ? null : () => unawaited(host.run(a.id));
    final icon = a.icon ?? Icons.extension_outlined;
    return switch (look) {
      PlaceLook.icon => ToolbarIconButton(
        key: key,
        icon: icon,
        tooltip: label,
        onPressed: onPressed,
        face: _face(context, b, ShellMark.buttonSize),
      ),
      PlaceLook.text => keyedAction(
        TextButton.icon(
          key: key,
          onPressed: onPressed,
          icon: _face(context, b, DsSize.iconMd) ?? Icon(icon),
          label: Text(label),
        ),
      ),
    };
  }

  /// The module's face for the button, [size] px square; `null` if there is
  /// none or it failed (then the plain icon is used and the failure is
  /// reported).
  static Widget? _face(BuildContext context, PlaceButton b, double size) {
    final mark = b.mark;
    if (mark == null) return null;
    try {
      return SizedBox.square(dimension: size, child: mark.build(context, size));
    } on Object catch (e, stack) {
      if ((_failedFaces[mark] ??= false) == false) {
        _failedFaces[mark] = true;
        FlutterError.reportError(
          FlutterErrorDetails(
            exception: e,
            stack: stack,
            library: 'place actions',
            context: ErrorDescription('in the face of «${b.id}»'),
          ),
        );
      }
      return null;
    }
  }

  static final _failedFaces = Expando<bool>('failed faces of place actions');
}
