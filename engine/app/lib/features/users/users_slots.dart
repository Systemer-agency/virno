import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import '../../core/ui/actions/app_action.dart';
import 'access_api.dart';
import 'agent_setup_api.dart';
import 'agent_tokens_api.dart';

// The agent token dialogs («Видати токен агента» and «Підключити ШІ-агента»)
// take from the [agentChannel] slot what only a module knows about an agent
// channel. The program itself knows only `POST /rpc`: its address and the
// prompt. A module of a build that serves another channel
// (`server.agentSetup.get`, `channels[]`) adds its part with
// `agentChannel.on('<name>', …)`; the dialogs, not the module, decide where the
// part goes:
//
// | Part                 | Where                                                     |
// |----------------------|-----------------------------------------------------------|
// | `section`            | after «Адреса API», as a separate section                 |
// | `pastesFirst`        | Enter copies its first button, before the prompt          |
// | `promptTitle`        | the title of the prompt section                           |
// | `writeWithoutPrompt` | why a token «Читання і запис» has no prompt               |
//
// A part is shown when the build serves its channel, and also when the server
// did not report its channels (`server.agentSetup.get` failed); the part then
// says why it has nothing to copy. A channel that the build serves but that has
// no part shows nothing.

/// The agent channel parts of the token dialogs, keyed by channel name
/// (`AgentChannel.name`).
const agentChannel = Slot<AgentChannelPart>('users.agentChannel');

/// The dialog that holds a channel part: the keys of its widgets start with
/// [keyPrefix] (`<keyPrefix>-<id>`).
enum AgentTokenDialogKind {
  /// «Видати токен агента».
  issue('agent-token'),

  /// «Підключити ШІ-агента».
  connect('agent-connect');

  const AgentTokenDialogKind(this.keyPrefix);

  final String keyPrefix;
}

/// A button that copies [text] and says «[what] скопійовано», styled like its
/// dialog; its key is `<keyPrefix>-[id]`.
typedef AgentCopyButton = Widget Function({
  required String id,
  required String label,
  required IconData icon,
  required String text,
  required String what,
  bool autofocus,
});

/// What a token dialog passes to a channel part.
final class AgentChannelContext {
  const AgentChannelContext({
    required this.dialog,
    required this.channel,
    required this.setup,
    required this.setupFailure,
    required this.token,
    required this.access,
    required this.copyButton,
    this.autofocus = false,
  });

  final AgentTokenDialogKind dialog;

  /// The name of the part's channel.
  final String channel;

  /// The `server.agentSetup.get` result; `null` if the server did not report it
  /// ([setupFailure] says why, when it can).
  final AgentSetup? setup;

  /// The message of the failed `server.agentSetup.get`; `null` without one.
  final String? setupFailure;

  /// The token just issued, in full.
  final String token;
  final TokenAccess access;

  /// This part holds the first thing to paste ([AgentChannelPart.pastesFirst]
  /// of the first such part in «Підключити ШІ-агента»): its first button takes
  /// the focus, so Enter copies it.
  final bool autofocus;

  final AgentCopyButton copyButton;

  /// The channel's address; `null` if the server did not report it.
  String? get url => setup?.channelUrl(channel);

  /// The key of one of the part's widgets in its dialog: `<keyPrefix>-[id]`.
  Key key(String id) => Key('${dialog.keyPrefix}-$id');

  AgentChannelContext withFocus() => AgentChannelContext(
    dialog: dialog,
    channel: channel,
    setup: setup,
    setupFailure: setupFailure,
    token: token,
    access: access,
    copyButton: copyButton,
    autofocus: true,
  );
}

/// What a module adds to the dialogs of a token for one channel of agents
/// ([agentChannel]).
final class AgentChannelPart {
  const AgentChannelPart({
    required this.section,
    this.pastesFirst,
    this.promptTitle,
    this.writeWithoutPrompt,
  });

  /// Its section after «Адреса API».
  final Widget Function(BuildContext context, AgentChannelContext channel)
  section;

  /// Whether the section has something to paste before the prompt: in
  /// «Підключити ШІ-агента» the first such part gets the focus
  /// ([AgentChannelContext.autofocus]). `null` means never.
  final bool Function(AgentChannelContext channel)? pastesFirst;

  /// Replaces the title «Промпт для агента» of the prompt section (the first
  /// part that has one wins).
  final String? promptTitle;

  /// Why a token «Читання і запис» has no prompt, replacing the program's own
  /// wording (the first part that has one wins).
  final String? writeWithoutPrompt;
}

/// The parts of [modules] that a dialog shows for [setup], with their channel
/// names, in module order: those of the channels the build serves, or every
/// part if the server did not report them ([setup] is `null`).
List<(String, AgentChannelPart)> agentChannelParts(
  ActiveModules modules,
  AgentSetup? setup,
) => [
  for (final (name, part) in modules.byCode(agentChannel))
    if (setup == null || setup.channelUrl(name) != null) (name, part),
];

/// The open version's slot for a role editor on the «Ролі» tab of
/// «Користувачі»: the client of the Enterprise roles module (a package of that
/// edition outside engine/app/) adds `rolesEditor.add(…)`: «Створити»,
/// «Створити на основі», «Відкрити» and the deletion mark, with the role form
/// among its pages. The tab reads the editors and imports none. Without one it
/// is a read-only list of the database's roles: the open program has no role
/// editor, and its server has no role writes.
const rolesEditor = Slot<RolesEditor>('users.rolesEditor');

/// What an editor of the roles adds to the tab «Ролі».
abstract interface class RolesEditor {
  /// The list commands for the role [role] (`null` if no row is selected),
  /// placed before «Історія змін»; [reload] reads the list again.
  List<AppAction> actions(
    BuildContext context,
    WidgetRef ref,
    RoleSummary? role, {
    required VoidCallback reload,
  });
}
