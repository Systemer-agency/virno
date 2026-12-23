import '../json.dart';
import 'meta.dart';
import 'server_enums.g.dart';

/// [CommandScope.parse] with the fallback of the client: an unknown scope (a
/// newer server) is [CommandScope.item].
CommandScope commandScopeOf(Object? wire) =>
    CommandScope.parse(wire) ?? CommandScope.item;

/// The id of a standard command in `actions` and `availableActions`
/// (`standard_id` of the server): `create`, `markDeletion`, …
extension StandardCommandId on StandardCommand {
  String get id => name;
}

/// A command of a document type, catalog type or processor as data (`actions`
/// of the metadata): the standard commands of every type and the module's form
/// commands.
class CommandMeta {
  const CommandMeta({
    required this.id,
    required this.label,
    required this.method,
    this.scope = CommandScope.item,
    this.needs = const [],
    this.destructive = false,
    this.irreversible = false,
    this.confirm,
    this.standard,
    this.hint,
    this.params = const [],
  });

  factory CommandMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final id = r.requireString('id');
    return CommandMeta(
      id: id,
      label: r.stringOr('label', id),
      scope: commandScopeOf(json['scope']),
      method: r.stringOr('method', ''),
      needs: r.stringList('needs'),
      destructive: r.boolOr('destructive', false),
      irreversible: r.boolOr('irreversible', false),
      confirm: r.optString('confirm'),
      standard: StandardCommand.parse(json['standard']),
      hint: r.optString('hint'),
      params: [for (final p in r.mapList('params')) FieldMeta.fromJson(p)],
    );
  }

  static List<CommandMeta> listFrom(JsonReader r, String key) => [
    for (final c in r.mapList(key)) CommandMeta.fromJson(c),
  ];

  /// Stable id (`post`, `copy`, `trade.fillByBalances`): the same id names the
  /// command in the `availableActions` of an instance.
  final String id;
  final String label;
  final CommandScope scope;

  /// RPC method the command calls.
  final String method;

  /// Fields that must be filled before the command can run.
  final List<String> needs;

  /// The command removes or cancels something (marks for deletion, unposts).
  final bool destructive;

  /// The result cannot be undone by another command.
  final bool irreversible;

  /// Ukrainian question to ask before running the command.
  final String? confirm;

  /// The standard command this one is; `null` for a module's form command.
  final StandardCommand? standard;

  final String? hint;

  /// What the command asks for before it runs (for a form command, such as
  /// «Джерело» of «Заповнити» of the staffing table). The form shows these
  /// fields in a dialog and sends them with the document (`{doc, …params}`).
  /// Their initial values are the instance's [AvailableAction.params] over the
  /// field defaults.
  final List<FieldMeta> params;

  bool get isStandard => standard != null;
}

/// Whether a command of an instance can run now (one entry of
/// `availableActions`).
class AvailableAction {
  const AvailableAction({
    required this.id,
    this.enabled = true,
    this.reason,
    this.params,
  });

  factory AvailableAction.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final reason = r.optString('reason');
    return AvailableAction(
      id: r.requireString('id'),
      enabled: r.boolOr('enabled', true),
      reason: (reason == null || reason.isEmpty) ? null : reason,
      params: r.optMap('params'),
    );
  }

  /// Id of the command (`CommandMeta.id`).
  final String id;
  final bool enabled;

  /// Why the command cannot run (in Ukrainian) when [enabled] is `false`: the
  /// same text the method returns if it is called anyway.
  final String? reason;

  /// Initial values of the command parameters ([CommandMeta.params]) for this
  /// object, proposed by the server from the data (the copy of the staffing
  /// table in force); `null` means the field defaults.
  final JsonMap? params;

  JsonMap toJson() => {
    'id': id,
    'enabled': enabled,
    'reason': ?reason,
    'params': ?params,
  };
}

/// `availableActions` of a document or a catalog item (`doc.get`,
/// `doc.recalculate`, `catalog.get`): the server decides which commands of
/// the type can run on this object now.
class AvailableActions {
  const AvailableActions(this.items, {this.known = true});

  /// Parses `availableActions`; an absent key gives [unknown].
  factory AvailableActions.fromJson(Object? json) {
    if (json == null) return unknown;
    return AvailableActions([
      for (final a in asJsonList(json, 'availableActions'))
        if (a is Map) AvailableAction.fromJson(asJsonMap(a)),
    ]);
  }

  /// For a response without `availableActions` (`doc.new`, `doc.save`, an older
  /// server): the caller applies its own rules.
  static const unknown = AvailableActions([], known: false);

  /// In the order of `actions` of the type.
  final List<AvailableAction> items;

  /// Whether the server sent the list at all.
  final bool known;

  /// The entry of the command [id], or `null` if the server did not list it.
  AvailableAction? operator [](String id) {
    for (final a in items) {
      if (a.id == id) return a;
    }
    return null;
  }

  /// The entry of a standard command.
  AvailableAction? of(StandardCommand command) => this[command.id];

  /// Whether the command [id] can run: the server's answer, or [orElse] if it
  /// says nothing about the command.
  bool isEnabled(String id, {bool orElse = true}) =>
      this[id]?.enabled ?? orElse;

  /// Why the command [id] cannot run; `null` when it can or is not listed.
  String? reasonOf(String id) => this[id]?.reason;

  /// The values the server proposes for the parameters of the command
  /// [id] ([AvailableAction.params]); `null` when it proposes none.
  JsonMap? paramsOf(String id) => this[id]?.params;

  /// Overlays these entries (those of a list row) on those of [list]: the
  /// commands the row reports are taken from the row, the rest from the list
  /// (without the right to create, the list says so for «Скопіювати», while the
  /// row does not).
  AvailableActions over(AvailableActions list) {
    if (list.items.isEmpty) return this;
    return AvailableActions([
      ...items,
      for (final a in list.items)
        if (this[a.id] == null) a,
    ], known: known || list.known);
  }

  List<Object?> toJson() => [for (final a in items) a.toJson()];
}

/// What the user may not do with one kind of object a field of the form
/// references (one entry of `refAccess`).
class RefAccessEntry {
  const RefAccessEntry({
    required this.refType,
    this.open = true,
    this.create = true,
    this.reason,
  });

  factory RefAccessEntry.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final reason = r.optString('reason');
    return RefAccessEntry(
      refType: r.requireString('refType'),
      open: r.boolOr('open', true),
      create: r.boolOr('create', true),
      reason: (reason == null || reason.isEmpty) ? null : reason,
    );
  }

  /// `FieldMeta.refType` of the fields it is about.
  final String refType;

  /// Whether the referenced object opens (its card, its form).
  final bool open;

  /// Whether a new object of the kind can be created from the field.
  final bool create;

  /// The reason (in Ukrainian): the text about the missing right, the same one
  /// the method returns.
  final String? reason;

  JsonMap toJson() => {
    'refType': refType,
    'open': open,
    'create': create,
    'reason': ?reason,
  };
}

/// The `refAccess` of a form (`doc.get`, `doc.new`, `doc.recalculate`,
/// `catalog.get`, `catalog.new`): the kinds of objects its reference fields
/// point to that the user cannot open or create. A kind not listed can be
/// opened and created as usual; for a user with every right the list is empty.
/// For such a field, «Відкрити» (Ctrl+Shift+F4) and «Створити» stay in place,
/// disabled, with the reason; the value is still shown and can be chosen, since
/// choosing is a separate right (`CHOOSE`).
class RefAccess {
  const RefAccess(this._entries);

  factory RefAccess.fromJson(Object? json) {
    if (json == null) return all;
    final entries = [
      for (final e in asJsonList(json, 'refAccess'))
        if (e is Map) RefAccessEntry.fromJson(asJsonMap(e)),
    ];
    return RefAccess({for (final e in entries) e.refType: e});
  }

  /// Nothing is restricted.
  static const all = RefAccess({});

  final Map<String, RefAccessEntry> _entries;

  bool get isEmpty => _entries.isEmpty;

  /// Whether an object of [refType] opens.
  bool canOpen(String? refType) => _entries[refType]?.open ?? true;

  /// Whether an object of [refType] can be created from a field.
  bool canCreate(String? refType) => _entries[refType]?.create ?? true;

  /// Why an object of [refType] does not open or cannot be created.
  String? reasonOf(String? refType) => _entries[refType]?.reason;

  /// Why an object of [refType] cannot be opened (its card from a field, F2 in
  /// the choice list); `null` if it can.
  String? openRefusal(String? refType) => canOpen(refType)
      ? null
      : reasonOf(refType) ?? 'Недостатньо прав, щоб відкрити';

  List<Object?> toJson() => [for (final e in _entries.values) e.toJson()];
}
