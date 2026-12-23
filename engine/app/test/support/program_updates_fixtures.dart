// The answers of `server.consent.*` and `server.updateCheck.*` of a build for
// download (the archives of Community), for the fake server.
import 'package:oblik/core/json.dart';

import 'fake_rpc.dart';

/// A made-up release page for the tests.
const releasePage = 'https://example.com/oblik/releases/tag/v0.23.0';

/// `server.updateCheck.get` of [status] (`NEWER` names 0.23.0).
JsonMap updateCheckJson(
  String status, {
  bool mayChange = true,
  bool postponed = false,
}) => {
  'status': status,
  'currentVersion': '0.22.0',
  if (status == 'NEWER' || status == 'LATEST')
    'latest': {
      'version': status == 'NEWER' ? '0.23.0' : '0.22.0',
      'url': status == 'NEWER'
          ? releasePage
          : 'https://example.com/oblik/releases/tag/v0.22.0',
      'publishedAt': '2026-12-24T10:00:00Z',
    },
  if (status != 'WAITING' && status != 'UNAVAILABLE' && status != 'OFF')
    'checkedAt': '2026-12-24T11:00:00+00:00',
  'postponed': postponed,
  'mayChange': mayChange,
};

/// The server of a build for download: asks for the consent until it is
/// accepted ([accepted] is the number already accepted), checks for new
/// versions with [status]; `server.consent.set` and `server.updateCheck.set`
/// behave as on the server.
extension ProgramUpdatesServer on FakeRpc {
  void downloadBuild({int? accepted, String status = 'LATEST'}) {
    var acceptedVersion = accepted;
    var enabled = status != 'OFF';
    var postponed = false;
    on(
      'server.consent.get',
      (_) => {'required': true, 'acceptedVersion': ?acceptedVersion},
    );
    on('server.consent.set', (p) {
      acceptedVersion = p['version'] as int;
      return {'ok': true};
    });
    on(
      'server.updateCheck.get',
      (_) => updateCheckJson(
        enabled ? (status == 'OFF' ? 'LATEST' : status) : 'OFF',
        postponed: postponed,
      ),
    );
    on('server.updateCheck.set', (p) {
      if (p['enabled'] case final bool on) enabled = on;
      if (p['postpone'] != null) postponed = true;
      return {'ok': true};
    });
  }
}
