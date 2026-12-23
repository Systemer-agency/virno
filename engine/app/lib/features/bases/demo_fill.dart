import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/providers.dart';
import '../../core/session.dart';
import 'bases_api.dart';
import '../../core/ui/error_view/error_view.dart';

/// The filling of demo data in a database with volume (`infobase.demo.extend`,
/// step by step): which database, how far it got and, once finished, how it
/// ended.
class DemoFill {
  const DemoFill({
    required this.baseId,
    required this.baseName,
    required this.seeding,
    this.running = true,
    this.stopping = false,
    this.error,
  });

  final String baseId;
  final String baseName;

  /// The response of the last step.
  final BaseSeeding seeding;

  /// Whether the loop is running; `false` means it ended (complete, stopped or
  /// failed), and the outcome is shown until [DemoFillController.dismiss].
  final bool running;

  /// «Зупинити» was pressed: the operation of the server is cancelled, the
  /// loop ends with the answer that runs.
  final bool stopping;

  /// A description of the failed step (the database keeps the steps before it).
  final String? error;

  DemoFill copyWith({
    BaseSeeding? seeding,
    bool? running,
    bool? stopping,
    String? error,
  }) => DemoFill(
    baseId: baseId,
    baseName: baseName,
    seeding: seeding ?? this.seeding,
    running: running ?? this.running,
    stopping: stopping ?? this.stopping,
    error: error ?? this.error,
  );

  /// The strip's text: the progress while it runs, the outcome afterward.
  String get text {
    if (running) {
      final progress = seeding.progressText;
      return stopping
          ? '$progress — зупиняю після поточного кроку…'
          : 'База «$baseName»: ${_lower(progress)}. Працювати в базі можна '
                'вже зараз';
    }
    if (error case final failed?) {
      return 'Заповнення демо-даних бази «$baseName» перервано: $failed. '
          'Заповнене лишається в базі; продовжити — «Дозаповнити '
          'демо-дані» в «Адміністрування → Ця база»';
    }
    if (seeding.complete) {
      return 'База «$baseName»: ${_lower(seeding.progressText)}';
    }
    return 'Заповнення демо-даних бази «$baseName» зупинено: '
        '${_lower(seeding.progressText)}. Продовжити — «Дозаповнити '
        'демо-дані» в «Адміністрування → Ця база»';
  }

  static String _lower(String s) =>
      s.isEmpty ? s : s[0].toLowerCase() + s.substring(1);
}

/// Fills the months of a demo database with volume in the background. The
/// `infobase.demo.extend` loop belongs to the client, not to the screen that
/// started it, so the accountant can open the database and work in it while its
/// last days are filled (the shell's strip shows the progress,
/// `DemoFillBanner`). Filling is a long server operation: its steps run on the
/// server, each in its own short transaction, so database writes hardly wait. A
/// call reports how far it got within about 10 s, and the steps continue even
/// when nobody asks. Completed days stay in the database whatever happens;
/// «Дозаповнити демо-дані» continues a cancelled filling.
class DemoFillController extends Notifier<DemoFill?> {
  @override
  DemoFill? build() => null;

  /// The API of the running filling, for «Зупинити».
  BasesApi? _api;

  /// Fills database [id] ([name] is for the texts) from [first] until it is
  /// complete, «Зупинити» is pressed or a step fails; returns the last seeding.
  /// Only one database is filled at a time: a second call while a filling runs
  /// returns [first] immediately. When a filling completes, its last month
  /// becomes the working period if the client is still in that database on the
  /// period it had at the start (so an accountant who waited sees the last
  /// month, and one who moved elsewhere is not moved back).
  Future<BaseSeeding> run(
    BasesApi api, {
    required String id,
    required String name,
    required BaseSeeding first,
  }) async {
    if (state?.running ?? false) return first;
    _api = api;
    state = DemoFill(baseId: id, baseName: name, seeding: first);
    final period = ref.read(workingPeriodProvider);
    // The filling belongs to the session that started it: after «Вийти»,
    // another person or another database (a different session token), it stops
    // at its step and leaves no strip. The next user sees neither its progress
    // nor the error of a step without the session («Вхід не виконано»), and its
    // last month does not become their working period. A database reset keeps
    // the session, so the filling it started continues.
    final token = ref.read(sessionTokenProvider);
    final started = token.value;
    bool left() => token.value != started;
    var seeding = first;
    try {
      while (!seeding.complete && !(state?.stopping ?? true)) {
        seeding = await api.demoExtend(id);
        if (left()) break;
        final now = state;
        if (now != null) state = now.copyWith(seeding: seeding);
      }
    } on Object catch (e) {
      if (left()) {
        state = null;
        return seeding;
      }
      final now = state;
      if (now != null) {
        state = now.copyWith(running: false, error: describeError(e));
      }
      // Refreshes «не дозаповнено» in the database list and in «Ця база».
      ref.invalidate(basesRegistryProvider);
      return seeding;
    }
    if (left()) {
      state = null;
      ref.invalidate(basesRegistryProvider);
      return seeding;
    }
    final now = state;
    if (now != null) state = now.copyWith(running: false);
    ref.invalidate(basesRegistryProvider);
    final last = seeding.lastMonth;
    if (seeding.complete &&
        last != null &&
        ref.read(clientBaseIdProvider) == id &&
        ref.read(workingPeriodProvider) == period) {
      await ref.read(workingPeriodProvider.notifier).set(last);
    }
    return seeding;
  }

  /// «Зупинити»: cancels the server operation (the running step finishes); the
  /// database keeps its months.
  Future<void> stop() async {
    final now = state;
    if (now == null || !now.running) return;
    state = now.copyWith(stopping: true);
    final api = _api;
    if (api == null) return;
    try {
      await api.demoExtend(now.baseId, stop: true);
    } on Object catch (e) {
      final after = state;
      if (after != null && after.baseId == now.baseId) {
        state = after.copyWith(error: describeError(e));
      }
    }
  }

  /// «Закрити» of the outcome.
  void dismiss() {
    if (!(state?.running ?? true)) state = null;
  }
}

/// The message shown when a background filling starts for database [name]: a
/// new database, a reset or «Дозаповнити демо-дані».
String demoFillingMessage(String name) =>
    'Демо-дані бази «$name» дозаповнюються у фоні: хід видно у смузі вгорі '
    'вікна, працювати в базі можна вже зараз';

/// The demo data filling that is running or has just ended (`null` if none).
final demoFillProvider = NotifierProvider<DemoFillController, DemoFill?>(
  DemoFillController.new,
);
