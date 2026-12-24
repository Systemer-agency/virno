import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;
import 'package:oblik/core/ui/async_view/async_view.dart';

import '../../../harness_core/harness.dart';

/// `AsyncView` / `CompactAsync`: loading, error or data.
class AsyncViewHarness extends Harness {
  AsyncViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AsyncViewHarness>(
    'асинхронний блок',
    _isAsync,
    AsyncViewHarness.new,
  );

  static bool _isAsync(Widget w) => w is AsyncView || w is CompactAsync;

  bool get isLoading =>
      has(LoadingHarness.kind) && !has(ErrorPanelHarness.kind);

  bool get hasError => has(ErrorPanelHarness.kind);

  ErrorPanelHarness get error => first(ErrorPanelHarness.kind);
}

/// `LoadingIndicator` / `CompactLoading`: a spinner in its place.
class LoadingHarness extends Harness {
  LoadingHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<LoadingHarness>(
    'завантаження',
    _isLoading,
    LoadingHarness.new,
  );

  static bool _isLoading(Widget w) =>
      w is LoadingIndicator || w is CompactLoading;

  String? get label => switch (element.widget) {
    final LoadingIndicator l => l.label,
    _ => null,
  };
}

/// `EmptyState`: «немає даних» with an optional action.
class EmptyStateHarness extends Harness {
  EmptyStateHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<EmptyStateHarness>(
    'порожній стан',
    _isEmpty,
    EmptyStateHarness.new,
  );

  static bool _isEmpty(Widget w) => w is EmptyState;

  String get message => widgetAs<EmptyState>().message;
  bool get isDense => widgetAs<EmptyState>().dense;

  /// The rectangle of the message.
  Rect get messageRect => tester.getRect(inside(find.text(message)).first);

  /// The pictogram over the message; `null` in a state of one line.
  IconMarkHarness? get mark => maybe(IconMarkHarness.kind);

  /// The action of the empty state, if any.
  ButtonHarness get action => first(ButtonHarness.kind);
}
