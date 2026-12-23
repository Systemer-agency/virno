import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/api/ledger_api.dart';
import '../../../core/api/ref_texts.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/prepared_forms.dart';
import '../../../core/prepared_values.dart';
import '../../../core/providers.dart';
import '../../../core/ui/form_builder/form_focus_place.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/session.dart';
import '../../../core/validation/form_validation.dart';
import 'catalog_tables.dart';

/// What a card of a catalog item opens on.
class CatalogItemSource {
  const CatalogItemSource({
    this.id,
    this.parent,
    this.group = false,
    this.copyOf,
    this.prefill = const {},
    this.org,
    this.choice,
    this.initialName,
    this.fromField = false,
    this.subtype,
  });

  /// `null` for a new item.
  final String? id;
  final String? parent;
  final bool group;

  /// A new item copies the item with this id (F9 in the list).
  final String? copyOf;

  /// Field values of a new item (field name → value; a reference by id).
  final Map<String, String> prefill;

  /// Organization of the form the card was opened from.
  final String? org;

  /// Context of the reference field the item is created for.
  final ChoiceRequest? choice;

  /// The text typed in the field or the picker's search.
  final String? initialName;

  /// The card is opened from a field (`showAppCard`).
  final bool fromField;

  /// The type of a new item of a subtyped catalog (`catalog.new {subtype}`):
  /// a new object of «Проєкт».
  final String? subtype;
}

/// The item a card shows: the saved one, a copy (F9: the source's data with its
/// own code and version) or a new one. A new element always starts from
/// `catalog.new`, which gives the values offered to its organization
/// (`fieldStates.options`). A card opened from a field also passes the field's
/// conditions and the typed text, which the server puts in the name or, if it
/// composes the name (`nameComputed`), in the fields the name is made of.
Future<CatalogItem> loadCatalogItem(
  WidgetRef ref,
  CatalogTypeMeta meta,
  CatalogItemSource s,
) async {
  final api = ref.read(apiProvider);
  final id = s.id;
  if (id != null) return api.catalogGet(meta.code, id);
  if (s.copyOf case final copyOf?) {
    final src = await api.catalogGet(meta.code, copyOf);
    return CatalogItem(
      name: src.name,
      parent: src.parent,
      isGroup: src.isGroup,
      data: deepCopyMap(src.data),
      subtype: src.subtype,
      subtypeRepr: src.subtypeRepr,
    );
  }
  // The defaults read the organization before the gap.
  final defaults = _defaults(ref, meta, s);
  final template = s.fromField || !s.group
      ? await _template(ref, meta, s)
      : null;
  final typedName = meta.nameComputed ? null : s.initialName;
  return CatalogItem(
    name: template?.name ?? typedName ?? '',
    parent: template?.parent ?? s.parent,
    isGroup: s.group,
    data: s.group
        ? (template?.data ?? defaults)
        : await _newItemData(api, meta, s, template, defaults),
    fieldStates: template?.fieldStates ?? FieldStates.unknown,
    subtype: template?.subtype ?? s.subtype,
    subtypeRepr: template?.subtypeRepr,
  );
}

/// The `extra` of the address a new item gets on its first save, if its card
/// was opened with an initial body: where the keyboard was, and the session
/// that the saved item's page keeps reporting to.
@immutable
class SavedCatalogItemRoute {
  const SavedCatalogItemRoute({this.focus, required this.prepared});

  final FormFocusPlace? focus;
  final PreparedFormSession? prepared;
}

/// [item] (the empty item of `catalog.new`) with the initial [body] applied
/// over it, and what of the body it did not take
/// ([PreparedBodyResult.notAccepted]).
typedef PreparedBodyResult = ({CatalogItem item, List<String> notAccepted});

/// The values of an initial body for a new item of [meta]: [data] holds the
/// type's fields and table parts (rows with the table part's fields), without
/// any text shown beside a value (no key with `$`); what is not taken from the
/// body is listed, one line for the user each.
typedef PreparedCatalogParts = ({
  String? code,
  String? name,
  String? parent,
  JsonMap data,
  List<String> notAccepted,
  List<RefSlot> refs,
});

/// The top-level keys accepted in a body.
const preparedCatalogKeys = {'code', 'name', 'parent', 'isGroup', 'data'};

/// What `catalog.get` / `catalog.new` answer besides the input: not taken.
const _catalogAnswerKeys = {
  'id',
  'type',
  'version',
  'deletionMark',
  'org',
  'fieldStates',
  'availableActions',
  'refAccess',
  'warnings',
  'repr',
  'createdAt',
  'updatedAt',
  'updatedBy',
};

/// Splits an initial [body] of a new item
/// (`{code?, name, parent, isGroup, data}`, as `catalog.new` returns it) by the
/// shared rule for initial bodies ([PreparedValues]). Only values are taken:
/// `code`, `name`, `parent` and, in `data`, the type's fields and table parts
/// ([meta], `meta.catalogTypes`), each value according to the description of
/// its kind (for a composite value, only its described parts, never its
/// `presentation`). Every text shown beside a value is dropped, so the card
/// shows only what the server provides ([applyPreparedBody]). Everything else
/// is listed in [PreparedCatalogParts.notAccepted], by the rule of the server's
/// `catalog.save`, which rejects the whole item for it only when the user
/// saves. Nothing is computed here.
PreparedCatalogParts preparedCatalogParts(CatalogTypeMeta meta, JsonMap body) {
  final notAccepted = <String>[];
  for (final key in body.keys) {
    if (preparedCatalogKeys.contains(key) ||
        _catalogAnswerKeys.contains(key) ||
        key.contains(r'$')) {
      continue;
    }
    notAccepted.add(
      'Поле «$key» не прийнято: у довідника «${meta.label}» такого '
      'реквізиту немає',
    );
  }
  final walk = PreparedValues()..notAccepted.addAll(notAccepted);
  final data = walk.takeFields(
    body['data'],
    fields: meta.fields,
    tables: meta.tables,
    owner: 'у довідника «${meta.label}»',
    what: 'Поля елемента («data»)',
  );
  String? text(String key) => switch (body[key]) {
    final String s => s,
    _ => null,
  };
  return (
    code: text('code'),
    name: text('name'),
    parent: text('parent'),
    data: data,
    notAccepted: walk.notAccepted,
    refs: walk.refs,
  );
}

/// Applies the values of an initial [body] ([preparedCatalogParts]) over the
/// empty [item] of `catalog.new`. The name beside every reference the body
/// sets, in the card and in the rows of its table parts, comes from the server
/// (`catalog.get`, [refTexts]), never from the body's text. A reference the
/// server does not know or does not show the user is cleared and listed in
/// [PreparedBodyResult.notAccepted]. The card is shown once all names are known
/// (until then it is loading).
Future<PreparedBodyResult> applyPreparedBody(
  WidgetRef ref,
  CatalogTypeMeta meta,
  CatalogItem item,
  JsonMap body,
) async {
  final parts = preparedCatalogParts(meta, body);
  final data = deepCopyMap(item.data);
  for (final MapEntry(:key, :value) in parts.data.entries) {
    // Drops the texts the empty item showed for its own value, because they do
    // not apply to this one.
    data.removeWhere((k, _) => k.startsWith('$key\$'));
    data[key] = value;
  }
  final notAccepted = [
    ...parts.notAccepted,
    ...await nameRefs(ref.read(apiProvider), data, parts.refs),
  ];
  final parent = parts.parent;
  return (
    item: item.copyWith(
      code: parts.code,
      name: parts.name,
      parent: parent == null ? null : () => parent,
      data: data,
    ),
    notAccepted: notAccepted,
  );
}

/// The name of the group [parent] of a hierarchical catalog; `null` when
/// it cannot be read.
Future<String?> catalogParentRepr(
  WidgetRef ref,
  CatalogTypeMeta meta,
  String? parent,
) async {
  if (!meta.hierarchical || parent == null) return null;
  try {
    return (await ref.read(apiProvider).catalogGet(meta.code, parent)).display;
  } on RpcException {
    return null;
  }
}

/// `catalog.new`; `null` with an older server (the local defaults apply).
Future<CatalogItem?> _template(
  WidgetRef ref,
  CatalogTypeMeta meta,
  CatalogItemSource s,
) async {
  try {
    return await ref
        .read(apiProvider)
        .catalogNew(
          meta.code,
          org: s.org ?? ref.read(activeOrgIdProvider),
          choice: s.choice,
          name: s.initialName,
          parent: s.parent,
          isGroup: s.group,
          subtype: s.subtype,
        );
  } on RpcException catch (e) {
    if (e.code == RpcErrorCode.methodNotFound) return null;
    rethrow;
  }
}

JsonMap _defaults(WidgetRef ref, CatalogTypeMeta meta, CatalogItemSource s) {
  final data = <String, Object?>{};
  for (final f in meta.fields) {
    if (f.defaultValue != null) data[f.name] = f.defaultValue;
  }
  final own = s.org;
  if (meta.orgScoped) {
    final org = own ?? ref.read(activeOrgIdProvider);
    for (final f in meta.fields) {
      if (f.kind == FieldKind.ref &&
          f.refType == organizationCatalog &&
          data[f.name] == null) {
        data[f.name] = org;
        data[f.reprKey] = own == null
            ? ref.read(activeOrganizationProvider).value?.name
            : null;
      }
    }
  }
  return data;
}

/// The defaults of a new item (or the data of [template]) and the prefilled
/// values, with the names of the referenced items. A failed lookup leaves the
/// field unchanged. The client fills nothing by its own rules: the server
/// derives a contract's currency, kind and VAT mode (`catalog.new`,
/// `choice.links.calculate`).
Future<JsonMap> _newItemData(
  LedgerApi api,
  CatalogTypeMeta meta,
  CatalogItemSource s,
  CatalogItem? template,
  JsonMap defaults,
) async {
  final data = template == null ? defaults : deepCopyMap(template.data);
  for (final f in meta.fields) {
    final v = s.prefill[f.name];
    if (v == null) continue;
    data[f.name] = f.kind == FieldKind.bool_ ? v == 'true' : v;
    if (f.kind == FieldKind.ref && f.refType != null) {
      try {
        data[f.reprKey] = (await api.catalogGet(f.refType!, v)).display;
      } on Object {
        data[f.reprKey] = null;
      }
    }
  }
  return data;
}

/// Fields that a new item opened from a field got from `catalog.new` with
/// values other than their defaults: the conditions of the field the item is
/// created for. The quick card shows them because they say what is being
/// created.
Set<String> prefilledFields(CatalogTypeMeta meta, CatalogItem item) => {
  for (final f in meta.fields)
    if (item.data[f.name] case final v?
        when v != false &&
            v.toString().isNotEmpty &&
            v.toString() != f.defaultValue?.toString())
      f.name,
};

bool _empty(Object? v) => v == null || v.toString().trim().isEmpty;

/// A client-side check before saving, with the server's paths (`name`,
/// `data.edrpou`, `materials[0].item`): the type's LIVR rules check the
/// formats, and what is required is **what the server says for this item**
/// (`fieldStates`, [FieldStates.viewOf]): a field the state makes optional or
/// hides is not required, and one it requires is. The name is not required for
/// an element whose name the server composes. The server checks again.
List<FieldMessage> validateCatalogCard(CatalogTypeMeta meta, CatalogItem item) {
  final states = item.fieldStates;
  final byName = {for (final f in meta.fields) f.name: f};
  final out = <FieldMessage>[];
  final seen = <String>{};
  for (final m in validateCatalogItem(meta, item)) {
    final path = m.field ?? '';
    final name = path.startsWith('data.') ? path.substring(5) : path;
    if (byName[name] case final f? when !item.isGroup) {
      final view = states.viewOf(f, item.data);
      // An empty value fails only «required»: the state decides that.
      if (!view.visible || (_empty(item.data[name]) && !view.required)) {
        continue;
      }
    }
    seen.add(name);
    out.add(m);
  }
  final nameComputed =
      (meta.nameComputed || meta.nameOptional) && !item.isGroup;
  if (item.name.trim().isEmpty && !nameComputed && !seen.contains('name')) {
    out.add(
      FieldMessage(
        field: 'name',
        message: 'Не заповнено поле «${meta.nameLabel}»',
      ),
    );
  }
  if (item.isGroup) return out;
  for (final f in meta.fields) {
    final view = states.viewOf(f, item.data);
    if (!view.visible ||
        !view.required ||
        f.kind == FieldKind.bool_ ||
        seen.contains(f.name) ||
        !_empty(item.data[f.name])) {
      continue;
    }
    out.add(
      FieldMessage(
        field: 'data.${f.name}',
        message: 'Не заповнено поле «${f.label}»',
      ),
    );
  }
  for (final e in validateCatalogTables(meta, item.data, states).entries) {
    out.add(FieldMessage(field: e.key, message: e.value));
  }
  return out;
}

/// Applies the `choice.links.calculate` [changes] to the catalog item [data]. A
/// path is a data field (`division`, also written `data.division`) or a field
/// in a row of a data table (`materials[2].item`); a reference gets its
/// `<name>$`.
JsonMap applyChoiceChanges(JsonMap data, List<ChoiceChange> changes) {
  final out = deepCopyMap(data);
  for (final c in changes) {
    final path = c.path.startsWith('data.') ? c.path.substring(5) : c.path;
    final m = _rowPath.firstMatch(path);
    JsonMap target = out;
    var name = path;
    if (m != null) {
      final rows = out[m.group(1)!];
      final i = int.parse(m.group(2)!);
      if (rows is! List || i < 0 || i >= rows.length || rows[i] is! Map) {
        continue;
      }
      target = asJsonMap(rows[i]);
      rows[i] = target;
      name = m.group(3)!;
    }
    target[name] = c.value;
    final reprKey = '$name\$';
    if (c.repr != null || target.containsKey(reprKey)) target[reprKey] = c.repr;
  }
  return out;
}

final _rowPath = RegExp(r'^(\w+)\[(\d+)\]\.(\w+)$');
