// What a module's screen may do, as the server says: the commands of a type's
// list and a method's verdict for the caller (`lib/core/server_permits.dart`).
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/server_permits.dart';

import '../support/fake_rpc.dart';

const _noCreate =
    'Немає права «Створення» для документів «Відпустка». Ваші ролі: '
    'Казначей. Зверніться до адміністратора бази.';
const _noView =
    'Немає права «Перегляд» для документів «Відпустка». Ваші ролі: '
    'Казначей. Зверніться до адміністратора бази.';
const _noRun =
    'Немає права «Запуск» обробки «Реєстр ПН». Ваші ролі: Керівник. '
    'Зверніться до адміністратора бази.';

void main() {
  late FakeRpc rpc;
  late StreamController<ChangeNotification> changes;
  late ProviderContainer container;

  setUp(() {
    rpc = FakeRpc();
    changes = StreamController<ChangeNotification>.broadcast();
    container = ProviderContainer(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        changesProvider.overrideWith((_) => changes.stream),
      ],
    );
  });

  tearDown(() async {
    container.dispose();
    await changes.close();
  });

  Future<Permit> listOf(ListOf of, StandardCommand command) async {
    final sub = container.listen(listAccessProvider(of), (_, _) {});
    addTearDown(sub.close);
    final access = await container.read(listAccessProvider(of).future);
    return access.of(command.id);
  }

  Future<Permit> method(String name) async {
    final sub = container.listen(methodPermitProvider(name), (_, _) {});
    addTearDown(sub.close);
    return container.read(methodPermitProvider(name).future);
  }

  group('the commands of the list of a type', () {
    test('«Створити» of a document type is the server\'s', () async {
      rpc.on(
        'doc.list',
        (p) => {
          'items': <Object?>[],
          'total': 0,
          'availableActions': [
            {'id': 'create', 'enabled': false, 'reason': _noCreate},
            {'id': 'copy', 'enabled': false, 'reason': _noCreate},
          ],
        },
      );
      final create = await listOf((
        document: true,
        type: 'hr.vacation',
      ), StandardCommand.create);
      expect(create.isAllowed, isFalse);
      expect(create.reason, _noCreate);
      // One row is requested, of this type only.
      expect(rpc.lastParams('doc.list'), {
        'types': ['hr.vacation'],
        'limit': 1,
        'offset': 0,
      });
    });

    test('a catalog: «Записати» allowed, «Створити» not', () async {
      rpc.on(
        'catalog.list',
        (p) => {
          'items': <Object?>[],
          'total': 0,
          'availableActions': [
            {'id': 'create', 'enabled': false, 'reason': _noCreate},
            {'id': 'edit', 'enabled': true},
          ],
        },
      );
      const person = (document: false, type: 'person');
      expect((await listOf(person, StandardCommand.edit)).isAllowed, isTrue);
      expect((await listOf(person, StandardCommand.create)).reason, _noCreate);
    });

    test('a type the user may not view: every command says the refusal '
        '1007 of the list', () async {
      rpc.on(
        'doc.list',
        (_) => throw const RpcException(
          code: RpcErrorCode.auth,
          message: _noView,
          data: {'kind': 'FORBIDDEN'},
        ),
      );
      final create = await listOf((
        document: true,
        type: 'hr.vacation',
      ), StandardCommand.create);
      expect(create.reason, _noView);
    });

    test('the server says nothing (an older one, an error): allowed — the '
        'dispatcher still refuses', () async {
      rpc.onValue('doc.list', {'items': <Object?>[], 'total': 0});
      expect(
        (await listOf((
          document: true,
          type: 'hr.vacation',
        ), StandardCommand.create)).isAllowed,
        isTrue,
      );
      // No handler at all: «метод не підтримується».
      expect(
        (await listOf((
          document: false,
          type: 'person',
        ), StandardCommand.edit)).isAllowed,
        isTrue,
      );
    });

    test('read again when the roles change', () async {
      var allowed = false;
      rpc.on(
        'doc.list',
        (_) => {
          'items': <Object?>[],
          'total': 0,
          'availableActions': [
            if (allowed)
              {'id': 'create', 'enabled': true}
            else
              {'id': 'create', 'enabled': false, 'reason': _noCreate},
          ],
        },
      );
      const of = (document: true, type: 'hr.vacation');
      expect((await listOf(of, StandardCommand.create)).isAllowed, isFalse);
      allowed = true;
      changes.add(const ChangeNotification(entity: 'ACCESS', id: 'roles'));
      await pumpEventQueue();
      expect((await listOf(of, StandardCommand.create)).isAllowed, isTrue);
    });
  });

  group('the verdict of a method for the caller', () {
    test('available: false gives the reason of the server', () async {
      rpc.on(
        'api.method',
        (p) => p['name'] == 'vat.taxInvoice.generate'
            ? {'name': p['name'], 'available': false, 'reason': _noRun}
            : {'name': p['name'], 'available': true},
      );
      final generate = await method('vat.taxInvoice.generate');
      expect(generate.isAllowed, isFalse);
      expect(generate.reason, _noRun);
      expect((await method('vat.erpn.submit')).isAllowed, isTrue);
    });

    test('no verdict (an older server, no handler): allowed', () async {
      expect((await method('vat.taxInvoice.generate')).isAllowed, isTrue);
      rpc.onValue('api.method', {'name': 'vat.erpn.submit'});
      expect((await method('vat.erpn.submit')).isAllowed, isTrue);
    });
  });

  test('fieldStates[""].cause tells a missing right from the closed '
      'period', () {
    final states = FieldStates.fromJson({
      '': {'readOnly': true, 'hint': _noCreate, 'cause': 'ACCESS'},
      'goods': {'readOnly': true, 'cause': 'PERIOD_LOCKED'},
      'comment': {'readOnly': true, 'cause': 'NEWER_CAUSE'},
    });
    expect(states.stateOf('').cause, ReadOnlyCause.access);
    expect(states.stateOf('goods').cause, ReadOnlyCause.periodLocked);
    // An unknown cause of a newer server is no cause.
    expect(states.stateOf('comment').cause, isNull);
  });
}
