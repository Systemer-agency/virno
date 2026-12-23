import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/notification.dart';
import '../../core/providers.dart';
import '../../core/rpc/change_poller.dart';
import '../../core/ui/ds/ds.dart';
import '../auth/auth_controller.dart';

/// This window's session (`null` without users or before login).
final ownSessionIdProvider = Provider<String?>(
  (ref) => ref.watch(authProvider).session?.id,
);

/// Who has each watched object (a document or a catalog item) open, from
/// polling (`changes.since … presence`). Starts over with every session.
final presenceBookProvider =
    NotifierProvider<PresenceBook, Map<String, List<PresenceUser>>>(
      PresenceBook.new,
    );

class PresenceBook extends Notifier<Map<String, List<PresenceUser>>> {
  @override
  Map<String, List<PresenceUser>> build() {
    // A new session (a login into another database) knows nothing yet.
    ref.watch(ownSessionIdProvider);
    ref.listen(presenceProvider, (_, next) {
      final notice = next.value;
      if (notice == null || notice.object.isEmpty) return;
      final rest = {...state}..remove(notice.object);
      state = notice.users.isEmpty
          ? rest
          : {...rest, notice.object: notice.users};
    });
    return const {};
  }
}

/// The other people (not this session) who have [object] open.
final othersOnProvider = Provider.family<List<PresenceUser>, String>((
  ref,
  object,
) {
  final me = ref.watch(ownSessionIdProvider);
  final users = ref.watch(presenceBookProvider.select((m) => m[object]));
  return [
    for (final u in users ?? const <PresenceUser>[])
      if (u.sessionId == null || u.sessionId != me) u,
  ];
});

/// The presence key of a document (`document:<id>`).
String documentPresence(String id) => 'document:$id';

/// The presence key of a catalog item (`catalog:<id>`).
String catalogPresence(String id) => 'catalog:$id';

/// What this window's forms have open, reported to the server as a single
/// object (`presence.set`). The most recent claim wins (for example, a catalog
/// card opened in a dialog from a document form), and closing it reports the
/// form again. Every claimed object is watched (`changes.since {watch}`), so
/// the forms under a dialog still learn who else has them open. It is a plain
/// object, so widgets can claim and release in `initState` / `dispose`.
class PresenceTracker {
  PresenceTracker(this._poller);

  final ChangePoller _poller;
  final _claims = <PresenceClaim>[];

  /// Claims [object] (`document:<id>`, `catalog:<id>`).
  PresenceClaim claim(String object, {bool editing = false}) {
    final c = PresenceClaim._(this, object, editing);
    _claims.add(c);
    _report();
    return c;
  }

  /// The currently reported object.
  String? get current => _claims.isEmpty ? null : _claims.last.object;

  void _report() {
    final top = _claims.isEmpty ? null : _claims.last;
    _poller
      ..setPresence(top?.object, editing: top?.editing ?? false)
      ..watch([for (final c in _claims) c.object]);
  }
}

/// One form's claim of an object.
class PresenceClaim {
  PresenceClaim._(this._tracker, this.object, this._editing);

  final PresenceTracker _tracker;
  final String object;
  bool _editing;
  bool _released = false;

  bool get editing => _editing;

  /// The form started (or stopped) having unsaved changes.
  void update({required bool editing}) {
    if (_released || editing == _editing) return;
    _editing = editing;
    _tracker._report();
  }

  void release() {
    if (_released) return;
    _released = true;
    _tracker._claims.remove(this);
    _tracker._report();
  }
}

final presenceTrackerProvider = Provider<PresenceTracker>(
  (ref) => PresenceTracker(ref.watch(changePollerProvider)),
);

/// «Також відкрито: Олег Петренко (редагує)» in the header of a document form
/// or a catalog card; it also tells the server that this form has [object] open
/// ([editing]: with unsaved changes).
///
/// When the form has changes and someone else is editing the same object too,
/// the warning «… теж редагує … Хто запише другим, побачить конфлікт версій»
/// with «Зрозуміло» replaces that line. Presence is a hint, never a lock.
/// Nothing is shown while nobody else has the object open, or for a new object
/// ([object] `null`).
class ObjectPresence extends ConsumerStatefulWidget {
  const ObjectPresence({super.key, required this.object, this.editing = false});

  final String? object;
  final bool editing;

  @override
  ConsumerState<ObjectPresence> createState() => _ObjectPresenceState();
}

class _ObjectPresenceState extends ConsumerState<ObjectPresence> {
  late final PresenceTracker _tracker;
  PresenceClaim? _claim;

  /// Sessions whose editing the user acknowledged with «Зрозуміло».
  final _acknowledged = <String>{};

  @override
  void initState() {
    super.initState();
    _tracker = ref.read(presenceTrackerProvider);
    _sync();
  }

  @override
  void didUpdateWidget(ObjectPresence old) {
    super.didUpdateWidget(old);
    if (old.object != widget.object) {
      _claim?.release();
      _claim = null;
      _acknowledged.clear();
      _sync();
    } else if (old.editing != widget.editing) {
      _claim?.update(editing: widget.editing);
    }
  }

  void _sync() {
    final o = widget.object;
    if (o != null) _claim = _tracker.claim(o, editing: widget.editing);
  }

  @override
  void dispose() {
    _claim?.release();
    super.dispose();
  }

  /// The strip appears and disappears smoothly ([DsAppear]) as a colleague
  /// opens the same object or leaves it.
  @override
  Widget build(BuildContext context) => DsAppear(child: _strip(context));

  Widget? _strip(BuildContext context) {
    final object = widget.object;
    if (object == null) return null;
    final others = ref.watch(othersOnProvider(object));
    if (others.isEmpty) return null;
    final what = object.startsWith('document:')
        ? 'цей документ'
        : 'цей елемент';
    final editors = [
      for (final u in others)
        if (u.editing && !_acknowledged.contains(u.sessionId ?? u.name)) u,
    ];
    if (widget.editing && editors.isNotEmpty) {
      final names = editors.map((u) => u.name).toSet().join(', ');
      return NoticeBanner(
        key: const Key('presence-conflict'),
        tone: StatusTone.warning,
        icon: Icons.group_outlined,
        strip: true,
        dense: true,
        text:
            '$names теж ${editors.length > 1 ? 'редагують' : 'редагує'} '
            '$what. Хто запише другим, побачить конфлікт версій',
        actions: [
          TextButton(
            key: const Key('presence-conflict-ok'),
            onPressed: () => setState(() {
              for (final u in editors) {
                _acknowledged.add(u.sessionId ?? u.name);
              }
            }),
            child: const Text('Зрозуміло'),
          ),
        ],
      );
    }
    return NoticeBanner(
      key: const Key('presence-others'),
      tone: StatusTone.info,
      icon: Icons.group_outlined,
      strip: true,
      dense: true,
      text: 'Також відкрито: ${presenceNames(others)}',
    );
  }
}

/// «Олег Петренко (редагує), Анна Коваль»: one name per person.
String presenceNames(List<PresenceUser> users) {
  final byName = <String, bool>{};
  for (final u in users) {
    byName[u.name] = (byName[u.name] ?? false) || u.editing;
  }
  return [
    for (final e in byName.entries) e.value ? '${e.key} (редагує)' : e.key,
  ].join(', ');
}
