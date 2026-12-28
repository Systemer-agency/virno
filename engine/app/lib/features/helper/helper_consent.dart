import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/providers.dart';
import '../auth/auth_controller.dart';
import 'helper_api.dart';

/// What a person allowed the helper, on this device.
enum HelperConsent {
  /// Not asked yet: nothing goes to the provider of the model.
  none,

  /// The questions and what kind of screen is open.
  questions,

  /// Also the data of the base, read with the rights of the person.
  data;

  bool get talks => this != none;
  bool get readsData => this == data;
}

/// The consent of the person who is signed in, kept in the browser for each
/// server, person and provider of the model: another person at the same computer
/// is asked again, and so is everyone when the questions start going elsewhere.
final helperConsentProvider =
    NotifierProvider<HelperConsentNotifier, HelperConsent>(
      HelperConsentNotifier.new,
    );

class HelperConsentNotifier extends Notifier<HelperConsent> {
  String get _key {
    final person = ref.read(currentUserProvider)?.id ?? '';
    final provider = ref.read(helperServiceProvider)?.provider ?? '';
    return 'helper.consent.$provider.$person@${ref.read(serverUrlProvider)}';
  }

  @override
  HelperConsent build() {
    ref
      ..watch(currentUserProvider.select((u) => u?.id))
      ..watch(helperServiceProvider.select((s) => s?.provider))
      ..watch(serverUrlProvider);
    final saved = ref.watch(keyValueStoreProvider).getString(_key);
    return HelperConsent.values.where((c) => c.name == saved).firstOrNull ??
        HelperConsent.none;
  }

  void allow(HelperConsent consent) {
    state = consent;
    unawaited(ref.read(keyValueStoreProvider).setString(_key, consent.name));
  }
}
