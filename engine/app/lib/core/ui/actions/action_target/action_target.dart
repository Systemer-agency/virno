import 'package:flutter/widgets.dart';

import '../action_host/action_host.dart';

/// [child], a screen's own button (the print button with its menu of forms, an
/// icon), is the visible target of the actions [ids] of the nearest
/// [ActionHost]: `ActionMoreButton` («⋮») does not repeat them, and the rule
/// «every action with a key has a target a finger reaches» counts them as
/// drawn. An action drawn by `ActionButtons` needs no separate target.
class ActionTarget extends StatefulWidget {
  const ActionTarget({super.key, required this.ids, required this.child});

  /// The ids of the actions [child] runs.
  final Set<String> ids;
  final Widget child;

  @override
  State<ActionTarget> createState() => _ActionTargetState();
}

class _ActionTargetState extends State<ActionTarget> {
  ActionHostState? _host;

  @override
  void dispose() {
    _host?.dropTargets(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final host = ActionHost.of(context);
    if (!identical(_host, host)) _host?.dropTargets(this);
    _host = host..showsTargets(this, widget.ids);
    return widget.child;
  }
}
