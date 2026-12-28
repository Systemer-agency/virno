import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/compact_window.dart';
import '../../../shell/screen_context.dart';
import '../helper_api.dart';
import '../helper_avatar/helper_avatar.dart';
import '../helper_chat.dart';
import '../helper_consent.dart';
import '../helper_functions.dart';
import '../helper_habits.dart';
import '../helper_screen.dart';
import 'helper_answer.dart';
import 'helper_home.dart';

/// The content of the panel «Помічник»: the avatar with what it is doing, the
/// conversation, and the field for a question. Before the first question it asks
/// what it may send to the provider of the model.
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

  void _send() {
    if (ref.read(helperChatProvider).thinking) return;
    final text = _question.text;
    if (text.trim().isEmpty) return;
    _question.clear();
    _ask(text);
  }

  void _ask(String question) {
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
    if (service != null && !consent.talks) {
      return _Consent(
        service: service,
        waiting: chat.waiting != null,
        onAllow: (consent) {
          unawaited(ref.read(helperChatProvider.notifier).begin(consent));
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) _focus.requestFocus();
          });
        },
      );
    }
    if (ref.watch(helperBeginningProvider) case final beginning?) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        // Once, however many times the panel is built before that.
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
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _Stage(
              mood: _mood(chat, refused: error != null),
              words: _words(chat, refused: error != null),
              about: chat.isEmpty ? screen.object?.title : null,
              large: chat.isEmpty,
              onClear: chat.entries.isEmpty
                  ? null
                  : () {
                      ref.read(helperChatProvider.notifier).clear();
                      _focus.requestFocus();
                    },
            ),
            Expanded(
              child: SingleChildScrollView(
                controller: _scroll,
                padding: const EdgeInsets.all(DsSpace.lg),
                child: chat.isEmpty
                    ? HelperHome(
                        screen: screen,
                        data: service != null && consent.readsData,
                        onRun: (function) {
                          runHelperFunction(ref, function);
                          _focus.requestFocus();
                        },
                      )
                    : _Conversation(
                        chat: chat,
                        lastQuestion: _lastQuestion,
                        onAsk: _ask,
                      ),
              ),
            ),
            if (error != null && !chat.isEmpty)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
                child: _Questions(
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
            // Before the rest of the panel, which the dock gives the order 0: the
            // keyboard comes here when the panel opens.
            FocusTraversalOrder(
              order: const NumericFocusOrder(-1),
              child: _composer(chat),
            ),
            _Footer(service: service, consent: consent),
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
    if (_focus.hasFocus && _question.text.isNotEmpty) {
      return AvatarMood.listening;
    }
    if (refused) return AvatarMood.concerned;
    return switch (chat.last) {
      ChatFailure() => AvatarMood.concerned,
      ChatAnswer() => AvatarMood.pleased,
      ChatQuestion() || null => AvatarMood.calm,
    };
  }

  static String _words(HelperChatState chat, {required bool refused}) {
    if (chat.thinking) return chat.steps.lastOrNull ?? 'Думаю над відповіддю';
    if (refused) return 'Бачу помилку на екрані. Пояснити її?';
    return switch (chat.last) {
      ChatFailure() => 'Відповіді немає',
      ChatAnswer() => 'Відповідь готова',
      ChatQuestion() => 'Чим допомогти?',
      null => '${helperGreeting(DateTime.now())} Чим допомогти?',
    };
  }

  Widget _composer(HelperChatState chat) => Padding(
    padding: const EdgeInsets.fromLTRB(
      DsSpace.lg,
      DsSpace.md,
      DsSpace.lg,
      DsSpace.xs,
    ),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        Expanded(
          child: DsMessageField(
            key: const Key('helper-question'),
            id: 'helper_question',
            controller: _question,
            focusNode: _focus,
            autofocus: true,
            hint: 'Запитайте про програму чи облік',
            longest: HelperChat.longestQuestion,
            onSend: _send,
          ),
        ),
        const SizedBox(width: DsSpace.xs),
        if (chat.thinking)
          ToolbarIconButton(
            key: const Key('helper-stop'),
            icon: DsIcons.square,
            tooltip: 'Зупинити відповідь',
            onPressed: ref.read(helperChatProvider.notifier).stop,
          )
        else
          ToolbarIconButton(
            key: const Key('helper-send'),
            icon: DsIcons.send,
            tooltip: AppCommands.withKey(
              context,
              'Запитати',
              const SingleActivator(LogicalKeyboardKey.enter),
            ),
            onPressed: _question.text.trim().isEmpty ? null : _send,
          ),
      ],
    ),
  );
}

/// The avatar and what it says of itself. The words are read aloud when they
/// change.
class _Stage extends StatelessWidget {
  const _Stage({
    required this.mood,
    required this.words,
    required this.large,
    this.about,
    this.onClear,
  });

  final AvatarMood mood;
  final String words;

  /// The object on the screen the questions are about.
  final String? about;

  /// Nothing is said yet: the avatar has the room and says hello.
  final bool large;
  final VoidCallback? onClear;

  @override
  Widget build(BuildContext context) {
    final clear = onClear;
    final about = this.about;
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        DsSpace.lg,
        DsSpace.lg,
        DsSpace.xs,
        DsSpace.xs,
      ),
      child: Row(
        children: [
          TweenAnimationBuilder(
            tween: Tween<double>(
              end: large ? HelperAvatar.large : HelperAvatar.small,
            ),
            duration: DsMotion.of(context, DsDuration.avatarMood),
            curve: DsMotion.standard,
            builder: (context, size, _) =>
                HelperAvatar(size: size, mood: mood, greets: large),
          ),
          const SizedBox(width: DsSpace.lg),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Semantics(
                  liveRegion: true,
                  child: Text(
                    words,
                    key: const Key('helper-words'),
                    style: DsText.strong(context),
                  ),
                ),
                if (about != null)
                  Text(
                    'Перед вами: $about',
                    style: DsText.captionMuted(context),
                  ),
              ],
            ),
          ),
          if (clear != null)
            ToolbarIconButton(
              key: const Key('helper-clear'),
              icon: DsIcons.add,
              tooltip: 'Нова розмова',
              onPressed: clear,
            ),
          // On a phone the helper is not at the edge of the page.
          if (!CompactWindow.of(context)) const _Habits(),
        ],
      ),
    );
  }
}

/// The menu of the helper: whether it is at the edge of the page and speaks
/// first.
class _Habits extends ConsumerWidget {
  const _Habits();

  void _menu(BuildContext context, WidgetRef ref) {
    final button = context.findRenderObject()! as RenderBox;
    final habits = ref.read(helperHabitsProvider);
    final change = ref.read(helperHabitsProvider.notifier);
    unawaited(
      showEntryMenu(
        context,
        position: button.localToGlobal(button.size.bottomLeft(Offset.zero)),
        entries: [
          ActionMenuEntry(
            id: 'helper_habit_edge',
            label: habits.hidden
                ? 'Показувати біля краю сторінки'
                : 'Не показувати біля краю сторінки',
            icon: habits.hidden ? DsIcons.show : DsIcons.hide,
            onPressed: () => change.hide(hidden: !habits.hidden),
          ),
          if (!habits.hidden)
            ActionMenuEntry(
              id: 'helper_habit_first',
              label: habits.silent
                  ? 'Підказувати першим'
                  : 'Не підказувати першим',
              icon: habits.silent ? DsIcons.idea : DsIcons.pause,
              onPressed: () => change.silence(silent: !habits.silent),
            ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) => Builder(
    builder: (context) => ToolbarIconButton(
      key: const Key('helper-habits'),
      icon: DsIcons.moreVertical,
      tooltip: 'Поведінка помічника',
      onPressed: () => _menu(context, ref),
    ),
  );
}

/// Questions to ask with one press: what the person may want next.
class _Questions extends StatelessWidget {
  const _Questions({required this.questions, required this.onAsk});

  /// Each question under the name of its button.
  final List<({String id, String label, String question})> questions;
  final ValueChanged<String> onAsk;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: DsSpace.md,
    runSpacing: DsSpace.md,
    children: [
      for (final q in questions)
        keyedAction(
          ActionChip(
            key: Key('helper-${q.id}'),
            // A question of the model may be longer than the panel is wide.
            label: Text(q.label, maxLines: 3, softWrap: true),
            onPressed: () => onAsk(q.question),
          ),
        ),
    ],
  );
}

class _Conversation extends ConsumerWidget {
  const _Conversation({
    required this.chat,
    required this.lastQuestion,
    required this.onAsk,
  });

  final HelperChatState chat;
  final GlobalKey lastQuestion;
  final ValueChanged<String> onAsk;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final last = chat.entries.lastIndexWhere((e) => e is ChatQuestion);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (i, entry) in chat.entries.indexed) ...[
          if (i > 0) const SizedBox(height: DsSpace.lg),
          KeyedSubtree(
            key: i == last ? lastQuestion : ValueKey(i),
            child: switch (entry) {
              ChatQuestion() => _Question(entry.text),
              ChatAnswer() => HelperAnswer(entry),
              ChatFailure() => NoticeBanner(
                key: const Key('helper-failure'),
                tone: StatusTone.warning,
                text: entry.text,
                actions: [
                  if (entry.canRetry && i == chat.entries.length - 1)
                    keyedAction(
                      TextButton(
                        key: const Key('helper-retry'),
                        onPressed: () => unawaited(
                          ref.read(helperChatProvider.notifier).retry(),
                        ),
                        child: const Text('Повторити'),
                      ),
                    ),
                ],
              ),
            },
          ),
        ],
        if (chat.last case ChatAnswer(:final next)
            when next.isNotEmpty && !chat.thinking) ...[
          const SizedBox(height: DsSpace.md),
          _Questions(
            questions: [
              for (final (i, q) in next.indexed)
                (id: 'next-$i', label: q, question: q),
            ],
            onAsk: onAsk,
          ),
        ],
      ],
    );
  }
}

/// What the person asked: to the right, on the surface of a field.
class _Question extends StatelessWidget {
  const _Question(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.centerRight,
    child: Padding(
      padding: const EdgeInsets.only(left: DsSpace.xxl),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.surfaceContainerHigh,
          borderRadius: BorderRadius.circular(
            DsShape.of(context).radiusControl,
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: DsSpace.lg,
            vertical: DsSpace.md,
          ),
          child: SelectableText(text, semanticsLabel: text),
        ),
      ),
    ),
  );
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
    return SingleChildScrollView(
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
            'ваші запитання й вид відкритого екрана йдуть до зовнішнього '
            'сервісу $provider.',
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
            'внизу цієї панелі.',
            style: DsText.captionMuted(context),
          ),
          const SizedBox(height: DsSpace.lg),
          keyedAction(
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
        ],
      ),
    );
  }
}
