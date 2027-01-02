import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../shell/screen_context.dart';
import '../helper_api.dart';
import '../helper_avatar/helper_avatar.dart';
import '../helper_chat.dart';
import '../helper_consent.dart';
import '../helper_functions.dart';
import '../helper_history.dart';
import '../helper_screen.dart';
import 'helper_composer.dart';
import 'helper_header.dart';
import 'helper_home.dart';
import 'helper_messages.dart';
import 'helper_talks.dart';

/// The window of the helper: its head with the face and what it is doing, then
/// the start, the conversation or the earlier conversations, and the place for a
/// question. Before the first question it asks what it may send to the provider
/// of the model.
class HelperPanel extends ConsumerStatefulWidget {
  const HelperPanel({super.key});

  @override
  ConsumerState<HelperPanel> createState() => _HelperPanelState();
}

class _HelperPanelState extends ConsumerState<HelperPanel> {
  final _question = TextEditingController();
  final _focus = FocusNode(debugLabel: 'helper-question');
  final _scroll = ScrollController();

  /// The last question in the conversation: an answer is read from it.
  final _lastQuestion = GlobalKey();

  /// The earlier conversations are shown.
  bool _history = false;

  /// The person is speaking into the field.
  bool _listens = false;

  late final HelperNews _news = ref.read(helperNewsProvider.notifier);

  @override
  void initState() {
    super.initState();
    // Not in the middle of a build: the button on the top bar shows it.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _news.open();
    });
    _question.addListener(_changed);
    _focus.addListener(_changed);
  }

  @override
  void dispose() {
    _news.close();
    _question.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _changed() => setState(() {});

  void _ask(String question) {
    setState(() => _history = false);
    unawaited(ref.read(helperChatProvider.notifier).ask(question));
    _focus.requestFocus();
  }

  /// Puts the [beginning] of a question before what is typed; the person says
  /// the rest.
  void _begin(String beginning) {
    ref.read(helperBeginningProvider.notifier).taken();
    final text = '$beginning${_question.text}';
    _question.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    _focus.requestFocus();
  }

  void _openTalk(HelperTalk talk) {
    final remembers = ref.read(helperChatProvider.notifier).open(talk);
    setState(() => _history = false);
    _focus.requestFocus();
    if (!remembers) {
      showSnack(
        context,
        'Читати дані бази зараз не дозволено, тож сказаного раніше в цій '
        'розмові помічник не пам\'ятає',
        tone: StatusTone.warning,
      );
    }
  }

  void _clear() {
    ref.read(helperChatProvider.notifier).clear();
    setState(() => _history = false);
    _focus.requestFocus();
  }

  /// Puts the last question at the top, so what comes after it is read from its
  /// beginning.
  void _follow() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final question = _lastQuestion.currentContext;
      if (question == null || !question.mounted) return;
      unawaited(
        Scrollable.ensureVisible(
          question,
          duration: DsMotion.of(question, DsDuration.scroll),
          curve: DsMotion.standard,
        ),
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final chat = ref.watch(helperChatProvider);
    ref.listen(
      helperChatProvider.select((c) => (c.entries.length, c.steps.length)),
      (_, _) => _follow(),
    );
    final service = ref.watch(helperServiceProvider);
    final consent = ref.watch(helperConsentProvider);
    final reader = ref.watch(screenContextProvider);
    final asks = service != null && !consent.talks;
    if (ref.watch(helperBeginningProvider) case final beginning? when !asks) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        // Once, however many times the window is built before that.
        if (mounted && ref.read(helperBeginningProvider) == beginning) {
          _begin(beginning);
        }
      });
    }
    return ListenableBuilder(
      listenable: reader.changes,
      builder: (context, _) {
        final screen = reader.read();
        final error = _unanswered(chat, screen);
        final refused = error != null;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            HelperHeader(
              mood: _mood(chat, refused: refused),
              sign: chat.thinking
                  ? AvatarSign.busy
                  : chat.last is ChatFailure &&
                        (chat.last! as ChatFailure).offline
                  ? AvatarSign.offline
                  : null,
              words: _words(chat, screen, refused: refused),
              history: _history,
              onHistory: asks
                  ? null
                  : () => setState(() => _history = !_history),
              onClear: chat.entries.isEmpty ? null : _clear,
            ),
            if (asks)
              Expanded(
                child: _Consent(
                  service: service,
                  waiting: chat.waiting != null,
                  onAllow: (consent) {
                    unawaited(
                      ref.read(helperChatProvider.notifier).begin(consent),
                    );
                    WidgetsBinding.instance.addPostFrameCallback((_) {
                      if (mounted) _focus.requestFocus();
                    });
                  },
                ),
              )
            else if (_history)
              Expanded(child: HelperTalks(onOpen: _openTalk))
            else ...[
              Expanded(
                child: CustomScrollView(
                  slivers: [
                    SliverPadding(
                      padding: const EdgeInsets.all(DsSpace.lg),
                      sliver: chat.isEmpty
                          // As high as the window, so what it can do is by the
                          // field.
                          ? SliverFillRemaining(
                              hasScrollBody: false,
                              child: HelperHome(
                                screen: screen,
                                data: service != null && consent.readsData,
                                onRun: (function) {
                                  runHelperFunction(ref, function);
                                  _focus.requestFocus();
                                },
                              ),
                            )
                          : SliverToBoxAdapter(
                              child: HelperMessages(
                                chat: chat,
                                lastQuestion: _lastQuestion,
                                onAsk: _ask,
                              ),
                            ),
                    ),
                  ],
                ),
              ),
              if (error != null && !chat.isEmpty)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
                  child: HelperQuestions(
                    questions: [
                      (
                        id: 'error',
                        label: 'Пояснити помилку',
                        question: explainError(error.message),
                      ),
                    ],
                    onAsk: _ask,
                  ),
                ),
              // Before the rest of the window, which the dock gives the order 0:
              // the keyboard comes here when it opens.
              FocusTraversalOrder(
                order: const NumericFocusOrder(-1),
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(
                    DsSpace.lg,
                    DsSpace.md,
                    DsSpace.lg,
                    DsSpace.xs,
                  ),
                  child: HelperComposer(
                    controller: _question,
                    focusNode: _focus,
                    onListens: (listens) => setState(() => _listens = listens),
                  ),
                ),
              ),
              _Footer(service: service, consent: consent),
            ],
          ],
        );
      },
    );
  }

  /// A refusal on the screen the conversation has not dealt with yet.
  static ScreenCallError? _unanswered(
    HelperChatState chat,
    ScreenContext screen,
  ) {
    if (chat.thinking) return null;
    final error = freshError(screen);
    final asked = chat.askedAt;
    return error == null || (asked != null && !error.at.isAfter(asked))
        ? null
        : error;
  }

  AvatarMood _mood(HelperChatState chat, {required bool refused}) {
    if (chat.thinking) return AvatarMood.thinking;
    if (_listens || (_focus.hasFocus && _question.text.isNotEmpty)) {
      return AvatarMood.listening;
    }
    if (refused) return AvatarMood.concerned;
    return switch (chat.last) {
      ChatFailure(:final offline) =>
        offline ? AvatarMood.away : AvatarMood.concerned,
      ChatAnswer(:final asksBack) =>
        asksBack ? AvatarMood.unsure : AvatarMood.pleased,
      ChatQuestion() || null => AvatarMood.calm,
    };
  }

  String _words(
    HelperChatState chat,
    ScreenContext screen, {
    required bool refused,
  }) {
    if (chat.thinking) return chat.steps.lastOrNull ?? 'Думаю над відповіддю';
    if (_listens) return 'Слухаю';
    if (refused) return 'Бачу помилку на екрані. Пояснити її?';
    return switch (chat.last) {
      ChatFailure() => 'Відповіді немає',
      ChatAnswer(:final asksBack) =>
        asksBack ? 'Уточніть, будь ласка' : 'Відповідь готова',
      ChatQuestion() || null => switch (screen.object?.title) {
        final title? => 'Бачу: $title',
        null => 'Відповідаю про програму й облік',
      },
    };
  }
}

/// What the helper may read, and what to keep in mind of its answers.
class _Footer extends ConsumerWidget {
  const _Footer({required this.service, required this.consent});

  final HelperService? service;
  final HelperConsent consent;

  @override
  Widget build(BuildContext context, WidgetRef ref) => Padding(
    padding: const EdgeInsets.fromLTRB(DsSpace.lg, 0, DsSpace.lg, DsSpace.md),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (service case final service?)
          DsCheckboxField.inline(
            key: const Key('helper-data'),
            label: 'Читати дані бази',
            tooltip:
                'Помічник читає базу з вашими правами й нічого не змінює. '
                'Прочитане йде до ${service.provider}. Без дозволу розмова '
                'починається наново',
            value: consent.readsData,
            onChanged: (data) => ref
                .read(helperConsentProvider.notifier)
                .allow(data ? HelperConsent.data : HelperConsent.questions),
          ),
        Text(
          service == null
              ? 'На цьому сервері мовної моделі немає: помічник шукає в '
                    'довідці.'
              : 'Відповідає мовна модель. Важливе звіряйте.',
          style: DsText.captionMuted(context),
        ),
      ],
    ),
  );
}

/// What goes to the provider of the model, before anything does.
class _Consent extends StatefulWidget {
  const _Consent({
    required this.service,
    required this.waiting,
    required this.onAllow,
  });

  final HelperService service;

  /// A question waits for the answer.
  final bool waiting;
  final ValueChanged<HelperConsent> onAllow;

  @override
  State<_Consent> createState() => _ConsentState();
}

class _ConsentState extends State<_Consent> {
  bool _data = false;

  @override
  Widget build(BuildContext context) {
    final provider = widget.service.provider;
    // The words scroll in a low window; the button under them is always in sight.
    final words = SingleChildScrollView(
      padding: const EdgeInsets.all(DsSpace.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const HelperAvatar(size: HelperAvatar.large, greets: true),
          const SizedBox(height: DsSpace.lg),
          Text(
            'Я помічник: пояснюю, як працює програма, і знаходжу в ній '
            'потрібне.',
            style: DsText.strong(context),
          ),
          const SizedBox(height: DsSpace.md),
          Text(
            'Відповіді складає мовна модель ${widget.service.model}. Для цього '
            'ваші запитання, додані до них файли й вид відкритого екрана йдуть '
            'до зовнішнього сервісу $provider.',
          ),
          const SizedBox(height: DsSpace.lg),
          DsCheckboxField.inline(
            key: const Key('helper-consent-data'),
            label: 'Читати дані бази',
            value: _data,
            onChanged: (data) => setState(() => _data = data),
          ),
          const SizedBox(height: DsSpace.xs),
          Text(
            'Тоді помічник бачить відкритий документ і читає звіти, документи й '
            'довідники з вашими правами. Прочитане теж іде до $provider. '
            'Змінити в базі він нічого не може: документ за вашим описом '
            'відкривається незаписаною формою. Дозвіл можна забрати будь-коли '
            'внизу цього вікна.',
            style: DsText.captionMuted(context),
          ),
        ],
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(child: words),
        Padding(
          padding: const EdgeInsets.all(DsSpace.lg),
          child: keyedAction(
            FilledButton(
              key: const Key('helper-begin'),
              onPressed: () => widget.onAllow(
                _data ? HelperConsent.data : HelperConsent.questions,
              ),
              child: Text(
                widget.waiting
                    ? 'Погодитись і запитати'
                    : 'Погодитись і почати',
              ),
            ),
          ),
        ),
      ],
    );
  }
}
