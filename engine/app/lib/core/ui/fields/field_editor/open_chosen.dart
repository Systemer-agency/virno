part of 'field_editor.dart';

/// Ctrl+Shift+F4 on a reference, in a header field or a table part cell alike,
/// opens the chosen value: a document in its form over the page, a catalog item
/// in its card over the form. Without this key in a cell, the accountant would
/// have to go up to the header or to the catalog list to look at the item of a
/// row.

/// Whether the chosen value [id] of the reference [field] can be opened: a
/// document (the app provides its form) or an item of a catalog the client
/// knows (the app provides its card). A subconto opens by the kind the account
/// gives it, taken from the field resolved for its row
/// ([FieldMeta.resolveFor]).
bool opensChosen(BuildContext context, FieldMeta field, Object? id) {
  if (id == null || '$id'.isEmpty) return false;
  final app = ProviderScope.containerOf(context, listen: false);
  if (field.isDocumentRef) return app.read(documentOpenerProvider) != null;
  final type = field.refType;
  if (field.kind != FieldKind.ref || type == null) return false;
  final types = app.read(catalogTypesProvider).value ?? const [];
  return types.any((t) => t.code == type) &&
      app.read(catalogCardOpenerProvider) != null;
}

/// Opens the chosen value [id] of the reference [field] ([opensChosen]); a user
/// who may not view objects of its kind (`refAccess` of the form,
/// [RefAccessScope]) is told why instead. Completes when it is closed, with the
/// item saved in the card (`null` if it was closed unsaved, was a document or
/// nothing opened). [org] is the organization of the form.
Future<CatalogItem?> openChosen(
  BuildContext context,
  FieldMeta field,
  String id, {
  String? org,
}) async {
  if (!opensChosen(context, field, id)) return null;
  if (RefAccessScope.peek(context).openRefusal(field.refType) case final why?) {
    showInfoSnack(context, why);
    return null;
  }
  final app = ProviderScope.containerOf(context, listen: false);
  if (field.isDocumentRef) {
    await app.read(documentOpenerProvider)!(context, id);
    return null;
  }
  return app.read(catalogCardOpenerProvider)!(context, (
    type: field.refType!,
    id: id,
    org: org,
    choice: null,
    initialName: null,
    isGroup: false,
    subtype: null,
  ));
}

/// How [item], saved in its card, is shown in a reference to its catalog [type]
/// (`CatalogTypeMeta.presentation`), so that a new name or code appears in the
/// field or cell immediately.
String chosenPresentation(BuildContext context, String type, CatalogItem item) {
  final types =
      ProviderScope.containerOf(
        context,
        listen: false,
      ).read(catalogTypesProvider).value ??
      const [];
  final template = types.where((t) => t.code == type).firstOrNull;
  return item.presentedBy(template?.presentation);
}
