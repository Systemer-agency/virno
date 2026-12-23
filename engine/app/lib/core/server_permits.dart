// What the session's user may do outside a document form and a catalog card, as
// the server reports it (a command the user has no right to stays in place,
// disabled with the reason; the client knows no permission codes).
//
// There are two channels, both answered for the caller:
//
// * the commands of a type's list (`availableActions` of `doc.list` with one
//   type and of `catalog.list`: «Створити» of a document type; «Створити»,
//   «Записати», «Позначити на вилучення» of a catalog), for a module screen
//   that creates a document or changes a catalog item with its own button
//   ([listPermit]);
// * the verdict on one method of a module (`api.method {name}` for the caller:
//   `available`, `reason`), for a screen whose button calls a method of the
//   module itself (`org.diiaCityStatus.set`, `vat.taxInvoice.generate`)
//   ([methodPermit]).
//
// Both are read again when the roles change (an `access` row of
// `changes.since`, [reloadOnChanges]). While the answer loads, and when the
// server says nothing (an older server, a fake one), the command is allowed:
// the rights dispatcher still rejects it, and the screen only explains.
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'json.dart';
import 'models/models.dart';
import 'providers.dart';
import 'reload_on_changes.dart';
import 'rpc/rpc_exception.dart';

/// Whether one command may run, and if not, why (the text of the server's 1007
/// refusal, with the roles that grant the right).
class Permit {
  const Permit._(this.reason);

  /// The command may run (or the server said nothing about it).
  static const allowed = Permit._(null);

  const Permit.refused(String this.reason);

  /// Why the command cannot run; `null` if it can.
  final String? reason;

  bool get isAllowed => reason == null;
}

/// The type list whose commands [listPermit] reads: a document type
/// (`doc.list {types: [type]}`) or a catalog (`catalog.list {type}`).
typedef ListOf = ({bool document, String type});

/// The commands of a type's list for the caller.
class ListAccess {
  const ListAccess(this.actions, {this.refusal});

  /// The server said nothing: every command is allowed.
  static const unknown = ListAccess(AvailableActions.unknown);

  /// `availableActions` from the list response.
  final AvailableActions actions;

  /// The list itself was rejected (1007: no right to view the type), so every
  /// command in it is rejected with this text.
  final String? refusal;

  /// The command [id] (`create`, `edit`, `markDeletion`, …).
  Permit of(String id) {
    if (refusal case final r?) return Permit.refused(r);
    if (actions.isEnabled(id)) return Permit.allowed;
    return Permit.refused(actions.reasonOf(id) ?? 'Команда зараз недоступна');
  }
}

/// `availableActions` of the [ListOf] list (only one row is requested: the
/// commands are judged for the type, not for a row).
final listAccessProvider = FutureProvider.autoDispose
    .family<ListAccess, ListOf>((ref, of) async {
      reloadOnChanges(ref, (_) => false);
      final api = ref.watch(apiProvider);
      try {
        final page = of.document
            ? await api.docList(types: [of.type], limit: 1)
            : await api.catalogList(type: of.type, limit: 1);
        return ListAccess(page.actions);
      } on RpcException catch (e) {
        if (e.isForbidden) {
          return ListAccess(AvailableActions.unknown, refusal: e.message);
        }
        return ListAccess.unknown;
      } on Object {
        return ListAccess.unknown;
      }
    });

/// The verdict of `api.method {name: method}` for the caller.
final methodPermitProvider = FutureProvider.autoDispose.family<Permit, String>((
  ref,
  method,
) async {
  reloadOnChanges(ref, (_) => false);
  try {
    final json = await ref.watch(rpcProvider).call('api.method', {
      'name': method,
    });
    final r = JsonReader(asJsonMap(json));
    if (r.boolOr('available', true)) return Permit.allowed;
    return Permit.refused(
      r.optString('reason') ?? 'Немає права викликати «$method»',
    );
  } on Object {
    return Permit.allowed;
  }
});

/// The command [command] of the list of a document type or a catalog
/// (`StandardCommand.create.id`, …), for a button on a module screen.
Permit listPermit(
  WidgetRef ref, {
  required ListOf of,
  required StandardCommand command,
}) => ref.watch(listAccessProvider(of)).value?.of(command.id) ?? Permit.allowed;

/// «Створити» of document type [type], for a module screen that opens a new
/// document of that type with its own button.
Permit createDocumentPermit(WidgetRef ref, String type) => listPermit(
  ref,
  of: (document: true, type: type),
  command: StandardCommand.create,
);

/// A command of catalog [type] (`create`, `edit` for «Записати»,
/// `markDeletion`).
Permit catalogPermit(WidgetRef ref, String type, StandardCommand command) =>
    listPermit(ref, of: (document: false, type: type), command: command);

/// The method [method] of a module, for the caller.
Permit methodPermit(WidgetRef ref, String method) =>
    ref.watch(methodPermitProvider(method)).value ?? Permit.allowed;
