import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/json.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/typed_ahead.dart';
import '../api_docs_api.dart';
import '../api_docs_parts.dart';
import '../../../core/ui/actions/app_commands.dart';

/// The «Специфікація (JSON)» tab of a page of «Опис API»: the response of the
/// call the page is built from, as the server returned it, which is what an AI
/// agent or a script reads. Above it are the call itself (copied by «Скопіювати
/// виклик») and one sentence on what the text is.
///
/// The response is a tree filling the whole tab ([JsonTree]): the members of
/// the response and their fields are open, deeper ones closed. Containers open
/// and close with → ← or a click on the arrow; the tree search (Ctrl+F) also
/// finds a name or a value in closed nodes and opens the way to it. The tree is
/// lazy, so even the biggest response (a module with its Method Objects) opens
/// and scrolls without delay; each row describes itself to the semantics tree
/// (the driver reads it).
///
/// Keys: Ctrl+C copies the whole response as indented JSON (the same text the
/// server returned, not just what is open), Ctrl+Shift+C the call, Ctrl+F the
/// search; the tree's own keys work when it has the keyboard.
class ApiSpecView extends ConsumerWidget {
  const ApiSpecView({
    super.key,
    required this.call,
    required this.what,
    required this.note,
  });

  /// The call the page is built from.
  final ApiCall call;

  /// What the answer is: «Специфікація методу у форматі OpenRPC».
  final String what;

  /// One sentence on what the text is and where to look instead.
  final String note;

  /// The name of the tab on every page.
  static const tabLabel = 'Специфікація (JSON)';

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final answer = ref.watch(apiAnswerProvider(call));
    return AsyncView<JsonMap>(
      value: answer,
      onRetry: () => ref.invalidate(apiAnswerProvider(call)),
      data: (json) => _Spec(call: call, what: what, note: note, answer: json),
    );
  }
}

class _Spec extends StatefulWidget {
  const _Spec({
    required this.call,
    required this.what,
    required this.note,
    required this.answer,
  });

  final ApiCall call;
  final String what;
  final String note;
  final JsonMap answer;

  @override
  State<_Spec> createState() => _SpecState();
}

class _SpecState extends State<_Spec> {
  final _tree = GlobalKey<JsonTreeState>();
  late String _text;

  @override
  void initState() {
    super.initState();
    _format();
    HardwareKeyboard.instance.addHandler(_onCtrlF);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_onCtrlF);
    super.dispose();
  }

  /// While the tab is shown, Ctrl+F goes into the tree search, whether the
  /// keyboard is on the tab's buttons, on the tree or still on the tab strip
  /// above it (where a click on «Специфікація (JSON)» leaves it, outside this
  /// widget). It does not under a dialog or another page, while another tab of
  /// the page is shown, or while the keyboard is in a panel of a module or a
  /// field of the top bar (`PageKeyboard`).
  bool _onCtrlF(KeyEvent event) {
    if (event is! KeyDownEvent ||
        !mounted ||
        !JsonTree.searchKey.accepts(event, HardwareKeyboard.instance) ||
        !PageKeyboard.isWithPages(context)) {
      return false;
    }
    final route = ModalRoute.of(context);
    if ((route != null && !route.isCurrent) ||
        !TickerMode.valuesOf(context).enabled) {
      return false;
    }
    final tree = _tree.currentState;
    if (tree == null) return false;
    tree.focusSearch();
    return true;
  }

  @override
  void didUpdateWidget(_Spec oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.answer, widget.answer)) _format();
  }

  void _format() {
    _text = const JsonEncoder.withIndent('  ').convert(widget.answer);
  }

  @override
  Widget build(BuildContext context) {
    final call = widget.call.text;
    final mono = DsText.mono(context);
    return ActionHost(
      actions: [
        AppAction(
          id: 'copySpec',
          label: 'Копіювати',
          icon: DsIcons.copy,
          shortcut: copyShortcut,
          primary: true,
          hint: 'Увесь текст відповіді',
          run: () async {
            await copyApiText(context, _text, 'Специфікацію скопійовано');
            return null;
          },
        ),
        AppAction(
          id: 'copyCall',
          label: 'Скопіювати виклик',
          shortcut: copyCallShortcut,
          hint: call,
          run: () async {
            await copyApiText(context, call, 'Виклик скопійовано: $call');
            return null;
          },
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: DsPage.toolbar,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text.rich(
                  key: const Key('api-spec-call'),
                  TextSpan(
                    children: [
                      TextSpan(text: '${widget.what} — відповідь виклику '),
                      TextSpan(text: call, style: mono),
                    ],
                  ),
                ),
                const SizedBox(height: DsSpace.xs),
                Text(
                  widget.note,
                  key: const Key('api-spec-note'),
                  style: DsText.captionMuted(context),
                ),
                const SizedBox(height: DsSpace.md),
                const ActionButtons(),
              ],
            ),
          ),
          const Divider(height: 1),
          Expanded(
            child: KeyedSubtree(
              key: const Key('api-spec-body'),
              child: JsonTree(key: _tree, id: 'api-spec', value: widget.answer),
            ),
          ),
        ],
      ),
    );
  }
}

/// Ctrl+Shift+C copies the call.
const copyCallShortcut = PrimaryActivator(LogicalKeyboardKey.keyC, shift: true);
