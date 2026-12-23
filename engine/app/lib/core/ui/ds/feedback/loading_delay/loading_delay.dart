import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// A loading indicator (a page or block spinner, «…» in place of a value) that
/// appears only when the wait is long: [DsDuration.loadingDelay] after it was
/// built («Стани, банери, статуси», «Поріг завантаження»).
///
/// The database server answers in tens of milliseconds: data that arrive before
/// the threshold replace an empty space immediately, as if they had always been
/// there, so no spinner flashes on every click. Until the threshold, [child] is
/// laid out (it keeps its size, so nothing jumps when it appears) but not
/// painted, takes no taps, is not read by a screen reader and runs no animation
/// (no frames are requested). Past the threshold it simply appears, without a
/// fade: it is a sign that the work goes on, not an animation. The threshold is
/// not motion either, so it also applies with system animations off.
///
/// Typed keys do not depend on it: `LoadingIndicator` keeps what is typed for
/// the page from its first frame, whether it is shown or not.
class DsLoadingDelay extends StatefulWidget {
  const DsLoadingDelay({super.key, required this.child});

  final Widget child;

  @override
  State<DsLoadingDelay> createState() => DsLoadingDelayState();
}

class DsLoadingDelayState extends State<DsLoadingDelay> {
  Timer? _timer;
  bool _shown = false;

  /// Whether the threshold has passed and [DsLoadingDelay.child] is seen.
  bool get isShown => _shown;

  @override
  void initState() {
    super.initState();
    _timer = Timer(DsDuration.loadingDelay, _show);
  }

  void _show() {
    if (mounted) setState(() => _shown = true);
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => TickerMode(
    enabled: _shown,
    child: Visibility(
      visible: _shown,
      maintainSize: true,
      maintainAnimation: true,
      maintainState: true,
      child: widget.child,
    ),
  );
}
