// The address of the support page: which page a server may name, and the
// fragment that tells it who asks.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/auth/auth_models.dart';
import 'package:oblik/features/support_desk/desk_address.dart';

import 'fake_desk.dart';

AuthStatus _status(Object? extensions) =>
    AuthStatus.fromJson({'mode': 'required', 'extensions': ?extensions});

SupportIdentity _who({String name = '', String company = ''}) =>
    SupportIdentity(id: 'virno_1', hash: 'ab', name: name, company: company);

void main() {
  group('the page of the server', () {
    test('is what extensions.support.page names', () {
      final page = supportPageOf(
        _status({
          'support': {'page': supportPage},
        }),
      );
      expect('$page', supportPage);
    });

    test('is absent without the extension or before the status', () {
      expect(supportPageOf(null), isNull);
      expect(supportPageOf(_status(null)), isNull);
      expect(supportPageOf(_status({'demo': <String, Object?>{}})), isNull);
      expect(supportPageOf(_status({'support': <String, Object?>{}})), isNull);
    });

    for (final bad in [
      '',
      'support',
      'http://support.example.com/desk/1',
      'javascript:alert(1)',
      'https:///desk/1',
      'https://support.example.com/desk/1?uid=2',
      'https://support.example.com/desk/1#uid=2',
      'https://oleg@support.example.com/desk/1',
    ]) {
      test('is refused: «$bad»', () {
        final status = _status({
          'support': {'page': bad},
        });
        expect(supportPageOf(status), isNull);
      });
    }
  });

  group('the identity', () {
    test('needs its id and its signature', () {
      final who = SupportIdentity.fromJson(olegIdentity);
      expect(who.name, 'Олег Петренко');
      for (final key in ['id', 'hash']) {
        final JsonMap without = {...olegIdentity}..remove(key);
        expect(
          () => SupportIdentity.fromJson(without),
          throwsFormatException,
          reason: key,
        );
      }
    });
  });

  group('the address', () {
    test('has every value encoded in the fragment and reads back the same', () {
      final address = supportAddress(
        Uri.parse(supportPage),
        _who(name: 'Олег & Ко = 100%', company: 'ТОВ «А+Б #1»'),
        dark: false,
      );
      expect(address, startsWith('$supportPage#uid=virno_1&hash=ab&name='));
      expect(address, endsWith('&embed=1&theme=light'));
      expect(address, matches(RegExp(r'^[\x21-\x7e]+$')));
      final uri = Uri.parse(address);
      expect(uri.hasQuery, isFalse, reason: 'the signature is not sent');
      expect(Uri.splitQueryString(uri.fragment), {
        'uid': 'virno_1',
        'hash': 'ab',
        'name': 'Олег & Ко = 100% (ТОВ «А+Б #1»)',
        'embed': '1',
        'theme': 'light',
      });
    });

    test('names the dark theme', () {
      final address = supportAddress(
        Uri.parse(supportPage),
        _who(),
        dark: true,
      );
      expect(address, endsWith('&theme=dark'));
    });
  });

  group('the name', () {
    test('is the person with the company in brackets', () {
      expect(
        supportName(_who(name: 'Олег', company: 'Приклад')),
        'Олег '
        '(Приклад)',
      );
      expect(supportName(_who(name: ' Олег ')), 'Олег');
      expect(supportName(_who(company: 'Приклад')), '(Приклад)');
      expect(supportName(_who()), '');
    });

    test('is at most 120 long: the company is cut, the brackets close', () {
      final name = supportName(_who(name: 'Олег', company: 'я' * 300));
      expect(name, hasLength(maxSupportName));
      expect(name, startsWith('Олег (яя'));
      expect(name, endsWith('…)'));
      expect(
        supportName(_who(name: 'Олег', company: 'я' * 113)),
        'Олег (${'я' * 113})',
        reason: 'exactly 120 fits',
      );
    });

    test('of a person too long to leave room has no company', () {
      final name = supportName(_who(name: 'я' * 300, company: 'Приклад'));
      expect(name, '${'я' * 119}…');
    });

    test('is never cut inside a surrogate pair', () {
      for (final lead in ['', 'a']) {
        final name = supportName(_who(name: '$lead${'𝒜' * 100}'));
        expect(name.length, lessThanOrEqualTo(maxSupportName));
        expect(
          name.runes.any((r) => r >= 0xD800 && r <= 0xDFFF),
          isFalse,
          reason: lead,
        );
      }
    });
  });

  group('the messages of the program and the page', () {
    test('the theme of the program is one of two words', () {
      expect(supportThemeMessage(dark: true), {
        'source': 'supporter-host',
        'type': 'theme',
        'value': 'dark',
      });
      expect(supportThemeMessage(dark: false)['value'], 'light');
    });

    test('only «ready» of the support page is its start, and only «close» asks '
        'to close', () {
      // As `dartify` gives an object of the page.
      Object says(String type) => <Object?, Object?>{
        'source': 'supporter',
        'type': type,
      };
      expect(isSupportReady(says('ready')), isTrue);
      expect(isSupportClose(says('close')), isTrue);
      expect(isSupportReady(says('close')), isFalse);
      expect(isSupportClose(says('ready')), isFalse);
      for (final other in <Object?>[
        null,
        'ready',
        <Object?, Object?>{'type': 'ready'},
        <Object?, Object?>{'source': 'supporter', 'type': 'unread', 'count': 1},
        <Object?, Object?>{'source': 'other', 'type': 'ready'},
        <Object?, Object?>{'source': 'other', 'type': 'close'},
      ]) {
        expect(isSupportReady(other), isFalse, reason: '$other');
        expect(isSupportClose(other), isFalse, reason: '$other');
      }
    });
  });
}
