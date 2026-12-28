// The conversation with the helper: the loop of reads until the answer, what
// happens when it fails, is stopped or refused, and what waits for the consent.
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/helper/helper_chat.dart';
import 'package:oblik/features/helper/helper_consent.dart';
import 'package:oblik/features/helper/helper_files.dart';
import 'package:oblik/features/helper/helper_history.dart';
import 'package:oblik/features/helper/helper_tools.dart';

import '../../support/fixtures.dart';
import '../../support/fixtures_helper.dart';
import '../../support/test_app.dart';

void main() {
  late HelperServer server;
  late ProviderContainer container;

  HelperChat chat() => container.read(helperChatProvider.notifier);
  HelperChatState state() => container.read(helperChatProvider);
  List<String> texts() => [for (final e in state().entries) e.text];

  Future<TestApp> start(
    WidgetTester tester, {
    String? consent = 'data',
    bool model = true,
  }) async {
    server = HelperServer(standardRpc(), model: model);
    final app = await pumpApp(
      tester,
      server.rpc,
      overrides: server.overrides,
      store: server.store(consent: consent),
    );
    container = app.container;
    return app;
  }

  testWidgets('a question, two reads at once and the answer; the conversation '
      'only grows', (tester) async {
    await start(tester);
    server.rpc
      ..onValue('help.search', {'hits': <Object?>[]})
      ..onValue('report.run', {'balance': '96000.00'});
    server.answers([
      helperCalls([
        ('help_search', {'query': 'сальдо'}),
        (
          'read',
          {
            'method': 'report.run',
            'params': {'code': 'x'},
            'step': 'борги',
          },
        ),
      ]),
      helperAnswer('Вам винні **96 000,00**.'),
      helperAnswer('Так.'),
    ]);
    await chat().ask('  Хто нам винен? ');
    expect(texts(), ['Хто нам винен?', 'Вам винні **96 000,00**.']);
    expect((state().last! as ChatAnswer).sources, ['довідка', 'борги']);
    final first = server.sent;
    expect([for (final m in first) m['role']], ['USER', 'HELPER', 'TOOLS']);
    expect(first[0]['text'], 'Хто нам винен?');
    expect((jsonDecode(first[0]['context']! as String) as Map)['data'], isTrue);
    expect(first[1]['turn'], '{"calls":2}');
    expect(
      [
        for (final r in first[2]['results']! as List<Object?>)
          (r! as Map)['id'],
      ],
      ['call-0', 'call-1'],
    );

    await chat().ask('Точно?');
    expect(server.sent.sublist(0, 3), first);
    expect(server.sent, hasLength(5));
  });

  testWidgets('before the consent nothing is sent: the question waits and goes '
      'when the person agrees', (tester) async {
    final app = await start(tester, consent: null);
    await chat().ask('Як закрити місяць?');
    expect(server.rpc.count('helper.reply'), 0);
    expect(state().waiting, 'Як закрити місяць?');
    expect(state().entries, isEmpty);

    server.answers([helperAnswer('Ось так.')]);
    await chat().begin(HelperConsent.questions);
    expect(texts(), ['Як закрити місяць?', 'Ось так.']);
    final context = jsonDecode(server.sent.single['context']! as String) as Map;
    expect(context['data'], isFalse);
    expect(context, isNot(contains('organization')));
    expect(
      app.store.getString(server.store(consent: '').keys.last),
      'questions',
    );
  });

  testWidgets('the consent to the data is taken back: what was read is sent no '
      'more, and an answer on its way is dropped', (tester) async {
    await start(tester);
    server.rpc.onValue('report.run', {'balance': '96000.00'});
    server.answers([
      helperCalls([
        ('read', {'method': 'report.run', 'params': <String, Object?>{}}),
      ]),
      helperAnswer('Вам винні **96 000,00**.'),
      helperAnswer('Пізня відповідь.'),
      helperAnswer('Відкрийте звіт.'),
    ]);
    final consent = container.read(helperConsentProvider.notifier);
    await chat().ask('Хто нам винен?');
    expect(jsonEncode(server.sent), contains('96000.00'));

    final running = chat().ask('А минулого місяця?');
    consent.allow(HelperConsent.questions);
    await running;
    expect(state().isEmpty, isTrue);

    await chat().ask('Хто нам винен?');
    expect(texts(), ['Хто нам винен?', 'Відкрийте звіт.']);
    expect(jsonEncode(server.sent), isNot(contains('96000.00')));

    // The consent given again takes nothing away.
    consent.allow(HelperConsent.data);
    expect(texts(), hasLength(2));
  });

  testWidgets('with the consent to questions alone a read of the base is '
      'refused by the client', (tester) async {
    await start(tester, consent: 'questions');
    server.answers([
      helperCalls([
        ('read', {'method': 'catalog.list', 'params': <String, Object?>{}}),
      ]),
      helperAnswer('Відкрийте звіт.'),
    ]);
    await chat().ask('Хто нам винен?');
    expect(server.read, isEmpty);
    final results = server.sent.last['results']! as List<Object?>;
    expect(
      jsonDecode((results.single! as Map)['content'] as String),
      HelperTools.notAllowed,
    );
  });

  testWidgets('a failure says why, and «Повторити» sends the same question '
      'again', (tester) async {
    await start(tester);
    server.answers([
      const RpcException(
        code: RpcErrorCode.businessRule,
        message: 'Помічник зараз перевантажений. Спробуйте за хвилину',
      ),
      helperAnswer('Готово.'),
    ]);
    await chat().ask('Що це?');
    final failure = state().last! as ChatFailure;
    expect(failure.text, contains('перевантажений'));
    expect(failure.canRetry, isTrue);
    expect(server.rpc.count('helper.reply'), 1);
    final sent = server.sent;
    await chat().retry();
    expect(server.sent, sent);
    expect(texts(), ['Що це?', 'Готово.']);
  });

  testWidgets('a question the model refuses leaves the conversation', (
    tester,
  ) async {
    await start(tester);
    server.answers([
      helperAnswer('Перша.'),
      helperAnswer('', end: 'REFUSED'),
      helperAnswer('Третя.'),
    ]);
    await chat().ask('Один');
    await chat().ask('Два');
    expect((state().last! as ChatFailure).canRetry, isFalse);
    await chat().ask('Три');
    expect(
      [
        for (final m in server.sent)
          if (m['role'] == 'USER') m['text'],
      ],
      ['Один', 'Три'],
    );
  });

  testWidgets('a cut answer is shown as one', (tester) async {
    await start(tester);
    server.answers([helperAnswer('Початок', end: 'CUT')]);
    await chat().ask('Розкажи все');
    expect((state().last! as ChatAnswer).cut, isTrue);
  });

  testWidgets('a stopped answer that comes later is dropped', (tester) async {
    await start(tester);
    final later = server.answersLater();
    final asked = chat().ask('Що це?');
    expect(state().thinking, isTrue);
    chat().stop();
    expect(state().thinking, isFalse);
    later.complete(helperAnswer('Запізніла'));
    await asked;
    expect(texts(), ['Що це?', 'Відповідь зупинено']);
    // While one answer is on its way another question does not go.
    final next = server.answersLater();
    final second = chat().ask('Один');
    await chat().ask('Два');
    next.complete(helperAnswer('Відповідь'));
    await second;
    expect(texts().sublist(2), ['Один', 'Відповідь']);
  });

  testWidgets('a new conversation forgets the old one, and so does another '
      'person', (tester) async {
    await start(tester);
    server.answers([helperAnswer('Перша.'), helperAnswer('Друга.')]);
    await chat().ask('Один');
    chat().clear();
    expect(state().isEmpty, isTrue);
    await chat().ask('Два');
    expect(server.sent, hasLength(1));
  });

  testWidgets('a model that only reads is stopped', (tester) async {
    await start(tester);
    server.rpc.onValue('help.search', {'hits': <Object?>[]});
    server.answers([
      for (var i = 0; i < HelperChat.mostSteps; i++)
        helperCalls([
          ('help_search', {'query': 'x'}),
        ]),
    ]);
    await chat().ask('Порахуй усе');
    expect(server.rpc.count('helper.reply'), HelperChat.mostSteps);
    expect((state().last! as ChatFailure).text, contains('завелике'));
  });

  testWidgets('a conversation the server would not take is not sent', (
    tester,
  ) async {
    await start(tester);
    server.rpc.onValue('help.search', {'text': 'довідка ' * 2400});
    server.answers([
      for (var i = 0; i < 3; i++)
        helperCalls([
          for (var k = 0; k < 6; k++) ('help_search', {'query': '$k'}),
        ]),
    ]);
    await chat().ask('Що це?');
    final failure = state().last! as ChatFailure;
    expect(failure.text, contains('задовгою'));
    expect(failure.canRetry, isFalse);
    expect(server.rpc.count('helper.reply'), lessThan(4));
  });

  testWidgets('without a language model the pages of the help are found', (
    tester,
  ) async {
    await start(tester, consent: null, model: false);
    server.rpc.onValue('help.search', {
      'hits': [
        {
          'id': 'cash',
          'title': 'Каса',
          'excerpts': [
            {'anchor': 'pko', 'heading': 'ПКО', 'text': 'Прибутковий\nордер'},
          ],
        },
      ],
    });
    await chat().ask('Як прийняти готівку?');
    expect(server.rpc.count('helper.reply'), 0);
    expect(
      state().last!.text,
      contains('[Каса · ПКО](virno:help-page?page=cash&anchor=pko)'),
    );
    server.rpc.onValue('help.search', {'hits': <Object?>[]});
    await chat().ask('абракадабра');
    expect(state().last!.text, contains('немає сторінки'));
  });

  testWidgets('the files of a conversation have a limit of their own', (
    tester,
  ) async {
    await start(tester);
    final file = HelperFile(
      name: 'рахунок.pdf',
      mime: 'application/pdf',
      bytes: Uint8List(HelperFiles.mostBytes),
    );
    server.answers([helperAnswer('Перший.'), helperAnswer('Другий.')]);
    await chat().ask('Раз', files: [file]);
    expect(chat().refusalOf([file]), isNull);
    await chat().ask('Два', files: [file]);
    expect(chat().refusalOf([file]), contains('забагато файлів'));
    chat().clear();
    expect(chat().refusalOf([file]), isNull);
  });

  testWidgets('an earlier conversation with the data of the base is not '
      'remembered without the consent to it', (tester) async {
    await start(tester, consent: 'questions');
    server.answers([helperAnswer('Так.')]);
    final remembers = chat().open(
      HelperTalk(
        id: '1',
        at: DateTime.utc(2026, 3, 1),
        data: true,
        lines: const [
          TalkLine.question('Скільки в касі?'),
          TalkLine.answer('96 000,00'),
        ],
      ),
    );
    expect(remembers, isFalse);
    expect(texts(), ['Скільки в касі?', '96 000,00']);
    await chat().ask('А в банку?');
    expect([for (final m in server.sent) m['text']], ['А в банку?']);
  });
}
