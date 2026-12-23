/// Document parties: the role of a party is data.
///
/// The party to the deal is always the `counterparty` field (with its
/// `contract`). What it is in a given document (a buyer, a supplier, the
/// Treasury) is its role: declared in the field's metadata ([PartyMeta],
/// `x-party`) or determined by the operation of a money document
/// ([PartyMeta.roleByOperation]). The server reports the role in each instance
/// next to the value (`"counterparty$role": "BUYER"`,
/// `"counterparty$role$": "Покупець"`) and lists every party of a document in
/// `parties` ([DocParty]). An older server sends none of this, so every reader
/// here then works without the roles.
library;

import '../json.dart';
import 'server_enums.g.dart';

/// The field of the party to the deal (the one the document settles with, along
/// with its `contract`): always `counterparty`, both in the header and in a row
/// with its own deal. The role is data, not part of the name. This is the only
/// place in the client that spells out the name; a reader falls back to it only
/// when the server says nothing about roles.
const dealPartyField = 'counterparty';

/// The role of a field that holds a document party (the field's `x-party` in
/// `api.schema`, its `party` in `meta.model` / `meta.documentTypes`):
/// `{role, roleByOperation, side, settles, extra}`.
class PartyMeta {
  const PartyMeta({
    this.role,
    this.roleByOperation = const {},
    this.side,
    this.settles = false,
    this.extra = false,
  });

  factory PartyMeta.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PartyMeta(
      role: r.optString('role'),
      roleByOperation: {
        for (final e in r.mapOr('roleByOperation').entries)
          if (e.value case final String role when role.isNotEmpty) e.key: role,
      },
      side: PartySide.parse(json['side']),
      settles: r.boolOr('settles', false),
      extra: r.boolOr('extra', false),
    );
  }

  /// The `x-party` / `party` of a field, `null` when the field is not a
  /// party (or the server is older than the roles).
  static PartyMeta? optFrom(JsonMap field) =>
      switch (field['x-party'] ?? field['party']) {
        final Map<String, Object?> m => PartyMeta.fromJson(m),
        _ => null,
      };

  /// The declared role (an `UPPER_SNAKE` code from the open set `PartyRole`:
  /// `BUYER`, `SUPPLIER`, `CUSTOMS`, `PAYEE`…); `null` if the role follows the
  /// operation ([roleByOperation]).
  final String? role;

  /// The role for each document operation code (in a money document the same
  /// `counterparty` is a supplier, a buyer, the Treasury). Empty if the role
  /// does not depend on the operation.
  final Map<String, String> roleByOperation;

  final PartySide? side;

  /// The party to the deal: the one the document settles with (its contract,
  /// its debt). `doc.list {counterparty}` finds a document by it.
  final bool settles;

  /// An additional party besides the party to the deal (`lessor`, `recipient`);
  /// its field is named after the role.
  final bool extra;

  /// The role changes with the operation of the document: the label of the
  /// field follows the role of the instance (`<field>$role$`).
  bool get followsOperation => roleByOperation.isNotEmpty;

  JsonMap toJson() => {
    'role': role,
    if (roleByOperation.isNotEmpty) 'roleByOperation': roleByOperation,
    'side': side?.wire,
    'settles': settles,
    'extra': extra,
  };
}

/// A party of a document instance (`parties` of `doc.get`,
/// `doc.recalculate`, «на підставі»): a filled party field of the header
/// ([table] `null`) or of a row of a table.
class DocParty {
  const DocParty({
    required this.field,
    this.table,
    this.row,
    this.role,
    this.roleLabel,
    this.side,
    this.settles = false,
    required this.id,
    this.name = '',
  });

  factory DocParty.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DocParty(
      field: r.stringOr('field', ''),
      table: r.optString('table'),
      row: r.optInt('row'),
      role: r.optString('role'),
      roleLabel: r.optString(r'role$'),
      side: PartySide.parse(json['side']),
      settles: r.boolOr('settles', false),
      id: r.stringOr('id', ''),
      name: r.stringOr('name', ''),
    );
  }

  /// The parties in a response; an older server sends none.
  static List<DocParty> listFrom(Object? json) => [
    if (json is List)
      for (final p in json)
        if (p is Map<String, Object?>) DocParty.fromJson(p),
  ];

  final String field;

  /// The table the row belongs to; `null` for the header.
  final String? table;

  /// The row index, counted from 0; `null` for the header.
  final int? row;
  final String? role;

  /// The label of the role («Покупець»).
  final String? roleLabel;
  final PartySide? side;
  final bool settles;
  final String id;
  final String name;
}

/// The key of the party role for [field] (`counterparty$role`).
String partyRoleKey(String field) => '$field\$role';

/// The key of that role's label (`counterparty$role$`).
String partyRoleLabelKey(String field) => '$field\$role\$';

/// The keys the server computes for a party field and drops on input
/// (`<field>$role`, `<field>$role$`): never sent back.
bool isPartyRoleKey(String key) =>
    key.endsWith(r'$role') || key.endsWith(r'$role$');

/// The role label of the party in [field] of [values] (a header or a row), or
/// `null` if there is none.
String? partyRoleLabelIn(JsonMap values, String field) =>
    switch (values[partyRoleLabelKey(field)]) {
      final String s when s.isNotEmpty => s,
      _ => null,
    };
