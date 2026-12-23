// Server responses for a role without «Створення» on some document types: the
// list of such a type (`doc.list {types: [type]}`) reports `create` as not
// allowed for the role, with the reason.
import 'package:oblik/core/json.dart';

import '../../support/fake_rpc.dart';

/// The message that denies «Керівник» «Створення» of [label].
String noCreateOf(String label) =>
    'Немає права «Створення» для документів «$label». Ваші ролі: Керівник. '
    'Зверніться до адміністратора бази.';

/// [rpc] whose `doc.list` rejects `create` for each type in [reasons], with
/// that type's reason; the other lists respond as before.
FakeRpc refuseCreate(FakeRpc rpc, Map<String, String> reasons) {
  final docs = rpc.handlerOf('doc.list');
  rpc.on('doc.list', (p) async {
    final answer = docs == null
        ? <String, Object?>{'items': <Object?>[], 'total': 0}
        : asJsonMap(await docs(p));
    final types = asJsonList(p['types'] ?? const <Object?>[]);
    final type = types.length == 1 ? types.single : null;
    final reason = reasons[type];
    if (reason == null) return answer;
    return {
      ...answer,
      'availableActions': [
        {'id': 'create', 'enabled': false, 'reason': reason},
      ],
    };
  });
  return rpc;
}
