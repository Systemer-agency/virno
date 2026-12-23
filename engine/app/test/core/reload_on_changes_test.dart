// reloadOnChanges: a list provider reloads on the server's pushes it
// accepts, and only on them.
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/notification.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/reload_on_changes.dart';

void main() {
  late StreamController<ChangeNotification> changes;
  late ProviderContainer container;
  late int loads;
  late FutureProvider<int> documents;

  setUp(() {
    changes = StreamController<ChangeNotification>();
    loads = 0;
    documents = FutureProvider<int>((ref) async {
      reloadOnChanges(ref, (c) => c.isDocument);
      return ++loads;
    });
    container = ProviderContainer(
      overrides: [changesProvider.overrideWith((_) => changes.stream)],
    );
  });

  tearDown(() async {
    container.dispose();
    await changes.close();
  });

  /// Pushes [change] and lets the stream, the listener and the reload run.
  Future<void> push(ChangeNotification change) async {
    changes.add(change);
    await pumpEventQueue();
  }

  test('reloads on its own changes', () async {
    final sub = container.listen(documents, (_, _) {});
    addTearDown(sub.close);
    expect(await container.read(documents.future), 1);

    await push(const ChangeNotification(entity: 'DOCUMENT', id: 'd1'));
    expect(await container.read(documents.future), 2);

    // A provider rebuilt by a change still listens.
    await push(const ChangeNotification(entity: 'DOCUMENT', id: 'd2'));
    expect(await container.read(documents.future), 3);
  });

  test('ignores the changes it does not accept', () async {
    final sub = container.listen(documents, (_, _) {});
    addTearDown(sub.close);
    expect(await container.read(documents.future), 1);

    await push(const ChangeNotification(entity: 'CATALOG', id: 'c1'));
    await push(const ChangeNotification(entity: 'NORMS'));
    expect(await container.read(documents.future), 1);
    expect(loads, 1);
  });

  // «Зміна прав під час роботи»: every list follows a change of the roles, and
  // the server responds according to the new rights.
  test('reloads on a change of the roles, whatever it accepts', () async {
    final sub = container.listen(documents, (_, _) {});
    addTearDown(sub.close);
    expect(await container.read(documents.future), 1);

    await push(
      const ChangeNotification(
        entity: 'ACCESS',
        id: 'roles',
        action: 'CHANGED',
      ),
    );
    expect(await container.read(documents.future), 2);
  });
}
