// Actions that a module puts beside a place in a form: beside a save error (on
// a document form and a catalog item card) and beside «Провести» on a document
// form. The client declares the two places and describes what is there as data;
// it knows nothing about the module that acts there. A place with nothing added
// draws nothing and takes no space.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/json.dart';
import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import '../../core/validation/validation_errors.dart';
import '../app_shell/shell_slots.dart' show ShellMark;

/// The kind of object in the form that a place belongs to.
enum PlaceObjectKind {
  /// A document form: [RefusalPlace.type] is its type code.
  document,

  /// A catalog item card: [RefusalPlace.type] is the catalog code.
  catalogItem,
}

/// A field message of a rejection, as the user sees it: the field path in
/// server notation (`header.counterparty`, `goods[2].qty`; `null` for the whole
/// object), the JSON Pointer the server sent, the rule code (`REQUIRED`,
/// `BUSINESS_RULE`) and the text. The field value and the rule arguments are
/// not included.
@immutable
final class RefusalField {
  const RefusalField({
    required this.message,
    this.path,
    this.pointer,
    this.code,
  });

  RefusalField.of(ValidationError e)
    : message = e.message,
      path = e.fieldPath,
      pointer = e.pointer,
      code = e.code;

  final String message;
  final String? path;
  final String? pointer;
  final String? code;

  JsonMap toJson() => {
    'field': ?path,
    'pointer': ?pointer,
    'code': ?code,
    'message': message,
  };
}

/// What is beside the error: which form action the server (or the form's own
/// check) rejected, and why. It is a copy made for the module: the form
/// changes, but the copy does not.
@immutable
final class RefusalPlace {
  RefusalPlace({
    required this.object,
    required this.type,
    required this.message,
    this.id,
    this.method,
    this.code,
    this.kind,
    this.posting = false,
    this.local = false,
    Iterable<RefusalField> fields = const [],
  }) : fields = List.unmodifiable(fields);

  /// The form where the error is shown.
  final PlaceObjectKind object;

  /// The type code of the object: a document type or a catalog.
  final String type;

  /// The id of the document or item; `null` for a new catalog item. A new
  /// document has the id of its draft (`doc.new`).
  final String? id;

  /// The rejected method: `doc.save`, `catalog.save` or a module command
  /// (`inventory.count.fill`). `null` if the form does not know it, as with an
  /// error that a module's own part of a card reported (such as a contract
  /// schedule calculation).
  final String? method;

  /// The error code: 1001 (fields), 1002 (an accounting rule), 1003 (a closed
  /// period)…; `null` if there was no answer (no connection).
  final int? code;

  /// `error.data.kind`: `VALIDATION`, `FORBIDDEN`, `PERIOD_LOCKED`…; `null` if
  /// there is none.
  final String? kind;

  /// The error text, as shown in the banner.
  final String message;

  /// The field messages; empty if there are none.
  final List<RefusalField> fields;

  /// The refused save was a posting («Провести», «Провести і закрити»:
  /// `doc.save` with `post: true`).
  final bool posting;

  /// The form found the error itself, by the rules of the type, and sent
  /// nothing ([method] is what it would have called).
  final bool local;

  JsonMap toJson() => {
    'object': object.name,
    'type': type,
    'id': ?id,
    'method': ?method,
    'code': ?code,
    'kind': ?kind,
    'message': message,
    if (fields.isNotEmpty) 'fields': [for (final f in fields) f.toJson()],
    if (posting) 'posting': true,
    if (local) 'local': true,
  };
}

/// What is beside «Провести»: the document and its state. It is a copy made for
/// the module: the form changes, but the copy does not.
@immutable
final class PostPlace {
  const PostPlace({
    required this.type,
    required this.posted,
    required this.unsaved,
    required this.deletionMark,
    required this.version,
    this.id,
  });

  /// The code of the document type.
  final String type;

  /// The id of the document; a new one has the id of its draft.
  final String? id;

  /// The document is posted.
  final bool posted;

  /// The form has changes that are not saved, or the document was never
  /// saved.
  final bool unsaved;

  /// The document is marked for deletion.
  final bool deletionMark;

  /// The version of the saved document; it grows with each save and posting;
  /// `0` if it was never saved.
  final int version;

  /// Never saved ([version] 0).
  bool get isNew => version == 0;

  JsonMap toJson() => {
    'type': type,
    'id': ?id,
    'posted': posted,
    'unsaved': unsaved,
    'deletionMark': deletionMark,
    'version': version,
  };
}

/// What a place action receives when it runs: the [context] and [ref] of the
/// form (to open a module panel with `ShellDockArea.open` or to read the
/// module's providers) and the [place], a copy of what is there at the moment
/// of the press.
final class PlaceActionContext<C extends Object> {
  const PlaceActionContext({
    required this.context,
    required this.ref,
    required this.place,
  });

  final BuildContext context;
  final WidgetRef ref;
  final C place;
}

/// An action that a module puts beside a place ([refusalPlace], [postPlace]).
///
/// The place draws it: beside the error, a button with [label]; beside
/// «Провести», an icon with [label] as its tooltip (an entry of «⋮» on a
/// phone). The first action shown at the place gets the key of the place
/// ([PlaceKeys]); the module does not set its own.
///
/// A failing module does not break the form: an exception in [shown] hides the
/// action, one in the face of [mark] falls back to the plain [icon], and one in
/// [run] shows «не вдалася» in a snack bar. Each is reported
/// (`FlutterError.reportError`, so the problem report includes it).
final class PlaceAction<C extends Object> {
  const PlaceAction({
    required this.id,
    required this.label,
    required this.icon,
    required this.run,
    this.shown,
    this.mark,
  });

  /// Unique among the actions of the place: `[a-z][a-z0-9_]*`. The button is
  /// keyed `place-<place>-<id>` (`refusal`, `post`), its semantics
  /// `action:place-<place>-<id>`.
  final String id;

  /// What the action does, for the user: the button label, the icon tooltip and
  /// the «⋮» entry.
  final String label;

  final IconData icon;

  /// The button face that the module provides (like the button of its panel on
  /// the top bar); if `null`, [icon] is used.
  final ShellMark? mark;

  /// Whether the action is offered for [place]; if `null`, always. It is called
  /// while the form is built, so it must be quick and make no server calls.
  final bool Function(C place)? shown;

  /// Runs the action. The module opens its panel and starts the work there; the
  /// form waits for the returned future (its buttons are busy), so long work
  /// continues in the module, not here.
  final FutureOr<void> Function(PlaceActionContext<C> context) run;
}

/// Beside a save error: the error banner of a document form and of a catalog
/// item card (`FormErrorNote`).
const refusalPlace = Slot<PlaceAction<RefusalPlace>>('forms.refusal');

/// Beside «Провести» on the form of a document whose type is posted.
const postPlace = Slot<PlaceAction<PostPlace>>('documents.post');

/// The keyboard shortcuts of the places: each runs the first action now shown
/// at its place; with none there, nothing happens.
abstract final class PlaceKeys {
  /// Ctrl+Shift+F8: the action beside the error. F8 steps through the error
  /// locations, and Shift+F8 goes back.
  static const refusal = SingleActivator(
    LogicalKeyboardKey.f8,
    control: true,
    shift: true,
  );

  /// Alt+Enter: the action beside «Провести». Ctrl+Shift+Enter is «Провести»
  /// itself and Ctrl+Enter is «Провести і закрити»; Alt posts nothing, and if
  /// the finger slips off Alt the key is just Enter, which moves to the next
  /// field. Alt+Shift+Enter is not used because Alt+Shift switches the keyboard
  /// layout on Windows and on many Linux desktops (on X11 with
  /// `grp:alt_shift_toggle` the program does not even see the Shift).
  static const post = SingleActivator(LogicalKeyboardKey.enter, alt: true);
}

/// The modules' additions to the places, checked at startup (`startOverrides`,
/// like `ShellContributions.of`). An id that does not match its pattern, or two
/// actions with the same id at one place, throw a [StateError]: the modules do
/// not fit together, so the client does not start.
abstract final class PlaceContributions {
  static final _id = RegExp(r'^[a-z][a-z0-9_]*$');

  static void check(ActiveModules modules) {
    void ids(String place, Iterable<String> all) {
      final seen = <String>{};
      for (final id in all) {
        if (!_id.hasMatch(id)) {
          throw StateError('$place: the id «$id» is not [a-z][a-z0-9_]*');
        }
        if (!seen.add(id)) {
          throw StateError('$place: two actions with the id «$id»');
        }
      }
    }

    ids(refusalPlace.name, [for (final a in modules.of(refusalPlace)) a.id]);
    ids(postPlace.name, [for (final a in modules.of(postPlace)) a.id]);
  }
}
