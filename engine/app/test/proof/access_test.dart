// Proves access control: what a user may see and do is server data, namely the
// menu (`meta.sections`), the commands of a list (`availableActions` of
// `doc.list`), the `refAccess` of a form, an `access` row of `changes.since`
// and a 1007 `FORBIDDEN` rejection. Each test changes only this data in the
// fake server; the client names no right code (the ACCESS rule of
// builders_test). All data is made up.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/fake_rpc.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

/// The made-up module's section: its journal and its catalog.
const _section = 'tasting';

const _noCreate =
    'Немає права «Створення» для документів «Акт дегустації». Ваші ролі: '
    'Касир. Право дають ролі Головний бухгалтер. Зверніться до '
    'адміністратора бази.';

const _noView =
    'Немає права «Перегляд» для довідника «Сорти». Ваші ролі: Касир. '
    'Право дають ролі Головний бухгалтер. Зверніться до адміністратора бази.';

const _noCreateVariety =
    'Немає права «Створення» для довідника «Сорти». Зверніться до '
    'адміністратора бази.';

const _noAct =
    'Немає права «Перегляд» для документів «Акт дегустації». Ваші ролі: '
    'Касир. Зверніться до адміністратора бази.';

const _forbidden = RpcException(
  code: RpcErrorCode.auth,
  message: _noAct,
  data: {'kind': 'FORBIDDEN', 'reason': 'NO_PERMISSION'},
);

/// «Дегустація» with the journal of acts and the catalog of sorts.
const JsonMap _tastingSection = {
  'code': _section,
  'label': 'Дегустація',
  'order': 50,
  'icon': 'folder',
  'groups': [
    {
      'code': 'documents',
      'label': 'Документи',
      'items': [
        {'kind': 'DOCUMENT', 'code': tastingType, 'label': 'Акти дегустації'},
      ],
    },
    {
      'code': 'catalogs',
      'label': 'Довідники',
      'items': [
        {'kind': 'CATALOG', 'code': varietyType, 'label': 'Сорти'},
      ],
    },
  ],
};

/// The proof's server with a menu the test changes: with [withSection] the user
/// may view the made-up module's section.
({FakeRpc rpc, void Function(bool) menu}) _server({JsonMap? act}) {
  final rpc = proofRpc(act: act);
  final sections = rpc.handlerOf('meta.sections')!;
  var shown = true;
  rpc.on('meta.sections', (p) async {
    final menu = asJsonList(await sections(p), 'meta.sections');
    return [...menu, if (shown) _tastingSection];
  });
  return (rpc: rpc, menu: (bool v) => shown = v);
}

void main() {
  testWidgets('the menu of the server hides a section; a change of the roles '
      'hides it without a reload of the page', (tester) async {
    final server = _server();
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.dashboard,
    );
    expect(app.shell.section(_section), isShown);

    server.menu(false);
    app.feed.push({'entity': 'ACCESS', 'id': 'roles', 'action': 'CHANGED'});
    await app.shell.settle();

    expect(app.shell.section(_section), isNotShown);
    expect(app.shell.sections, isNot(contains(_section)));
  });

  testWidgets('the journal: «Створити» without the right stays, disabled '
      'with the reason of the server, and Ins tells it', (tester) async {
    final server = _server();
    server.rpc.on('doc.list', (p) {
      final types = p['types'] as List?;
      return {
        'items': <Object?>[],
        'total': 0,
        if (types != null && types.length == 1)
          'availableActions': [
            {'id': 'create', 'enabled': false, 'reason': _noCreate},
            {'id': 'copy', 'enabled': false, 'reason': _noCreate},
          ],
      };
    });
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.documentJournal(type: tastingType),
    );
    final journal = app.journal;
    expect(journal.createButton, isShown);
    expect(journal.createButton.isEnabled, isFalse);
    expect(journal.createButton.tooltip, _noCreate);

    await journal.create();
    expect(app.screen.snack.message, _noCreate);
    expect(app.location, isNot(contains('/new/')));
  });

  testWidgets('«Перепровести за період…» without its right: disabled with the '
      'reason of the server, in the journal of all types too', (tester) async {
    const noRepost =
        'Немає права «Журнал змін і цілісність». Ваші ролі: Касир. Зверніться '
        'до адміністратора бази.';
    final server = _server();
    server.rpc.on(
      'doc.list',
      (p) => {
        'items': <Object?>[],
        'total': 0,
        'availableActions': [
          {'id': 'repost', 'enabled': false, 'reason': noRepost},
        ],
      },
    );
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.documents,
    );
    final repost = app.journal.repostButton;
    expect(repost, isShown);
    expect(repost.isEnabled, isFalse);
    expect(repost.tooltip, noRepost);
  });

  testWidgets('a reference of a kind the user cannot view: the value shows '
      'and is chosen, «Відкрити» is disabled with the reason and its key '
      'tells it', (tester) async {
    final server = _server(
      act: {
        ...tastingAct(),
        'refAccess': [
          {
            'refType': varietyType,
            'open': false,
            'create': false,
            'reason': _noView,
          },
        ],
      },
    );
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.document(actId),
    );
    final field = app.documentForm.field('variety');
    expect(field.text, contains('Мерло'));
    final open = field.openItemButton;
    expect(open.isEnabled, isFalse);
    expect(open.tooltip, _noView);

    final before = server.rpc.count('catalog.get');
    await field.openItem();
    expect(app.screen.snack.message, _noView);
    expect(server.rpc.count('catalog.get'), before);
  });

  testWidgets('without refAccess the same field opens the card as before', (
    tester,
  ) async {
    final server = _server();
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.document(actId),
    );
    final open = app.documentForm.field('variety').openButton;
    expect(open.isEnabled, isTrue);
  });

  testWidgets('the roles took the open document away: an unchanged form '
      'shows «Немає доступу» with the text of the server', (tester) async {
    final server = _server();
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.document(actId),
    );
    expect(app.documentForm.field('variety'), isShown);

    server.rpc.onError('doc.get', _forbidden);
    app.feed.push({'entity': 'ACCESS', 'id': 'roles', 'action': 'CHANGED'});
    await app.screen.settle();

    final panel = app.documentForm.noAccessPanel;
    expect(panel.isNoAccess, isTrue);
    expect(panel.text, contains(_noAct));
    expect(app.location, AppRoutes.document(actId));
  });

  testWidgets('the roles took away a document with typed changes: the form '
      'keeps them and says a save is refused', (tester) async {
    final server = _server();
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.document(actId),
    );
    final form = app.documentForm;
    await form.field('taster').commitText('Олег Сомельєненко');

    server.rpc.onError('doc.recalculate', _forbidden);
    app.feed.push({'entity': 'ACCESS', 'id': 'roles', 'action': 'CHANGED'});
    await app.screen.settle();

    final strip = form.accessLostNote;
    expect(strip, isShown);
    expect(strip.text, contains(_noAct));
    expect(strip.text, contains('Запис буде відхилено'));
    expect(form.field('taster').text, 'Олег Сомельєненко');
    expect(app.location, AppRoutes.document(actId));
  });

  testWidgets('«Створити» of the list under a reference field without the '
      'right: the row stays and says why, Ins tells it, nothing is created', (
    tester,
  ) async {
    const refAccess = [
      {
        'refType': varietyType,
        'open': true,
        'create': false,
        'reason': _noCreateVariety,
      },
    ];
    final server = _server(act: {...tastingAct(), 'refAccess': refAccess});
    // Every response that carries the document also carries its `refAccess`.
    server.rpc.on(
      'doc.recalculate',
      (p) => {...asJsonMap(p['doc']), 'refAccess': refAccess},
    );
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.document(actId),
    );
    await app.documentForm.field('variety').clear();
    await app.screen.keys.typeText('Каберне');
    await app.screen.awaitRefSuggest();
    final list = app.screen.refSuggest('variety');
    expect(list.canCreate, isTrue);
    expect(list.createRefused, _noCreateVariety);

    await app.screen.keys.insertRow();
    expect(app.screen.snack.message, _noCreateVariety);
    expect(server.rpc.count('catalog.new'), 0);
    expect(app.screen.hasRefSuggest, isFalse);
  });
}
