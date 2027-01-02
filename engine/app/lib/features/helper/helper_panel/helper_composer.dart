import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/ds/ds.dart';
import '../../attachments/attachment_platform.dart';
import '../../attachments/attachments_api.dart' show PickedFile;
import '../../attachments/attachments_panel/attachments_panel.dart'
    show fileChooserProvider;
import '../helper_api.dart';
import '../helper_chat.dart';
import '../helper_device.dart';
import '../helper_files.dart';
import 'helper_messages.dart' show HelperFileName;

/// The place for a question: what is typed or said aloud, the files beside it,
/// and the buttons of both.
class HelperComposer extends ConsumerStatefulWidget {
  const HelperComposer({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.onListens,
  });

  final TextEditingController controller;
  final FocusNode focusNode;

  /// The person has begun to speak, or stopped.
  final ValueChanged<bool> onListens;

  /// How long an example of a question stays in the empty field.
  static const example = Duration(seconds: 4);

  @override
  ConsumerState<HelperComposer> createState() => _HelperComposerState();
}

class _HelperComposerState extends ConsumerState<HelperComposer> {
  static const _examples = [
    'Запитайте про програму чи облік',
    'Хто нам винен?',
    'Видаткова накладна для ТОВ «Приклад»…',
    'Чому документ не проводиться?',
    'Додайте фото рахунку, я його прочитаю',
  ];

  List<HelperFile> _files = const [];
  bool _reads = false;
  bool _drops = false;
  int _example = 0;

  /// What was typed before the person began to speak; `null` when nothing is
  /// listened to.
  String? _before;

  /// The text the speech has put into the field.
  String? _spoken;

  late final HelperVoice? _voice = ref.read(helperVoiceProvider);
  late final Timer _next;
  late final void Function() _stopPaste;

  TextEditingController get _text => widget.controller;

  @override
  void initState() {
    super.initState();
    _text.addListener(_changed);
    _next = Timer.periodic(HelperComposer.example, (_) {
      if (_text.text.isEmpty && !MediaQuery.disableAnimationsOf(context)) {
        setState(() => _example = (_example + 1) % _examples.length);
      }
    });
    _stopPaste = listenToPastedFiles(
      wanted: () => _takesFiles && widget.focusNode.hasFocus,
      onFiles: (files) => unawaited(_add(files)),
    );
  }

  @override
  void dispose() {
    _before = null;
    _voice?.stop();
    _stopPaste();
    _next.cancel();
    _text.removeListener(_changed);
    super.dispose();
  }

  /// Only a language model reads files.
  bool get _takesFiles => mounted && ref.read(helperServiceProvider) != null;

  void _changed() {
    // Typed over what is being said: the hands win.
    if (_before != null && _text.text != _spoken) _hush();
    setState(() {});
  }

  void _send() {
    final chat = ref.read(helperChatProvider.notifier);
    if (ref.read(helperChatProvider).thinking || _reads) return;
    final text = _text.text;
    if (text.trim().isEmpty && _files.isEmpty) return;
    if (chat.refusalOf(_files) case final why?) {
      showSnack(context, why, tone: StatusTone.warning);
      return;
    }
    _hush();
    final files = _files;
    _files = const [];
    _text.clear();
    unawaited(chat.ask(text, files: files));
    widget.focusNode.requestFocus();
  }

  Future<void> _add(List<PickedFile> picked) async {
    if (picked.isEmpty || !mounted) return;
    setState(() => _reads = true);
    final (:files, :problem) = await HelperFiles.add(_files, picked);
    if (!mounted) return;
    setState(() {
      _reads = false;
      _files = files;
    });
    if (problem != null) {
      showSnack(context, problem, tone: StatusTone.warning);
    }
    widget.focusNode.requestFocus();
  }

  Future<void> _choose() async =>
      _add(await ref.read(fileChooserProvider)(HelperFiles.extensions));

  void _listen() {
    final typed = _text.text;
    final before = typed.isEmpty || typed.endsWith(' ') ? typed : '$typed ';
    setState(() {
      _before = before;
      _spoken = typed;
    });
    widget.onListens(true);
    _voice!.start(
      onText: (said) {
        if (!mounted || _before != before) return;
        final text = '$before$said';
        _spoken = text;
        _text.value = TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: text.length),
        );
      },
      onEnd: (problem) {
        if (!mounted) return;
        if (_before == before) _hush();
        if (problem != null) {
          showSnack(context, problem, tone: StatusTone.warning);
        }
      },
    );
    widget.focusNode.requestFocus();
  }

  /// Nothing more of what is said comes into the field.
  void _hush() {
    if (_before == null) return;
    setState(() => _before = _spoken = null);
    _voice?.stop();
    widget.onListens(false);
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    final service = ref.watch(helperServiceProvider);
    final thinks = ref.watch(helperChatProvider.select((c) => c.thinking));
    final listens = _before != null;
    final ready =
        !_reads && (_text.text.trim().isNotEmpty || _files.isNotEmpty);
    return FileDropRegion(
      enabled: service != null,
      onFiles: (files) => unawaited(_add(files)),
      onHover: (over) => setState(() => _drops = over),
      child: ListenableBuilder(
        listenable: widget.focusNode,
        builder: (context, child) => DecoratedBox(
          decoration: BoxDecoration(
            color: _drops
                ? scheme.primaryContainer
                : shape.outlined
                ? scheme.surface
                : scheme.secondaryContainer,
            borderRadius: BorderRadius.circular(shape.radiusCard),
            border: Border.all(
              color: widget.focusNode.hasFocus || _drops
                  ? scheme.onSurface
                  : shape.outlined
                  ? scheme.outline
                  : Colors.transparent,
            ),
          ),
          child: child,
        ),
        child: Padding(
          padding: const EdgeInsets.all(DsSpace.xs),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              if (_files.isNotEmpty || _reads)
                Padding(
                  padding: const EdgeInsets.all(DsSpace.xs),
                  child: Wrap(
                    spacing: DsSpace.xs,
                    runSpacing: DsSpace.xs,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      for (final f in _files)
                        HelperFileName(
                          f.name,
                          onRemove: () => setState(
                            () => _files = [
                              for (final other in _files)
                                if (!identical(other, f)) other,
                            ],
                          ),
                        ),
                      if (_reads)
                        Text(
                          'Готую файл…',
                          style: DsText.captionMuted(context),
                        ),
                    ],
                  ),
                ),
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  DsSpace.md,
                  DsSpace.sm,
                  DsSpace.md,
                  DsSpace.xs,
                ),
                child: DsMessageField(
                  key: const Key('helper-question'),
                  id: 'helper_question',
                  controller: _text,
                  focusNode: widget.focusNode,
                  autofocus: true,
                  frameless: true,
                  hint: listens
                      ? 'Говоріть, я записую…'
                      : service == null
                      ? 'Що знайти в довідці?'
                      : _examples[_example],
                  longest: HelperChat.longestQuestion,
                  onSend: _send,
                ),
              ),
              Row(
                children: [
                  if (service != null)
                    ToolbarIconButton(
                      key: const Key('helper-attach'),
                      icon: DsIcons.attach,
                      tooltip: 'Додати фото чи PDF',
                      onPressed: _reads || _files.length >= HelperFiles.most
                          ? null
                          : () => unawaited(_choose()),
                    ),
                  if (_voice != null)
                    ToolbarIconButton(
                      key: const Key('helper-voice'),
                      icon: listens ? DsIcons.square : DsIcons.mic,
                      color: listens ? scheme.error : null,
                      tooltip: listens
                          ? 'Зупинити диктування'
                          : 'Диктувати. Мовлення розпізнає служба браузера',
                      onPressed: listens ? _voice.stop : _listen,
                    ),
                  Expanded(
                    child: _text.text.isEmpty
                        ? const SizedBox.shrink()
                        : Text(
                            // A keyboard of a phone has its own new line.
                            AppCommands.byInput(
                              context,
                              keys: 'Shift + Enter: новий рядок',
                              touch: '',
                            ),
                            textAlign: TextAlign.end,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: DsText.captionMuted(context),
                          ),
                  ),
                  const SizedBox(width: DsSpace.md),
                  if (thinks)
                    ToolbarIconButton(
                      key: const Key('helper-stop'),
                      icon: DsIcons.square,
                      tooltip: 'Зупинити відповідь',
                      onPressed: ref.read(helperChatProvider.notifier).stop,
                    )
                  else
                    keyedAction(
                      IconButton.filled(
                        key: const Key('helper-send'),
                        tooltip: AppCommands.withKey(
                          context,
                          'Запитати',
                          const SingleActivator(LogicalKeyboardKey.enter),
                        ),
                        onPressed: ready ? _send : null,
                        icon: const Icon(DsIcons.arrowUp),
                      ),
                    ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
