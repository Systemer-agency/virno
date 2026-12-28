/// The address of the support page of a server: which page the server names,
/// who asks (`support.identity.get`) and the fragment that tells the page both;
/// and the messages the program and the opened page exchange.
library;

import '../../core/json.dart';
import '../auth/auth_models.dart';

/// The signed-in person as the support service knows them
/// (`support.identity.get`): an opaque [id], the server's signature of it, and
/// the words the team reads.
class SupportIdentity {
  const SupportIdentity({
    required this.id,
    required this.hash,
    this.name = '',
    this.company = '',
  });

  /// Throws a [FormatException] without an id or a signature: an unsigned
  /// person must not reach the page under somebody's name.
  factory SupportIdentity.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SupportIdentity(
      id: r.requireString('id'),
      hash: r.requireString('hash'),
      name: r.stringOr('name', ''),
      company: r.stringOr('company', ''),
    );
  }

  final String id;
  final String hash;
  final String name;
  final String company;
}

/// The support page the server names (`auth.status.get` →
/// `extensions.support.page`), or `null` if it names none. Only a plain `https`
/// address counts: the fragment added to it carries a signature.
Uri? supportPageOf(AuthStatus? status) {
  final support = status?.extension('support');
  if (support == null) return null;
  final page = Uri.tryParse(JsonReader(support).stringOr('page', '').trim());
  if (page == null || !page.isScheme('https') || page.host.isEmpty) return null;
  if (page.hasQuery || page.hasFragment || page.userInfo.isNotEmpty) {
    return null;
  }
  return page;
}

/// The longest name the page takes, in UTF-16 units.
const maxSupportName = 120;

/// «Олег Петренко (ТОВ «Приклад»)», at most [maxSupportName] long. The person
/// goes first and the company is what gets cut.
String supportName(SupportIdentity who) {
  final name = who.name.trim();
  final company = who.company.trim();
  if (company.isEmpty) return _cut(name, maxSupportName);
  final prefix = name.isEmpty ? '(' : '$name (';
  final room = maxSupportName - prefix.length - 1;
  // Less than a few letters of the company say nothing.
  if (room < 4) return _cut(name, maxSupportName);
  return '$prefix${_cut(company, room)})';
}

/// [text] of at most [max] units, never cut inside a surrogate pair.
String _cut(String text, int max) {
  if (text.length <= max) return text;
  final kept = StringBuffer();
  for (final rune in text.runes) {
    final next = String.fromCharCode(rune);
    if (kept.length + next.length > max - 1) break;
    kept.write(next);
  }
  return '${kept.toString().trimRight()}…';
}

/// [page] opened for [who]. Everything is in the fragment, which the browser
/// sends to no server, so the signature stays out of access logs.
String supportAddress(Uri page, SupportIdentity who, {required bool dark}) {
  final params = {
    'uid': who.id,
    'hash': who.hash,
    'name': supportName(who),
    'embed': '1',
    'theme': dark ? 'dark' : 'light',
  };
  final fragment = [
    for (final p in params.entries) '${p.key}=${Uri.encodeComponent(p.value)}',
  ].join('&');
  return '$page#$fragment';
}

/// Tells the opened page the theme of the program.
JsonMap supportThemeMessage({required bool dark}) => {
  'source': 'supporter-host',
  'type': 'theme',
  'value': dark ? 'dark' : 'light',
};

/// Whether the message [data] of the page says that it has started: only now
/// does it hear the program.
bool isSupportReady(Object? data) => _says(data, 'ready');

/// Whether the message [data] of the page asks to close the panel (Esc pressed
/// in the frame, which the program does not hear).
bool isSupportClose(Object? data) => _says(data, 'close');

bool _says(Object? data, String type) =>
    data is Map && data['source'] == 'supporter' && data['type'] == type;
