import '../format/formatters.dart';
import '../json.dart';
import '../models/meta.dart';
import '../prepared_values.dart';
import '../rpc/rpc_exception.dart';
import 'ledger_api.dart';

export '../prepared_values.dart' show RefSlot;

/// The type of the item [slot] refers to, taken only from its field description
/// (never from the body): its `refType`, or, for a subconto, the analytics kind
/// of the account the field follows ([typeOf]). `null` if unknown.
typedef RefTypeOf = String? Function(RefSlot slot, JsonMap container);

/// Fills in the names of the references [refs] that came from an initial body,
/// in [values] (the header or the `data` of a card, changed in place). Each
/// name comes from the server: the one [values] already has from its answer
/// (`doc.recalculate`), otherwise from `catalog.get` (`doc.get` for a reference
/// to a document), all requested together. A reference the server does not know
/// or does not show the user, or whose type the client cannot tell, is cleared
/// and listed in the returned lines; the user never sees a name the client
/// cannot vouch for. If the server does not answer (the network), the error is
/// thrown: the form reports it with «Повторити», and nothing is dropped from
/// the body because of it.
///
/// The type is the field's ([FieldMeta.refType]) or [typeOf]'s, never text from
/// the body; the server checks that the id is of that type.
///
/// [cache] keeps the names already looked up, by type and id (`null` if not
/// shown), so a second call with it does not request them again.
Future<List<String>> nameRefs(
  LedgerApi api,
  JsonMap values,
  List<RefSlot> refs, {
  RefTypeOf? typeOf,
  Map<(String, String), String?>? cache,
}) async {
  final known = cache ?? <(String, String), String?>{};
  final notAccepted = <String>[];
  final todo = <(RefSlot, JsonMap, String, String?)>[];
  for (final r in refs) {
    final slot = valueSlot(values, r.path);
    if (slot == null) continue;
    final (container, key) = slot;
    // The server cleared or changed it (a choice link), so it is now the
    // server's own value.
    if (container[key] != r.id) continue;
    final shown = container['$key\$'];
    // The server's answer already named it (no text from the body gets this
    // far).
    if (shown is String && shown.isNotEmpty) continue;
    final type = r.field.refType ?? typeOf?.call(r, container);
    todo.add((r, container, key, type));
  }
  final keys = {
    for (final (r, _, _, type) in todo)
      if (type != null && !known.containsKey((type, r.id))) (type, r.id),
  }.toList();
  final names = await Future.wait([
    for (final (type, id) in keys) _nameOf(api, type, id),
  ]);
  for (final (i, k) in keys.indexed) {
    known[k] = names[i];
  }
  for (final (r, container, key, type) in todo) {
    final name = type == null ? null : known[(type, r.id)];
    container['$key\$'] = name;
    if (name != null) continue;
    container[key] = null;
    notAccepted.add(
      type == null
          ? 'Значення ${r.place} не прийнято: його не вдалося перевірити'
          : 'Значення ${r.place} не прийнято: такого елемента немає або він '
                'вам недоступний',
    );
  }
  return notAccepted;
}

/// The reference type of a document field that may point to any document.
const documentRefType = 'document';

/// The name of item [id] of [type] as the server shows it; `null` if there is
/// no such item or the user may not see it. Other failures are thrown.
Future<String?> _nameOf(LedgerApi api, String type, String id) async {
  try {
    if (type == documentRefType) {
      final d = await api.docGet(id);
      final label = d.extra['typeLabel'] ?? d.type;
      return '$label ${d.number ?? ''} від ${Fmt.date(d.date)}';
    }
    return (await api.catalogGet(type, id)).display;
  } on RpcException catch (e) {
    if (e.isNotFound || e.isForbidden || e.isValidation) return null;
    rethrow;
  }
}
