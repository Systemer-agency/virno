// The server's verdict on the rights of the caller, for the screens that
// ask it (`lib/core/server_permits.dart`).
import 'package:oblik/core/json.dart';

import 'fake_rpc.dart';

/// The text of a 1007 rejection as the server words it.
String refusalOf(String right, String object) =>
    'Немає права «$right» $object. Ваші ролі: Керівник. '
    'Зверніться до адміністратора бази.';

/// `api.method {name}` for the caller: the methods of [refused] are not
/// available, with their reason; the rest are.
void refuseMethods(FakeRpc rpc, Map<String, String> refused) {
  rpc.on('api.method', (p) {
    final name = p['name'];
    final reason = refused[name];
    return <String, Object?>{
      'name': name,
      'available': reason == null,
      'reason': ?reason,
    };
  });
}

/// `availableActions` of a list response in which «Створити» is rejected.
JsonMap createRefused(JsonMap page, String reason) => {
  ...page,
  'availableActions': [
    {'id': 'create', 'enabled': false, 'reason': reason},
    {'id': 'copy', 'enabled': false, 'reason': reason},
  ],
};
