import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../core/json.dart';
import '../core/models/target.dart';
import '../core/prepared_forms.dart';
import '../core/rpc/rpc_client.dart';
import '../core/validation/validation_errors.dart';
import 'router.dart';
import 'routes.dart';
import '../core/ui/error_view/error_view.dart';

export '../core/models/target.dart';
export '../core/prepared_forms.dart';

/// What became of opening a [Target] ([TargetOpener.open]).
sealed class TargetOutcome {
  const TargetOutcome();
}

/// The screen is open at [location] (the address the user sees).
final class TargetOpened extends TargetOutcome {
  const TargetOpened(this.location, {this.label});

  final String location;

  /// The name of the screen the server gave (`ui.target.resolve`).
  final String? label;
}

/// The screen did not open; [reason] is the same text the user sees on the link
/// page.
final class TargetRefused extends TargetOutcome {
  const TargetRefused(this.reason);

  final String reason;
}

/// `extra` of `/open` opened by [TargetOpener.open]: the page tells the
/// caller what became of the target. A link typed or followed has none.
class OpenTargetRequest {
  final _done = Completer<TargetOutcome>();

  Future<TargetOutcome> get future => _done.future;

  void complete(TargetOutcome outcome) {
    if (!_done.isCompleted) _done.complete(outcome);
  }
}

/// The server's verdict on a target for the signed-in user
/// (`ui.target.resolve`), by the same rule as the menu.
sealed class TargetVerdict {
  const TargetVerdict();
}

/// The user may open it. If [shown] is `false`, the organization profile hides
/// it from the menu ([hiddenHint] says why), but it opens all the same, as with
/// «Показати всі розділи».
final class TargetAllowed extends TargetVerdict {
  const TargetAllowed({this.label, this.shown = true, this.hiddenHint});

  final String? label;
  final bool shown;
  final String? hiddenHint;
}

/// The screen does not exist or the user may not open it; [reason] is the
/// server's text.
final class TargetDenied extends TargetVerdict {
  const TargetDenied(this.reason);

  final String reason;
}

/// Asks the server about [target] for the user signed in to [rpc], in the menu
/// of organization [org]. A server without the method (an older one) lets it
/// through: the screen itself calls the server, which rejects what the user may
/// not do. An invalid target field (1001) gives a [TargetDenied] with the
/// server's messages; other failures are thrown.
Future<TargetVerdict> checkTarget(Rpc rpc, Target target, {String? org}) async {
  final Object? answer;
  try {
    answer = await rpc.call('ui.target.resolve', {
      'targets': [target.toJson()],
      'org': ?org,
    });
  } on RpcException catch (e) {
    if (e.code == RpcErrorCode.methodNotFound) return const TargetAllowed();
    if (e.isValidation) {
      final errors = ValidationErrors.of(e);
      return TargetDenied(
        'Посилання пошкоджене: '
        '${errors.isEmpty ? e.message : [for (final m in errors.all) m.message].join('; ')}',
      );
    }
    rethrow;
  }
  final items = asJsonList(asJsonMap(answer)['items']);
  // Access rules fail closed: without the server's verdict there is no screen.
  if (items.isEmpty) {
    return const TargetDenied('Сервер не підтвердив цей екран');
  }
  final r = JsonReader(asJsonMap(items.first));
  if (!r.boolOr('exists', true)) {
    return TargetDenied(r.optString('reason') ?? 'Такого екрана немає');
  }
  if (!r.boolOr('available', true)) {
    return TargetDenied(r.optString('reason') ?? 'Цей екран вам недоступний');
  }
  return TargetAllowed(
    label: r.optString('label'),
    shown: r.boolOr('shown', true),
    hiddenHint: r.optString('hiddenHint'),
  );
}

/// The entry point for a module or any other caller that names a screen as data
/// instead of an address. [open] opens a [Target] (like the link
/// `/#/open?t=…`); [openDocument] and [openCatalogItem] open the form of a new
/// document or catalog item with an initial body, left unsaved for the user to
/// check and save. None of them knows the caller.
class TargetOpener {
  TargetOpener(this._router, this._forms);

  final GoRouter Function() _router;
  final PreparedForms _forms;

  /// Opens [target] over the current page (the screen's «←» comes back), with
  /// the same check and screen as the link. Completes once the screen is open
  /// or rejected.
  Future<TargetOutcome> open(Target target) {
    final request = OpenTargetRequest();
    unawaited(
      _router()
          .push<void>(openTargetLocation(target), extra: request)
          .catchError((Object e) {
            request.complete(TargetRefused(describeError(e)));
          }),
    );
    return request.future;
  }

  /// Opens the form of a new document of [type] that starts from [body] (an API
  /// `Document`: `header`, `tables`, also `date`, `org`, `basedOn`, `comment`,
  /// as `doc.new` and `doc.recalculate` return it). The form calls
  /// `doc.recalculate` immediately, so the fields, sums and warnings come from
  /// the server; nothing is saved or posted until the user does it. [onOutcome]
  /// receives the outcome of the form. Returns the one-time key of the form
  /// (`?draft=<key>`, the form's seam for its additions).
  String openDocument({
    required String type,
    required JsonMap body,
    PreparedFormListener? onOutcome,
  }) => _openForm(
    PreparedFormKind.document,
    type,
    body,
    onOutcome,
    (key) => AppRoutes.newDocument(type, draft: key),
  );

  /// Opens the card of a new item in the catalog [type] that starts from [body]
  /// (`{name, parent, isGroup, data}`, as `catalog.new` returns it, with the
  /// fields of the type in `data`). Nothing is saved until the user does it;
  /// [onOutcome] receives the outcome of the card.
  String openCatalogItem({
    required String type,
    required JsonMap body,
    PreparedFormListener? onOutcome,
  }) => _openForm(
    PreparedFormKind.catalogItem,
    type,
    body,
    onOutcome,
    (key) => AppRoutes.newCatalogItem(type, draft: key),
  );

  /// Opens the screen of report [code] with [params] that its address cannot
  /// carry: the report builder settings `{spec, from?, to?, org?}`. The builder
  /// opens with them as unsaved settings, checks them on the server like any
  /// change by the user, and saves a variant only when the user does.
  /// [onOutcome] receives the outcome of the screen. Returns the one-time key
  /// (`?draft=<key>`).
  String openReport({
    required String code,
    required JsonMap params,
    PreparedFormListener? onOutcome,
  }) => _openForm(
    PreparedFormKind.reportSettings,
    code,
    params,
    onOutcome,
    (key) => AppRoutes.preparedReport(code, key),
  );

  String _openForm(
    PreparedFormKind kind,
    String type,
    JsonMap body,
    PreparedFormListener? onOutcome,
    String Function(String key) location,
  ) {
    final key = _forms.put(kind, type, body, onOutcome: onOutcome);
    try {
      unawaited(_router().push<void>(location(key)));
    } on Object catch (e) {
      _forms.drop(key, 'Форму не вдалося відкрити: ${describeError(e)}');
    }
    return key;
  }
}

/// The `/open?t=…` address of [target] in this client (the server's link is the
/// same after `/#`).
String openTargetLocation(Target target) => Uri(
  path: openTargetPath,
  queryParameters: {'t': target.toParam()},
).toString();

/// The route that opens a target named by a link.
const openTargetPath = AppRoutes.open;

/// The way in of this client ([TargetOpener]).
final targetOpenerProvider = Provider<TargetOpener>(
  (ref) => TargetOpener(
    () => ref.read(routerProvider),
    ref.watch(preparedFormsProvider),
  ),
);

/// Opens [target] ([TargetOpener.open]) — the shell's `openTarget`.
Future<TargetOutcome> openTarget(WidgetRef ref, Target target) =>
    ref.read(targetOpenerProvider).open(target);
