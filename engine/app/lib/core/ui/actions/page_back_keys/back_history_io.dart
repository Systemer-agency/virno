import 'package:flutter/widgets.dart';

import 'back_history.dart';

/// No browser: «назад» is the app's `popRoute` (a build with its own window).
const BackHistory backHistory = _NoHistory();

class _NoHistory extends BackHistory {
  const _NoHistory();

  @override
  bool get browser => false;

  @override
  void push(RouteInformation entry) {}

  @override
  void back() {}
}
