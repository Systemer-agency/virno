import '../format/formatters.dart';
import '../models/models.dart';
import 'data_display.dart';
import 'dense_table/dense_table.dart';

/// Server `orderBy` keys of the code and name columns of a catalog list.
const catalogCodeSortKey = 'code';
const catalogNameSortKey = 'name';

/// The attribute fields a catalog list shows as columns besides code and name:
/// the fields that characterize an item ([FieldMeta.summary]), in model order.
/// A picker and the list under a field show the same ones beside the name. The
/// model lint makes sure every catalog has one.
List<FieldMeta> catalogAttributeFields(CatalogTypeMeta meta) =>
    meta.summaryFields;

/// The columns of a catalog list, the same on the catalog page and in the
/// selection dialog, each keyed by its field (`code`, `name`, `edrpou`: the
/// cell `grid:<list>/<row>/<field>`): [leading] (e.g. the row icon), «Код»
/// (unless the codes are internal, [CatalogTypeMeta.internalCodes]), «Назва»
/// and the [catalogAttributeFields]. The code and name columns are titled as
/// the type names them ([CatalogTypeMeta.codeLabel], `nameLabel`). In the cards
/// layout the name titles a row's card, and the code and attributes follow it
/// on the second line. A column's role comes from the kind of its field
/// ([roleOfField]): the table sizes a code, number or date column by its
/// values, and «Назва» takes the rest. Every column carries a `sortKey` for the
/// server's `orderBy`: the server sorts the whole catalog by a column of its
/// list (a reference by the item's name, an enum by its label), not only the
/// loaded page («таблиці сортуються»).
List<GridColumn<CatalogItem>> catalogColumns(
  CatalogTypeMeta? meta, {
  List<GridColumn<CatalogItem>> leading = const [],
}) => [
  ...leading,
  // Internal program codes (`fx_loss`) are not shown. In a catalog where the
  // accountant enters their own codes, only the predefined items have none
  // ([CatalogItem.shownCode]).
  if (meta?.internalCodes != true)
    GridColumn(
      id: 'code',
      label: meta?.codeLabel ?? CatalogTypeMeta.defaultCodeLabel,
      value: (i) => i.shownCode,
      role: ColumnRole.code,
      sortKey: catalogCodeSortKey,
    ),
  GridColumn(
    id: 'name',
    label: meta?.nameLabel ?? CatalogTypeMeta.defaultNameLabel,
    value: (i) => i.name,
    role: ColumnRole.name,
    flex: 3,
    sortKey: catalogNameSortKey,
    // The name of the item titles its card; the code and the attributes make
    // its second line.
    card: RowCardPlace.title,
  ),
  if (meta != null)
    for (final f in catalogAttributeFields(meta)) _attributeColumn(f),
];

/// An attribute column: a short value (a code such as C_REG, a date, «Так», a
/// number) gets a measured width; a long one (IBAN, an address, a reference to
/// an item) shares the remaining space with «Назва».
GridColumn<CatalogItem> _attributeColumn(FieldMeta f) {
  final label = f.kind == FieldKind.int_ ? _shortLabel(f.label) : f.label;
  return GridColumn(
    id: f.name,
    label: label,
    value: (i) => displayFieldValue(f, i.data),
    role: roleOfField(f),
    flex: 2,
    sortKey: f.name,
  );
}

/// The [ColumnRole] of the column that shows field [f]: a number is an amount,
/// and a date or period is a date. A flag, an account and a string that holds a
/// code (ЄДРПОУ, РНОКПП, ІПН, a classifier code, a currency code, a year, a
/// time) are codes. Words (a string, an IBAN, an address, a reference, a list
/// value) share the remaining space. The table decides which column a row is
/// known by ([ColumnRole.name]): the item name in a list, the title of a row's
/// card in a table part.
ColumnRole roleOfField(FieldMeta f) => switch (f.kind) {
  FieldKind.int_ ||
  FieldKind.decimal ||
  FieldKind.amount ||
  FieldKind.qty ||
  FieldKind.price ||
  FieldKind.rate => ColumnRole.amount,
  FieldKind.date || FieldKind.period => ColumnRole.date,
  FieldKind.bool_ || FieldKind.account => ColumnRole.code,
  FieldKind.string => switch (f.semantic) {
    FieldSemantic.edrpou ||
    FieldSemantic.rnokpp ||
    FieldSemantic.edrpouOrRnokpp ||
    FieldSemantic.ipn ||
    FieldSemantic.code ||
    FieldSemantic.currencyCode ||
    FieldSemantic.year ||
    FieldSemantic.time => ColumnRole.code,
    FieldSemantic.email ||
    FieldSemantic.phone ||
    FieldSemantic.url ||
    FieldSemantic.iban ||
    FieldSemantic.percent ||
    FieldSemantic.address ||
    FieldSemantic.personName ||
    null => ColumnRole.text,
  },
  FieldKind.text ||
  FieldKind.enum_ ||
  FieldKind.ref ||
  FieldKind.composite ||
  FieldKind.analytics ||
  FieldKind.costAddress ||
  FieldKind.analyticsSplit => ColumnRole.text,
};

/// «Код області (C_REG)» → «C_REG»: a code column shows the form code; the full
/// name is in the item form.
String _shortLabel(String label) =>
    _trailingCode.firstMatch(label)?.group(1) ?? label;

final _trailingCode = RegExp(r'\(([A-Z][A-Z0-9_]*)\)\s*$');

/// Hint of the search box over a catalog list: what the server searches in
/// (`catalog.list {search}`, [CatalogTypeMeta.searchBy]: the code, the name
/// and the data fields of the type), «Код, назва» without it.
String catalogSearchHint(CatalogTypeMeta? meta) {
  final by = meta?.searchBy ?? const <String>[];
  if (by.isEmpty) return 'Код, назва';
  final labels = [
    for (final name in by)
      switch (name) {
        'code' => 'код',
        'name' => 'назва',
        _ => meta!.fields.where((f) => f.name == name).firstOrNull?.label,
      },
  ];
  final text = [for (final l in labels) ?l].join(', ');
  return text.isEmpty
      ? 'Код, назва'
      : text[0].toUpperCase() + text.substring(1);
}

/// [catalogSearchHint] short enough for a search field to show whole: all of it
/// when it fits, else its first two fields «та інше».
String catalogSearchShortHint(CatalogTypeMeta? meta) {
  final all = catalogSearchHint(meta);
  if (all.length <= 34) return all;
  return '${all.split(', ').take(2).join(', ')} та інше';
}

/// The widest value a measured column of field [f] keeps room for before its
/// rows hold one ([GridColumn.sample]): an empty table part still fits an
/// amount such as «1 234 567,89» whole while the user types it, and the column
/// does not grow under the cursor. `null` for a column of words, or one whose
/// values alone determine its width.
String? columnSampleOf(FieldMeta f) => switch (f.kind) {
  FieldKind.amount || FieldKind.price => Fmt.byKind(f.kind, '9999999.99'),
  FieldKind.qty => Fmt.byKind(f.kind, '99999.999'),
  FieldKind.decimal || FieldKind.rate => Fmt.byKind(f.kind, '9999.99'),
  FieldKind.int_ => '9999',
  FieldKind.date => Fmt.byKind(f.kind, '2026-12-31'),
  FieldKind.period => Fmt.byKind(f.kind, '2026-12'),
  FieldKind.account => '9999',
  FieldKind.bool_ => Fmt.boolLabel(false),
  FieldKind.string ||
  FieldKind.text ||
  FieldKind.enum_ ||
  FieldKind.ref ||
  FieldKind.composite ||
  FieldKind.analytics ||
  FieldKind.costAddress ||
  FieldKind.analyticsSplit => null,
};
