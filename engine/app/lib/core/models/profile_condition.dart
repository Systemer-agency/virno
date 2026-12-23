import '../json.dart';
import 'server_enums.g.dart';

/// A condition on an organization's profile (the server's `Visibility`):
/// `{op: FLAG, name}`, `{op: NOT, of}`, `{op: ALL, of: […]}`,
/// `{op: ANY, of: […]}`. The metadata carry it where a text or a part of a form
/// is meant only for organizations with a certain profile: a field wording
/// (`FieldMeta.wordings`), the applicability of a table part
/// (`TableMeta.applies`).
///
/// For an instance the server has the last word (`fieldStates`). The client
/// evaluates a condition itself only where there is no organization yet: over
/// the draft of the «Нове підприємство» wizard.
sealed class ProfileCondition {
  const ProfileCondition();

  /// Parses a condition. The forms are distinguished by shape: a flag has a
  /// name (`name`), `NOT` holds one condition, `ANY` and `ALL` a list. A flag
  /// from a newer server never holds (its negation does), and neither does a
  /// shape this client does not know.
  factory ProfileCondition.fromJson(JsonMap json) {
    List<ProfileCondition> list(List<Object?> of) => [
      for (final c in of)
        if (c is Map<String, Object?>) ProfileCondition.fromJson(c),
    ];
    return switch (json) {
      {'op': 'NOT', 'of': final Map<String, Object?> of} => ProfileNot(
        ProfileCondition.fromJson(of),
      ),
      {'op': 'ANY', 'of': final List<Object?> of} => ProfileAny(list(of)),
      {'of': final List<Object?> of} => ProfileAll(list(of)),
      {'name': final Object name} => ProfileFlagHolds(ProfileFlag.parse(name)),
      _ => const ProfileFlagHolds(null),
    };
  }

  /// The condition under [key] of a metadata object, `null` when absent.
  static ProfileCondition? optFrom(JsonReader r, String key) =>
      switch (r.optMap(key)) {
        final JsonMap m => ProfileCondition.fromJson(m),
        null => null,
      };

  /// Whether the condition holds for a profile whose flags are [flags].
  bool holds(Set<ProfileFlag> flags);
}

/// A profile flag is set; `null` is a flag this client does not know.
final class ProfileFlagHolds extends ProfileCondition {
  const ProfileFlagHolds(this.flag);

  final ProfileFlag? flag;

  @override
  bool holds(Set<ProfileFlag> flags) => flags.contains(flag);
}

/// The condition [of] is false.
final class ProfileNot extends ProfileCondition {
  const ProfileNot(this.of);

  final ProfileCondition of;

  @override
  bool holds(Set<ProfileFlag> flags) => !of.holds(flags);
}

/// Every condition holds.
final class ProfileAll extends ProfileCondition {
  const ProfileAll(this.of);

  final List<ProfileCondition> of;

  @override
  bool holds(Set<ProfileFlag> flags) => of.every((c) => c.holds(flags));
}

/// At least one condition holds.
final class ProfileAny extends ProfileCondition {
  const ProfileAny(this.of);

  final List<ProfileCondition> of;

  @override
  bool holds(Set<ProfileFlag> flags) => of.any((c) => c.holds(flags));
}

/// A field wording for organizations with a certain profile
/// (`FieldMeta.wordings`): the label and hint they see; `null` keeps the
/// field's own.
class FieldWording {
  const FieldWording({required this.when, this.label, this.hint});

  factory FieldWording.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return FieldWording(
      when: switch (r.optMap('applies')) {
        final JsonMap m => ProfileCondition.fromJson(m),
        null => const ProfileFlagHolds(null),
      },
      label: r.optString('label'),
      hint: r.optString('hint'),
    );
  }

  final ProfileCondition when;
  final String? label;
  final String? hint;
}
