import 'meta.dart';

/// Whether [field] appears in the quick card of a new item.
///
/// The quick card of a new item (created from a field of another form) shows
/// the set of fields the server declares for the type
/// ([CatalogTypeMeta.quick]): «Код», «Назва», what the object's print forms and
/// reports need (an individual's patronymic, a counterparty's «Платник ПДВ»)
/// and what makes the item usable and findable (a required field, a summary
/// field, a field the type is searched by). The client does not guess this set
/// (engine/docs/help/01-platform.md «Створення з поля вибору»). It also shows
/// any field the server filled from the conditions of the field the item is
/// created for ([prefilled]), because that field says what is being created.
///
/// It never shows a computed or service field: the server fills those (an
/// individual's name is made of the surname, the name and the patronymic). A
/// field with an error is shown regardless of what this returns: the card
/// decides.
bool isQuickField(
  FieldMeta field, {
  required List<String> quick,
  Set<String> prefilled = const {},
}) {
  if (field.computed || field.service) return false;
  return quick.contains(field.name) || prefilled.contains(field.name);
}
