import '../json.dart';
import 'actions.dart';
import 'field_states.dart';
import 'server_notice.dart';

/// Catalog item (`catalog.list` / `catalog.get` / `catalog.save`).
///
/// Type-specific attributes live in [data], keyed by `FieldMeta.name`;
/// reference attributes are accompanied by `<name>$` representations.
class CatalogItem {
  CatalogItem({
    this.id,
    this.code = '',
    required this.name,
    this.isGroup = false,
    this.parent,
    this.deletionMark = false,
    JsonMap? data,
    this.version = 0,
    this.updatedByName,
    this.fieldStates = FieldStates.unknown,
    this.availableActions = AvailableActions.unknown,
    this.refAccess = RefAccess.all,
    this.warnings = const [],
    this.subtype,
    this.subtypeRepr,
    this.internalCode = false,
  }) : data = data ?? <String, Object?>{};

  factory CatalogItem.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final id = r.optString('id');
    return CatalogItem(
      id: (id == null || id.isEmpty) ? null : id,
      code: r.stringOr('code', ''),
      name: r.stringOr('name', ''),
      isGroup: r.boolOr('isGroup', false),
      parent: r.optString('parent'),
      deletionMark: r.boolOr('deletionMark', false),
      data: deepCopyMap(r.mapOr('data')),
      version: r.intOr('version', 0),
      updatedByName: r.optMap('updatedBy') == null
          ? null
          : JsonReader(r.optMap('updatedBy')!).optString('name'),
      fieldStates: FieldStates.fromJson(json['fieldStates']),
      availableActions: AvailableActions.fromJson(json['availableActions']),
      refAccess: RefAccess.fromJson(json['refAccess']),
      warnings: r.notices('warnings'),
      subtype: r.optString('subtype'),
      subtypeRepr: r.optString(r'subtype$'),
      internalCode: r.boolOr('internalCode', false),
    );
  }

  final String? id;
  final String code;

  /// The code is a word of the program (`retail_nonpayer` of the predefined
  /// «Неплатник»): never shown, the server finds the item by it.
  final bool internalCode;

  /// [code] as the user sees it: empty when it is a word of the program.
  String get shownCode => internalCode ? '' : code;
  final String name;
  final bool isGroup;
  final String? parent;
  final bool deletionMark;
  final JsonMap data;

  /// The item's type within a subtyped catalog (`analytic_object`: the code of
  /// its type of analytics), set when the item is created and never changed;
  /// `null` in other catalogs.
  final String? subtype;

  /// The name of [subtype] («Проєкт»), used as the title of the card.
  final String? subtypeRepr;

  /// The version for optimistic locking; `0` if unknown (an older server or a
  /// new item).
  final int version;

  /// Who saved the item last (`catalog.get … updatedBy`).
  final String? updatedByName;

  /// Field states the server decides (`fieldStates` of `catalog.get` /
  /// `catalog.save` / `catalog.new`) for card fields, table parts and their
  /// cells: `visible`, `required`, `readOnly`, `hint`, `options`. The same
  /// model as for a document.
  final FieldStates fieldStates;

  /// Which of the type's commands can run on this item now (`availableActions`
  /// of `catalog.get`), with the reason for those that cannot.
  final AvailableActions availableActions;

  /// The kinds of objects the reference fields of the card name that the
  /// user cannot open or create (`refAccess` of `catalog.get` /
  /// `catalog.new`).
  final RefAccess refAccess;

  /// What the server warns about in the item without refusing it
  /// (`warnings: [{field, message}]` of `catalog.get` / `catalog.save`,
  /// «Код ЄДРПОУ …: контрольний розряд не збігається»); paths
  /// `data.<field>`, `data.<table>[i].<field>`, `name`, `code`.
  final List<ServerNotice> warnings;

  /// [warnings] without those for the field [name] (`name`, `code` or a data
  /// field): the user has changed it, so the server's warning is outdated.
  List<ServerNotice> warningsWithout(String name) => [
    for (final w in warnings)
      if (w.field != name && w.field != 'data.$name') w,
  ];

  /// The values offered for the `enum` field [path] of this item
  /// (`fieldStates.<path>.options`, which depends on the organization profile
  /// and the picker the item is created from); `null` means every value in the
  /// metadata.
  List<String>? optionsOf(String path) => fieldStates[path].options;

  /// Whether the server made the card field at [path] read-only
  /// (`fieldStates.<path>.readOnly`): e.g. the tax status of an
  /// organization that the documents «Податковий статус» give.
  bool isFieldReadOnly(String path) => fieldStates[path].isReadOnly;

  /// Why the field at [path] has its state (`fieldStates.<path>.hint`).
  String? stateHintOf(String path) => fieldStates[path].hint;

  bool get isNew => id == null;

  /// Payload for `catalog.save`; with [version] the server refuses to
  /// overwrite a newer item (1005).
  JsonMap toJson() => {
    if (id != null) 'id': id,
    if (id != null && version > 0) 'version': version,
    'code': code,
    'name': name,
    'parent': parent,
    'isGroup': isGroup,
    'subtype': ?subtype,
    'data': deepCopyMap(data),
  };

  CatalogItem copyWith({
    String? code,
    String? name,
    bool? isGroup,
    String? Function()? parent,
    JsonMap? data,
    FieldStates? fieldStates,
    List<ServerNotice>? warnings,
  }) {
    // An edit of the data makes the server's states outdated until the item
    // is read again ([FieldStates.stale]).
    final states = fieldStates ?? this.fieldStates;
    return CatalogItem(
      id: id,
      code: code ?? this.code,
      name: name ?? this.name,
      isGroup: isGroup ?? this.isGroup,
      parent: parent != null ? parent() : this.parent,
      deletionMark: deletionMark,
      data: data ?? deepCopyMap(this.data),
      version: version,
      updatedByName: updatedByName,
      fieldStates: data != null ? states.outdated : states,
      availableActions: availableActions,
      refAccess: refAccess,
      warnings: warnings ?? this.warnings,
      subtype: subtype,
      subtypeRepr: subtypeRepr,
      internalCode: internalCode,
    );
  }

  /// Representation used in reference fields and pickers.
  String get display => name.isNotEmpty ? name : shownCode;

  /// What the item is to the user, used as the title of its card: the name of
  /// its type within a subtyped catalog («Проєкт», [subtypeRepr]), otherwise
  /// [catalogLabel], the label of its catalog («Контрагент»).
  String kindLabel(String catalogLabel) => subtypeRepr ?? catalogLabel;

  /// The item's text built from the presentation [template] of its catalog
  /// (`CatalogTypeMeta.presentation`: «{code} {name}» gives «31.09 Виробництво
  /// інших меблів», «UAH Гривня»), with `{code}`, `{name}` and the fields of
  /// its data. Falls back to [display] if there is no template or it yields
  /// nothing.
  String presentedBy(String? template) {
    if (template == null || template.isEmpty || template == '{name}') {
      return display;
    }
    final text = template
        .replaceAllMapped(_placeholder, (m) {
          final field = m[1]!;
          final value = switch (field) {
            'code' => code,
            'name' => name,
            _ => data[field],
          };
          return value == null ? '' : '$value';
        })
        .replaceAll(RegExp(r'\s+'), ' ')
        .trim();
    return text.isEmpty ? display : text;
  }

  static final _placeholder = RegExp(r'\{(\w+)\}');
}

/// Whether the presentation [template] of a catalog shows more than the
/// name: the server's representation of a value (`field$`, the name) is
/// then not what the field shows.
bool presentsMoreThanName(String? template) =>
    template != null && template.isNotEmpty && template != '{name}';
