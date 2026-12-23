/// What the user does in the interface, as it happens: the general hook for UI
/// events. It reports a command being run (by a button, a key, a menu or the
/// shell) and how, a form rejecting input before a request, an error the client
/// met or showed, and the address the page was opened with. The program stores
/// none of them, sends nothing and does not follow them; a module of an edition
/// may ([UiEvents.events]).
///
/// An event carries codes the program already has: the id of an action, the
/// last key combination («Ctrl+Enter», never a typed character), the method a
/// form rejected and its errors, the type of an exception and its stack. What
/// to keep of them is up to the follower.
library;

import 'dart:async';

import '../rpc/user_input.dart';
import '../validation/validation_errors.dart';

/// One event of the interface.
sealed class UiEvent {
  const UiEvent();
}

/// A command ran. [action] is its id (`post`, `menu:<item>`, `shell:help`);
/// [via] is the user's last press, if it came within [UiEvents.pressedWithin]
/// (`null` for a timer or the program itself); [key] is its key combination,
/// for a key.
final class UiCommand extends UiEvent {
  const UiCommand(this.action, {this.via, this.key});

  final String action;
  final InputVia? via;
  final String? key;
}

/// A form refused [method] before a request with [errors].
final class UiRefusal extends UiEvent {
  const UiRefusal(this.method, this.errors);

  final String method;
  final List<ValidationError> errors;
}

/// An error the client met or showed. [kind] is `flutter`, `async` (with the
/// exception's [type] and [stack]), `snack` or `banner`; the event does not
/// include the message.
final class UiError extends UiEvent {
  const UiError(this.kind, {this.type, this.stack});

  final String kind;
  final String? type;
  final String? stack;
}

/// This app's UI events ([instance]); tests create their own.
class UiEvents {
  UiEvents({UserInputClock? clock}) : _clock = clock ?? UserInputClock.instance;

  static final instance = UiEvents();

  /// A command counts as made by the last press within this time.
  static const pressedWithin = Duration(seconds: 2);

  final UserInputClock _clock;

  // synchronous: a follower sees the event before the command runs on
  final _events = StreamController<UiEvent>.broadcast(sync: true);

  /// The events as they happen.
  Stream<UiEvent> get events => _events.stream;

  /// The address this page was opened with ([noteLanding]); `null` if not
  /// recorded.
  Uri? get landing => _landing;
  Uri? _landing;

  /// Stores the address the page was opened with. It is read at app start,
  /// before login removes its parameters from the address. Only the first one
  /// is kept.
  void noteLanding(Uri uri) => _landing ??= uri;

  /// Reports that a command ran ([UiCommand]); does nothing if nobody is
  /// listening.
  void command(String action) {
    if (!_events.hasListener) return;
    final via = _clock.viaWithin(pressedWithin);
    _events.add(
      UiCommand(
        action,
        via: via,
        key: via == InputVia.key ? _clock.lastCombo : null,
      ),
    );
  }

  /// A form refused [method] ([UiRefusal]).
  void refusal(String method, List<ValidationError> errors) {
    if (_events.hasListener) _events.add(UiRefusal(method, errors));
  }

  /// An error ([UiError]).
  void error(String kind, {String? type, String? stack}) {
    if (_events.hasListener) {
      _events.add(UiError(kind, type: type, stack: stack));
    }
  }
}
