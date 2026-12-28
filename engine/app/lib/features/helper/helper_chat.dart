import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api/ledger_api.dart';
import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/session.dart';
import '../../core/session_epoch.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../shell/screen_context.dart';
import 'helper_api.dart';
import 'helper_consent.dart';
import 'helper_drafts.dart';
import 'helper_files.dart';
import 'helper_habits.dart';
import 'helper_history.dart';
import 'helper_links.dart';
import 'helper_screen.dart';
import 'helper_tools.dart';

/// One thing said in the conversation.
sealed class ChatEntry {
  const ChatEntry(this.text);

  final String text;
}

/// The question of the person.
final class ChatQuestion extends ChatEntry {
  const ChatQuestion(super.text, {this.files = const []});

  final List<ChatFile> files;
}

/// A file beside a question; [picture] is what to show of it. Of a kept
/// conversation only the name is left.
typedef ChatFile = ({String name, Uint8List? picture});

/// An answer of the helper, in Markdown; [sources] is what it read for it.
final class ChatAnswer extends ChatEntry {
  const ChatAnswer(
    super.text, {
    this.sources = const [],
    this.drafts = const [],
    this.next = const [],
    this.cut = false,
  });

  final List<String> sources;

  /// The documents it filled in for the person to check and save.
  final List<HelperDraft> drafts;

  /// What the person may ask next with one press.
  final List<String> next;

  /// The answer stops halfway.
  final bool cut;

  /// It ends with a question to the person: the helper needs to know more.
  bool get asksBack => text.trimRight().endsWith('?');
}

/// The helper could not answer; [text] says why. [canRetry]: the same
/// question may go again.
final class ChatFailure extends ChatEntry {
  const ChatFailure(super.text, {this.canRetry = true, this.offline = false});

  final bool canRetry;

  /// There is no connection to the server.
  final bool offline;
}

/// The conversation as the panel shows it.
@immutable
final class HelperChatState {
  const HelperChatState({
    this.entries = const [],
    this.steps = const [],
    this.thinking = false,
    this.waiting,
    this.askedAt,
  });

  final List<ChatEntry> entries;

  /// What the helper has looked at for the question it is answering, the
  /// last one now.
  final List<String> steps;

  /// The helper is working on an answer.
  final bool thinking;

  /// A question that waits for the consent of the person: it goes when they
  /// give it ([HelperChat.begin]).
  final String? waiting;

  /// When the last question was asked: a refusal of the program after it is
  /// news.
  final DateTime? askedAt;

  bool get isEmpty => entries.isEmpty && !thinking;

  /// What happened last: the avatar shows it.
  ChatEntry? get last => entries.lastOrNull;
}

/// The conversation of this session of the window. A login, another database or
/// a reload starts a new one; the earlier ones are in [helperHistoryProvider].
final helperChatProvider = NotifierProvider<HelperChat, HelperChatState>(
  HelperChat.new,
);

class HelperChat extends Notifier<HelperChatState> {
  /// The most steps of one answer: a question needs three or four, and one that
  /// needs more is asked in parts.
  static const mostSteps = 12;

  /// The longest question, in characters.
  static const longestQuestion = 8000;

  /// The most bytes and messages of a conversation the server takes, less the
  /// room for the rest of the request.
  static const _mostBytes = 580000;
  static const _mostMessages = 198;

  /// The conversation as the server takes it. It only grows: the provider keeps
  /// its beginning in a cache, and refuses one whose earlier messages changed.
  var _messages = <JsonMap>[];

  /// The running answer; an older one that comes later is dropped.
  int _run = 0;

  HelperTools? _tools;

  /// The conversation in the history; `null` before its first question.
  String? get talk => _talk;
  String? _talk;

  /// The helper could read the base in this conversation.
  bool _data = false;

  @override
  HelperChatState build() {
    ref
      ..watch(sessionEpochProvider)
      // What was read with the consent to the data is in the conversation, and
      // every question sends all of it: without the consent it starts anew.
      ..listen(helperConsentProvider, (before, now) {
        if ((before?.readsData ?? false) && !now.readsData) clear();
      });
    // The token that reads is of the person who left.
    _tools = null;
    _filesSize = 0;
    _talk = null;
    _data = false;
    _messages = [];
    _run++;
    return const HelperChatState();
  }

  /// Why [files] cannot go with the next question; `null` if they can.
  String? refusalOf(List<HelperFile> files) =>
      _filesSize + HelperFiles.sizeOf(files) > HelperFiles.mostOfConversation
      ? 'У цій розмові вже забагато файлів. Почніть нову'
      : null;

  /// Asks [question] with [files] about the screen as it is now; before the
  /// consent of the person it waits ([HelperChatState.waiting]).
  Future<void> ask(String question, {List<HelperFile> files = const []}) async {
    final text = String.fromCharCodes(
      question.trim().runes.take(longestQuestion),
    );
    if ((text.isEmpty && files.isEmpty) || state.thinking) return;
    final model = ref.read(helperServiceProvider) != null;
    final consent = ref.read(helperConsentProvider);
    if (model && !consent.talks) {
      state = HelperChatState(entries: state.entries, waiting: text);
      return;
    }
    state = HelperChatState(
      entries: [
        ...state.entries,
        ChatQuestion(
          text,
          files: [
            for (final f in files)
              (name: f.name, picture: f.isPicture ? f.bytes : null),
          ],
        ),
      ],
      thinking: true,
      askedAt: DateTime.now(),
    );
    _talk ??= DateTime.now().microsecondsSinceEpoch.toString();
    if (!model) return _search(text, ++_run);
    final data = consent.readsData;
    if (data) _data = true;
    _filesSize += HelperFiles.sizeOf(files);
    _messages = [
      ..._messages,
      {
        'role': HelperRole.user.wire,
        'text': text,
        'context': jsonEncode(ref.read(helperScreenProvider)(data: data)),
        if (files.isNotEmpty) 'files': [for (final f in files) f.toJson()],
      },
    ];
    return _answer(++_run);
  }

  /// The person allowed the helper what [consent] says; the question that
  /// waited for it goes now.
  Future<void> begin(HelperConsent consent) async {
    ref.read(helperConsentProvider.notifier).allow(consent);
    final waiting = state.waiting;
    if (waiting == null) return;
    state = HelperChatState(entries: state.entries);
    return ask(waiting);
  }

  /// Goes on with the question that failed.
  Future<void> retry() async {
    if (state.thinking || state.last is! ChatFailure) return;
    final entries = state.entries.sublist(0, state.entries.length - 1);
    final question = entries.lastOrNull;
    state = HelperChatState(
      entries: entries,
      thinking: true,
      askedAt: state.askedAt,
    );
    if (ref.read(helperServiceProvider) == null) {
      return _search(question?.text ?? '', ++_run);
    }
    return _answer(++_run);
  }

  /// Stops the answer in progress; the question stays.
  void stop() {
    if (!state.thinking) return;
    _run++;
    _end(const ChatFailure('Відповідь зупинено'));
  }

  /// A new conversation: the helper forgets this one, the history keeps it.
  void clear() {
    _run++;
    _talk = null;
    _data = false;
    _filesSize = 0;
    _messages = [];
    state = const HelperChatState();
  }

  /// Goes on with [talk] of the history. Whether the helper remembers what was
  /// said: not when it could read the base then and may not now, because every
  /// question sends the whole conversation.
  bool open(HelperTalk talk) {
    clear();
    _talk = talk.id;
    _data = talk.data;
    final remembers = !talk.data || ref.read(helperConsentProvider).readsData;
    if (remembers) {
      for (final (i, line) in talk.lines.indexed) {
        // A question that got no answer is not asked again.
        if (line.asked || i == 0 || !talk.lines[i - 1].asked) continue;
        final question = talk.lines[i - 1];
        _messages.addAll([
          {
            'role': HelperRole.user.wire,
            'text': [
              if (question.text.isNotEmpty) question.text,
              if (question.details.isNotEmpty)
                '(Файли, яких уже немає: ${question.details.join(', ')})',
            ].join('\n'),
          },
          {
            'role': HelperRole.helper.wire,
            'turn': jsonEncode({'content': line.text}),
          },
        ]);
      }
    }
    state = HelperChatState(
      entries: [
        for (final line in talk.lines)
          line.asked
              ? ChatQuestion(
                  line.text,
                  files: [
                    for (final name in line.details)
                      (name: name, picture: null),
                  ],
                )
              : ChatAnswer(line.text, sources: line.details),
      ],
      askedAt: talk.at,
    );
    return remembers;
  }

  bool _isOver(int run) => !ref.mounted || run != _run;

  Future<void> _answer(int run) async {
    final api = ref.read(helperApiProvider);
    final tools = _tools ??= HelperTools(ref.read(helperTransportProvider));
    final steps = <String>{}, sources = <String>{};
    final drafts = <HelperDraft>[];
    try {
      for (var i = 0; i < mostSteps; i++) {
        if (_isFull) {
          return _end(
            const ChatFailure(
              'Розмова стала задовгою. Почніть нову й поставте запитання ще '
              'раз',
              canRetry: false,
            ),
          );
        }
        final reply = await api.reply(_messages);
        if (_isOver(run)) return;
        final turn = {'role': HelperRole.helper.wire, 'turn': reply.turn};
        if (reply.end != HelperEnd.calls || reply.calls.isEmpty) {
          return _finish(reply, turn, sources, drafts);
        }
        for (final c in reply.calls) {
          steps.add(HelperTools.stepOf(c));
          if (HelperTools.sourceOf(c) case final source?) sources.add(source);
        }
        state = HelperChatState(
          entries: state.entries,
          steps: List.unmodifiable(steps),
          thinking: true,
          askedAt: state.askedAt,
        );
        final data = ref.read(helperConsentProvider).readsData;
        final results = await Future.wait([
          for (final c in reply.calls)
            tools.run(
              c,
              data: data,
              draft: (arguments) => _draft(arguments, tools, drafts),
            ),
        ]);
        if (_isOver(run)) return;
        // Together: a call without its result breaks the conversation.
        _messages = [
          ..._messages,
          turn,
          {
            'role': HelperRole.tools.wire,
            'results': [
              for (final (k, c) in reply.calls.indexed)
                {'id': c.id, 'content': results[k]},
            ],
          },
        ];
      }
      _end(
        const ChatFailure(
          'Питання завелике для однієї відповіді. Запитайте про його частину',
          canRetry: false,
        ),
      );
    } on Object catch (e, stack) {
      if (_isOver(run)) return;
      if (e is! RpcException) {
        FlutterError.reportError(
          FlutterErrorDetails(
            exception: e,
            stack: stack,
            library: 'helper',
            context: ErrorDescription('while answering a question'),
          ),
        );
      }
      _end(_failure(e));
    }
  }

  static ChatFailure _failure(Object e) => ChatFailure(
    describeError(e),
    offline: e is RpcException && e.code == RpcErrorCode.network,
  );

  /// Fills in a document for the running answer: [drafts] get it, and the model
  /// is told what came out. A draft that corrects an earlier one (`fix`, its
  /// number) takes its place.
  Future<Object?> _draft(
    JsonMap arguments,
    HelperTools tools,
    List<HelperDraft> drafts,
  ) async {
    final (:draft, :answer) = await makeDraft(arguments, (
      api: LedgerApi(tools.reader),
      types: () => ref.read(documentTypesProvider.future),
      org: ref.read(activeOrganizationProvider).value?.id,
      open: ref.read(screenContextProvider).read().object,
    ));
    if (draft == null) return answer;
    final fix = arguments['fix'];
    if (fix is int && fix >= 1 && fix <= drafts.length) {
      drafts[fix - 1] = draft;
      return {'draft': fix, ...asJsonMap(answer)};
    }
    drafts.add(draft);
    return {'draft': drafts.length, ...asJsonMap(answer)};
  }

  void _finish(
    HelperReply reply,
    JsonMap turn,
    Set<String> sources,
    List<HelperDraft> drafts,
  ) {
    final silent = reply.text.isEmpty && drafts.isEmpty;
    if (reply.end == HelperEnd.refused || silent) {
      // The conversation goes back to before the question: the model would
      // refuse it again with everything asked after it.
      final question = _messages.lastIndexWhere(
        (m) => m['role'] == HelperRole.user.wire,
      );
      _messages = _messages.sublist(0, question < 0 ? 0 : question);
      _filesSize = [
        for (final m in _messages)
          for (final f in m['files'] as List<JsonMap>? ?? const <JsonMap>[])
            _sizeOf(f),
      ].fold(0, (sum, size) => sum + size);
      return _end(
        ChatFailure(
          reply.end == HelperEnd.refused
              ? 'На це запитання помічник не відповідає. Поставте його інакше'
              : 'Помічник не знайшов, що відповісти. Поставте запитання інакше',
          canRetry: false,
        ),
      );
    }
    _messages = [..._messages, turn];
    final (:text, :next) = helperNextSteps(reply.text);
    _end(
      ChatAnswer(
        text,
        sources: List.unmodifiable(sources),
        drafts: List.unmodifiable(drafts),
        next: next,
        cut: reply.end == HelperEnd.cut,
      ),
    );
  }

  void _end(ChatEntry entry) {
    state = HelperChatState(
      entries: [...state.entries, entry],
      askedAt: state.askedAt,
    );
    _keep();
  }

  /// Keeps the conversation in the history: the words, and only the names of the
  /// files.
  void _keep() {
    final talk = _talk;
    if (talk == null) return;
    ref
        .read(helperHistoryProvider.notifier)
        .keep(
          HelperTalk(
            id: talk,
            at: DateTime.now(),
            data: _data,
            lines: [
              for (final e in state.entries)
                switch (e) {
                  ChatQuestion() => TalkLine.question(
                    e.text,
                    details: [for (final f in e.files) f.name],
                  ),
                  ChatAnswer() => TalkLine.answer(e.text, details: e.sources),
                  // Why there was no answer is not worth keeping.
                  ChatFailure() => null,
                },
            ].nonNulls.toList(),
          ),
        );
  }

  /// The bytes of the files the conversation has.
  int _filesSize = 0;

  static int _sizeOf(JsonMap file) => (file['data']! as String).length * 3 ~/ 4;

  /// The files have a limit of their own ([refusalOf]).
  bool get _isFull =>
      _messages.length > _mostMessages ||
      utf8
              .encode(
                jsonEncode([
                  for (final m in _messages) {...m}..remove('files'),
                ]),
              )
              .length >
          _mostBytes;

  /// Without a language model: the pages of the help on the words of
  /// [question].
  Future<void> _search(String question, int run) async {
    try {
      final answer = JsonReader(
        asJsonMap(
          await ref.read(helperTransportProvider).person.call('help.search', {
            'query': _short(question),
            'limit': 5,
          }),
        ),
      );
      if (_isOver(run)) return;
      final hits = answer.mapList('hits');
      _end(
        ChatAnswer(
          hits.isEmpty
              ? 'У довідці немає сторінки з такими словами. Спробуйте коротше: '
                    'назву документа, звіту чи рахунок.'
              : [
                  'Ось що є в довідці:',
                  for (final h in hits) _hit(h),
                ].join('\n\n'),
        ),
      );
    } on RpcException catch (e) {
      if (!_isOver(run)) _end(_failure(e));
    }
  }

  /// `help.search` takes at most 200 characters.
  static String _short(String question) =>
      String.fromCharCodes(question.runes.take(200));

  /// A page found, as a link with the place where the words are.
  static String _hit(JsonMap hit) {
    final r = JsonReader(hit);
    final page = r.requireString('id');
    final excerpt = r.mapList('excerpts').firstOrNull;
    final e = excerpt == null ? null : JsonReader(excerpt);
    final link = Uri(
      scheme: 'virno',
      path: 'help-page',
      queryParameters: {'page': page, 'anchor': ?e?.optString('anchor')},
    );
    final title = [
      r.requireString('title'),
      ?e?.optString('heading'),
    ].join(' · ');
    final text = e?.optString('text');
    return '[${title.replaceAll(RegExp(r'[\[\]]'), '')}]($link)'
        '${text == null ? '' : '\n${text.replaceAll('\n', ' ')}'}';
  }
}

/// What the helper said while its panel was closed, until the panel opens: the
/// button of the panel shows it.
final helperNewsProvider = NotifierProvider<HelperNews, ChatEntry?>(
  HelperNews.new,
);

class HelperNews extends Notifier<ChatEntry?> {
  /// The panels on the screen: a new one may come before the old one is gone.
  int _panels = 0;

  @override
  ChatEntry? build() {
    ref.listen(helperChatProvider, (before, now) {
      final ended = (before?.thinking ?? false) && !now.thinking;
      if (now.isEmpty || now.thinking) {
        state = null;
      } else if (ended && _panels == 0) {
        state = now.last;
      }
    });
    return null;
  }

  /// The panel is on the screen: what was said is seen.
  void open() {
    _panels++;
    state = null;
    _tell();
  }

  void close() {
    _panels--;
    _tell();
  }

  /// After the frame: a panel goes away in the middle of one.
  void _tell() => scheduleMicrotask(() {
    if (!ref.mounted) return;
    ref.read(helperOpenProvider.notifier)._set(_panels > 0);
    if (_panels > 0) ref.read(helperHabitsProvider.notifier).met();
  });
}

/// The panel of the helper is on the screen: the helper is there and needs no
/// other place.
final helperOpenProvider = NotifierProvider<HelperOpen, bool>(HelperOpen.new);

class HelperOpen extends Notifier<bool> {
  @override
  bool build() => false;

  void _set(bool open) => state = open;
}

/// The beginning of a question that a ready function puts into the field of the
/// panel, for the person to say the rest; the panel takes it when it is on the
/// screen.
final helperBeginningProvider = NotifierProvider<HelperBeginning, String?>(
  HelperBeginning.new,
);

class HelperBeginning extends Notifier<String?> {
  @override
  String? build() => null;

  void put(String text) => state = text;

  void taken() => state = null;
}
