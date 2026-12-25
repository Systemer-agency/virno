import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/modules/active_modules.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_corner.dart';
import '../../../features/bases/bases_api.dart';
import '../../../features/bug_report/bug_report_scope.dart';
import '../shell_slots.dart';
import '../top_bar/bar_parts.dart';
import '../top_bar/update_mark/update_mark.dart';

/// The page beside the side panel with the buttons of the shell in its top end
/// corner: the module actions (`shell.topBarAction`, first of all the button of a
/// dock), the mark of a new version, «Повідомити про проблему» (Ctrl+Shift+B) and
/// `⋮`. They lie on the line of the page's title ([PageCorner]), so a wide window
/// has no bar over the page and shows two more rows of a table.
///
/// Without [shown] (a narrow window, where the [TopBar] holds the same buttons)
/// the [child] is alone; it keeps its place in the tree, and its state, when the
/// window changes its width.
class PageTools extends ConsumerStatefulWidget {
  const PageTools({
    super.key,
    required this.child,
    required this.onHelp,
    this.shown = true,
  });

  final Widget child;
  final VoidCallback onHelp;
  final bool shown;

  /// The row of the buttons.
  static const toolsKey = Key('page-tools');

  @override
  ConsumerState<PageTools> createState() => _PageToolsState();
}

class _PageToolsState extends ConsumerState<PageTools> {
  /// The width of the buttons as they are laid out.
  final _width = ValueNotifier<double>(0);

  @override
  void dispose() {
    _width.dispose();
    super.dispose();
  }

  void _measured(double width) {
    if (_width.value == width) return;
    // The buttons are laid out after the page of the same frame: the title bar
    // takes their width in the next one.
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (mounted) _width.value = width;
    });
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.shown) _measured(0);
    return Stack(
      fit: StackFit.expand,
      children: [
        PageCorner(width: _width, child: widget.child),
        if (widget.shown)
          PositionedDirectional(
            key: PageTools.toolsKey,
            top: 0,
            end: 0,
            height: DsPage.titleBarHeight,
            child: _Measured(onWidth: _measured, child: _tools(context)),
          ),
      ],
    );
  }

  Widget _tools(BuildContext context) {
    final actions = ShellContributions.of(ref.watch(activeModulesProvider))
        .actions;
    final orgs = ref.watch(organizationsProvider);
    final hasPeriod =
        !isNoBaseError(orgs.error) && !(orgs.value?.isEmpty ?? false);
    return Padding(
      padding: const EdgeInsetsDirectional.only(
        start: DsSpace.sm,
        end: DsSpace.md,
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final action in actions)
            if (action.dock != null)
              DockButton(action: action)
            else
              ToolbarIconButton(
                key: Key('top-bar-${action.id}'),
                tooltip: AppCommands.withKey(
                  context,
                  action.tooltip,
                  action.shownKey,
                ),
                icon: action.icon,
                onPressed: () => runTopBarAction(context, ref, action),
              ),
          const UpdateMark(),
          BugReportAnchor(
            child: FloatsOverDialogs(
              child: ToolbarIconButton(
                key: const Key('bug-report-button'),
                tooltip: AppCommands.withKey(
                  context,
                  'Повідомити про проблему',
                  BugReportScope.activator,
                ),
                icon: DsIcons.bug,
                onPressed: () => unawaited(openBugReport(context, ref)),
              ),
            ),
          ),
          AppMenuButton(
            hasPeriod: hasPeriod,
            holdsUser: false,
            onHelp: widget.onHelp,
          ),
        ],
      ),
    );
  }
}

/// Tells the width of its [child] after every layout of it.
class _Measured extends SingleChildRenderObjectWidget {
  const _Measured({required this.onWidth, required super.child});

  final ValueChanged<double> onWidth;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderMeasured(onWidth);

  @override
  void updateRenderObject(BuildContext context, _RenderMeasured renderObject) =>
      renderObject.onWidth = onWidth;
}

class _RenderMeasured extends RenderProxyBox {
  _RenderMeasured(this.onWidth);

  ValueChanged<double> onWidth;

  @override
  void performLayout() {
    super.performLayout();
    onWidth(size.width);
  }
}
