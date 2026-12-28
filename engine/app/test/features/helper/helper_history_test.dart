// The conversations kept on the device: each person's apart, and no more of
// them than there is room for.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/features/helper/helper_history.dart';

import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';
import '../../support/fixtures_helper.dart';
import '../../support/test_app.dart';

const _key = 'helper.talks.$olegId@${ServerConfig.defaultUrl}';

HelperTalk _talk(int i, {int lines = 2, int length = 10}) => HelperTalk(
  id: '$i',
  at: DateTime.utc(2026, 3, 1).add(Duration(minutes: i)),
  data: i.isEven,
  lines: [
    for (var j = 0; j < lines; j++)
      j.isEven
          ? TalkLine.question('Запитання $i.$j ${'а' * length}')
          : TalkLine.answer('Відповідь $i.$j'),
  ],
);

void main() {
  late ProviderContainer container;

  HelperHistory history() => container.read(helperHistoryProvider.notifier);
  List<String> ids() => [
    for (final t in container.read(helperHistoryProvider)) t.id,
  ];

  Future<TestApp> start(
    WidgetTester tester, {
    Map<String, String> store = const {},
  }) async {
    final server = HelperServer(standardRpc());
    final app = await pumpApp(
      tester,
      server.rpc,
      overrides: server.overrides,
      store: {
        ...server.store(consent: 'data'),
        ...store,
      },
    );
    container = app.container;
    return app;
  }

  testWidgets('the newest first, read back as written, and put back where it '
      'was', (tester) async {
    final app = await start(tester);
    for (var i = 0; i < 3; i++) {
      history().keep(_talk(i));
    }
    history().keep(_talk(0, lines: 4));
    expect(ids(), ['0', '2', '1']);
    final written = app.store.getString(_key)!;
    container.invalidate(helperHistoryProvider);
    expect(ids(), ['0', '2', '1']);
    expect(app.store.getString(_key), written);
    final first = container.read(helperHistoryProvider).first;
    expect(first.data, isTrue);
    expect(first.lines, hasLength(4));
    expect(first.title, startsWith('Запитання 0.0'));

    final gone = container.read(helperHistoryProvider)[1];
    history().remove(gone.id);
    expect(ids(), ['0', '1']);
    history().restore([gone]);
    expect(ids(), ['2', '1', '0']);

    history().removeAll();
    expect(app.store.getString(_key), isNull);
  });

  testWidgets('the oldest go when there is no room', (tester) async {
    final app = await start(tester);
    for (var i = 0; i <= HelperHistory.mostTalks; i++) {
      history().keep(_talk(i));
    }
    expect(ids(), hasLength(HelperHistory.mostTalks));
    expect(ids().last, '1');

    history().keep(_talk(100, lines: HelperHistory.mostLines + 2));
    expect(
      container.read(helperHistoryProvider).first.lines,
      hasLength(HelperHistory.mostLines),
    );
    for (var i = 101; i < 110; i++) {
      history().keep(_talk(i, length: 2000));
    }
    expect(
      app.store.getString(_key)!.length,
      lessThanOrEqualTo(HelperHistory.mostCharacters),
    );
    expect(ids().first, '109');
  });

  testWidgets('what another version wrote is not read', (tester) async {
    await start(tester, store: {_key: '{"not": "a list"}'});
    expect(ids(), isEmpty);
  });
}
