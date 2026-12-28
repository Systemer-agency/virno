import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/semantics_id.dart' show keyName;
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';
import 'package:oblik/features/helper/helper_panel/helper_answer.dart';
import 'package:oblik/features/helper/helper_panel/helper_messages.dart';
import 'package:oblik/features/helper/helper_panel/helper_panel.dart';

import '../../../harness_core/harness.dart';
import '../helper_avatar/helper_avatar_harness.dart';

/// `HelperPanel`: the avatar, the conversation, the field and the consent.
class HelperPanelHarness extends Harness {
  HelperPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelperPanelHarness>(
    'панель помічника',
    _isPanel,
    HelperPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is HelperPanel;

  /// The face in the head of the window.
  HelperAvatarHarness get avatar => first(HelperAvatarHarness.kind);
  AvatarMood get mood => avatar.mood;

  /// What the avatar says of itself.
  String get words =>
      byKey(WidgetHarness.kind, const Key('helper-words')).value;

  // ---- the consent

  ButtonHarness get beginButton => _button('helper-begin');
  DsCheckboxHarness get consentData =>
      byKey(DsCheckboxHarness.kind, const Key('helper-consent-data'));

  // ---- the question

  DsMessageFieldHarness get question =>
      byKey(DsMessageFieldHarness.kind, const Key('helper-question'));
  ButtonHarness get sendButton => _button('helper-send');
  ButtonHarness get stopButton => _button('helper-stop');

  /// Types [text] and presses Enter.
  Future<void> ask(String text) async {
    await question.write(text);
    await question.enter();
    await settle();
  }

  // ---- the conversation

  ButtonHarness get closeButton => _button('helper-close');

  /// The card on how to talk to the helper.
  bool get explains =>
      all(WidgetHarness.kind)
          .any((w) => w.element.widget.key == const Key('helper-how'));

  // ---- the files and the speech

  ButtonHarness get attachButton => _button('helper-attach');
  ButtonHarness get voiceButton => _button('helper-voice');

  static final _file = HarnessKind<WidgetHarness>(
    'файл запитання',
    (w) => w is HelperFileName,
    WidgetHarness.new,
  );

  /// The names of the files on the screen.
  List<String> get files => [for (final f in all(_file)) f.texts.first];

  Future<void> removeFile(String name) => where(
    ButtonHarness.kind,
    (b) => b.tooltip == 'Прибрати «$name»',
    what: '«Прибрати»',
  ).tap();

  // ---- the earlier conversations

  ButtonHarness get talksButton => _button('helper-talks');

  static final _talk = HarnessKind<WidgetHarness>(
    'розмова',
    (w) =>
        w is ListTile && (keyName(w.key)?.startsWith('helper-talk-') ?? false),
    WidgetHarness.new,
  );

  /// Each with its line of the time and the length.
  List<List<String>> get talks => [for (final t in all(_talk)) t.texts];

  Future<void> openTalk(int i) => all(_talk).elementAt(i).tap();
  Future<void> removeTalk(int i) => _button('helper-talk-remove-$i').tap();
  ButtonHarness get removeAllButton => _button('helper-talks-remove');

  ButtonHarness get clearButton => _button('helper-clear');
  ButtonHarness get retryButton => _button('helper-retry');
  NoticeBannerHarness get failure =>
      byKey(NoticeBannerHarness.kind, const Key('helper-failure'));
  ButtonHarness get copyButton => where(
    ButtonHarness.kind,
    (b) => b.tooltip == 'Копіювати відповідь',
    what: '«Копіювати відповідь»',
  );

  static final _chip = HarnessKind<WidgetHarness>(
    'запитання',
    (w) => w is ActionChip,
    WidgetHarness.new,
  );

  /// The next steps offered under an answer, as the person reads them.
  List<String> get next => [for (final c in all(_chip)) c.text];

  Future<void> tapNext(String label) =>
      where(_chip, (c) => c.text == label, what: '«$label»').tap();

  // ---- before the first question

  static HarnessKind<WidgetHarness> _tile(String prefix) => HarnessKind(
    'комірка вікна',
    (w) => w is Material && (keyName(w.key)?.startsWith(prefix) ?? false),
    WidgetHarness.new,
  );

  static final _function = _tile('helper-function-');
  static final _task = _tile('helper-task-');

  /// The ready functions by their names.
  List<String> get functions => [for (final f in all(_function)) f.texts.first];

  Future<void> run(String label) async {
    final function = where(
      _function,
      (f) => f.texts.first == label,
      what: '«$label»',
    );
    await function.ensureVisible();
    await function.tap();
  }

  /// The tasks, each with the word of its state.
  List<List<String>> get tasks => [for (final t in all(_task)) t.texts];

  Future<void> openTask(int i) => all(_task).elementAt(i).tap();

  // ---- a document the helper has filled in

  static final _card = HarnessKind<WidgetHarness>(
    'чернетка документа',
    (w) => w is HelperDraftCard,
    WidgetHarness.new,
  );

  /// The texts of the card number [i].
  List<String> draft(int i) => all(_card).elementAt(i - 1).texts;
  int get drafts => all(_card).length;
  ButtonHarness draftButton(int i) => _button('helper-draft-$i');

  // ---- its behaviour

  Future<void> chooseHabit(String id) async {
    await _button('helper-habits').tap();
    await screen.first(ActionMenuHarness.kind).chooseExtra(id);
  }

  /// The links in the answers, as the person reads them.
  List<String> get links => [for (final s in _links) s.text ?? ''];

  Future<void> tapLink(String text) async {
    final span = _links.firstWhere((s) => s.text == text);
    (span.recognizer! as TapGestureRecognizer).onTap!();
    await settle();
  }

  Iterable<TextSpan> get _links {
    final out = <TextSpan>[];
    for (final e in descendantsOf(element)) {
      if (e.widget case RichText(:final text)) {
        text.visitChildren((s) {
          if (s is TextSpan && s.recognizer is TapGestureRecognizer) out.add(s);
          return true;
        });
      }
    }
    return out;
  }

  // ---- the footer

  DsCheckboxHarness get dataSwitch =>
      byKey(DsCheckboxHarness.kind, const Key('helper-data'));

  ButtonHarness _button(String key) => byKey(ButtonHarness.kind, Key(key));
}
