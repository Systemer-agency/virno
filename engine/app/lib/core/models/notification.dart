import '../json.dart';
import 'server_enums.g.dart';

/// Who made a change (`changes.since … changes[].by`).
class ChangeAuthor {
  const ChangeAuthor({required this.name, this.userId, this.sessionId});

  factory ChangeAuthor.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ChangeAuthor(
      userId: r.optString('userId') ?? r.optString('id'),
      name: r.stringOr('name', ''),
      sessionId: r.optString('sessionId'),
    );
  }

  final String? userId;
  final String name;
  final String? sessionId;

  @override
  String toString() => name;
}

/// One change from the database's change feed (`changes.since`):
/// `{"entity":"DOCUMENT","id":"…","action":"POSTED","by":{…}}`; entity `"*"`
/// means the whole database (the poller creates it for a reset feed).
class ChangeNotification {
  const ChangeNotification({
    required this.entity,
    this.id,
    this.action = '',
    this.by,
  });

  factory ChangeNotification.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final by = r.optMap('by');
    return ChangeNotification(
      entity: r.stringOr('entity', ''),
      id: r.optString('id'),
      action: r.stringOr('action', ''),
      by: by == null ? null : ChangeAuthor.fromJson(by),
    );
  }

  final String entity;
  final String? id;
  final String action;

  /// The user whose call made the change (`null` if it has no author).
  final ChangeAuthor? by;

  /// The core's kind of the object, or `null` for a module's own kind and `*`.
  AuditEntity? get kind => AuditEntity.parse(entity);

  bool get isDocument => kind == AuditEntity.document;
  bool get isCatalog => kind == AuditEntity.catalog;

  /// An organization's card or something belonging to it changed: its profile
  /// or its analytics rules (`SET_ANALYTICS_RULES`). [id] is the organization.
  bool get isOrganization => kind == AuditEntity.organization;

  /// Roles or their users changed (`{entity: "ACCESS", id: "roles"}`), so what
  /// the server shows and allows may now differ, for this user too: the menu,
  /// the lists and their `availableActions` are reloaded ([reloadOnChanges]).
  bool get isAccess => kind == AuditEntity.access;

  /// Whether the change may alter what the books say about a past month, above
  /// all the state of its closing (`closing.month.list`: «Закритий» or
  /// «Потребує перезакриття»). A closing depends on more than documents: the
  /// entries and the registers, periodic records (exchange rates, the
  /// accounting policy, the Дія Сіті status), norms, the organization's card
  /// and module tables (`engine/src/accounting/closing/fingerprint.rs`), and
  /// modules add their own change kinds (`INVENTORY_COSTING`). So every change
  /// counts except the kinds known to leave the books alone ([_outsideBooks]).
  /// A list of the kinds that do count could miss one, such as the exchange
  /// rates, and «Закриття» would then show a month as «Закритий» that the
  /// server already considers stale. A provider that follows the books would
  /// rather do one needless read than show a stale state.
  bool get mayChangeBooks =>
      entity != 'SESSION' && !_outsideBooks.contains(kind);

  /// The change kinds that never alter the books: user sessions (sign-in,
  /// sign-out), the users themselves, files attached to an object, interface
  /// preferences (`ui.prefs.set`: a table sort, a panel width, a journal
  /// filter, recently opened documents; the most frequent change in the feed,
  /// made by every user) and saved report variants. If any of them counted,
  /// every window on the database would reload the closing year, and a closing
  /// preview would be dropped just because its table was sorted.
  static const _outsideBooks = {
    AuditEntity.user,
    AuditEntity.attachment,
    AuditEntity.uiPrefs,
    AuditEntity.reportVariant,
  };

  @override
  String toString() => 'ChangeNotification($entity, $id, $action, $by)';
}

/// Why the session of this client ended: 1007 `{kind: sessionEnded, reason,
/// by?}` of its next call (the poll of `changes.since` is one), as the
/// login screen tells it.
class SessionNotice {
  const SessionNotice({required this.kind, this.reason, this.byName});

  factory SessionNotice.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final by = r.optMap('by');
    return SessionNotice(
      kind: r.stringOr('kind', ''),
      reason: r.optString('reason'),
      byName: by == null ? null : JsonReader(by).optString('name'),
    );
  }

  final String kind;

  /// `ENDED_BY`, `USER_DISABLED`, `PASSWORD_CHANGED`, `IDLE`, `BASE_RESET`,
  /// `BASE_RESTORE`, `BASE_DELETE`, `LOGOUT`.
  final String? reason;
  final String? byName;

  /// What the login screen says after the session ended.
  String get message {
    final who = byName;
    return switch (SessionEndReason.parse(reason)) {
      SessionEndReason.endedBy when who != null && who.isNotEmpty =>
        'Ваш сеанс завершив(-ла) $who',
      SessionEndReason.endedBy => 'Ваш сеанс завершив інший користувач',
      SessionEndReason.userDisabled => 'Вашого користувача вимкнено',
      // The password was changed in another tab or on another computer.
      SessionEndReason.passwordChanged =>
        'Пароль змінено. Увійдіть з новим паролем',
      SessionEndReason.idle => 'Сеанс завершено через тривалу неактивність',
      SessionEndReason.baseReset => 'Базу скинуто: увійдіть знову',
      SessionEndReason.baseRestore || SessionEndReason.baseAdopted =>
        'Базу відновлено з резервної копії: увійдіть знову',
      SessionEndReason.baseDelete => 'Базу видалено',
      SessionEndReason.logout ||
      SessionEndReason.baseChanged ||
      SessionEndReason.accessChanged ||
      SessionEndReason.tokenRevoked ||
      SessionEndReason.tokenExpired ||
      SessionEndReason.tokenStale ||
      null => 'Сеанс завершено',
    };
  }
}

/// One user of a `presence` entry of `changes.since`.
class PresenceUser {
  const PresenceUser({
    required this.name,
    this.sessionId,
    this.userId,
    this.mode = 'view',
    this.since,
  });

  factory PresenceUser.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PresenceUser(
      name: r.stringOr('name', ''),
      sessionId: r.optString('sessionId'),
      userId: r.optString('userId'),
      mode: r.stringOr('mode', 'view'),
      since: r.optString('since'),
    );
  }

  final String name;
  final String? sessionId;
  final String? userId;

  /// `view` or `edit`.
  final String mode;
  final String? since;

  bool get editing => mode == 'edit';
}

/// `changes.since … presence[]`: `{object, users}`.
class PresenceNotice {
  const PresenceNotice({required this.object, required this.users});

  factory PresenceNotice.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PresenceNotice(
      object: r.stringOr('object', ''),
      users: [for (final u in r.mapList('users')) PresenceUser.fromJson(u)],
    );
  }

  /// `document:<id>` or `catalog:<id>`.
  final String object;
  final List<PresenceUser> users;
}
