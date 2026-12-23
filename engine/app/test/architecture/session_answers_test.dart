// Architecture guard for the session of the window: a server response that a
// provider keeps after its readers are gone is kept for the session
// (`FutureProvider.autoDispose` with `keepForSession(ref)`,
// core/session_epoch.dart), not for the window. A provider that is never
// disposed keeps the previous response while it reads anew (`AsyncValue` holds
// it, `AsyncView` shows it), so the next user in the same tab would see the
// figures and drafts of the previous one on «Головна» (the unposted documents),
// even those she has no right to.
//
// The providers that are never disposed are listed below, each with why that is
// allowed: the help and the catalogs of the build (nobody's), the metadata and
// the menu that `reloadClientState` invalidates, and what follows the signed-in
// user. A new one is `autoDispose` (with `keepForSession` when it must outlive
// its screens), or it joins the list with its reason. Only `keepForSession`
// calls `ref.keepAlive()`: a link kept elsewhere would outlive the session.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The `FutureProvider` / `AsyncNotifierProvider` that are never disposed,
/// by name, with why they may be.
const _eternal = <String, String>{
  // The help of the build belongs to no user.
  'helpIndexProvider': 'help of the build',
  'helpDocumentProvider': 'help of the build',
  'helpSearchProvider': 'help of the build',
  'bookIndexProvider': 'help of the build',
  'paletteSynonymsProvider': 'help of the build',
  // The catalog of permissions of the build.
  'permissionTreeProvider': 'catalog of the build',
  'brickPermissionsProvider': 'catalog of the build',
  // The metadata: invalidateMetadata / reloadClientState.
  'systemInfoProvider': 'invalidateBaseMetadata (reloadClientState)',
  // The model of the build is the same for every user and database; a different
  // metaHash in the session reads it again (followMetaHash).
  'metaModelProvider': 'the build; followMetaHash',
  'catalogTypesProvider': 'follows metaModelProvider',
  'documentTypesProvider': 'follows metaModelProvider',
  'reportsMetaProvider': 'follows metaModelProvider',
  'accountsProvider': 'invalidateBaseMetadata (reloadClientState)',
  'subcontoKindsProvider': 'follows metaModelProvider',
  'catalogTypeProvider': 'follows catalogTypesProvider',
  'documentTypeProvider': 'follows documentTypesProvider',
  'reportMetaProvider': 'follows reportsMetaProvider',
  // The database, the menu and the preferences: reloadClientState invalidates
  // them.
  'organizationsProvider': 'reloadClientState',
  'sectionsProvider': 'reloadClientState',
  'menuAccessProvider': 'reloadClientState, asReload (menuShowsOf)',
  'serverPrefsProvider': 'reloadClientState',
  'basesRegistryProvider': 'reloadClientState; the bases of the server',
  'demoTemplatesProvider': 'reloadClientState; the templates of the server',
  'lockDateProvider': 'reloadClientState',
  // Follows the signed-in user.
  'ownAccessProvider': 'watches currentUserProvider',
  // The program on this computer, answered before anyone signs in: the consent
  // of the first start and the number of the latest release.
  'consentStateProvider': 'the server of this computer, of nobody',
  'updateCheckProvider': 'the server of this computer, of nobody',
  // The variants an older client kept in this browser, moved once.
  'paramVariantsMigrationProvider': 'one-time move of the browser store',
};

final _declaration = RegExp(
  r'final\s+(\w+)\s*=\s*(?:FutureProvider|AsyncNotifierProvider)\b(?!\s*\.\s*autoDispose)',
);

final _keepAlive = RegExp(r'\.\s*keepAlive\s*\(');

void main() {
  test('an answer kept beyond its readers is kept for the session, not for '
      'the window', () {
    final found = <String, String>{};
    for (final (path, source) in libSources()) {
      final src = blankCommentsAndStrings(source);
      for (final m in _declaration.allMatches(src)) {
        found[m.group(1)!] = '$path:${lineOf(src, m.start)}';
      }
    }
    expect(found, isNotEmpty);
    final unlisted = [
      for (final e in found.entries)
        if (!_eternal.containsKey(e.key)) '${e.value}: ${e.key}',
    ];
    expect(
      unlisted,
      isEmpty,
      reason:
          'A provider that is never disposed shows the next person the '
          'answer of the previous one while it reads anew: make it '
          'FutureProvider.autoDispose with keepForSession(ref) '
          '(lib/core/session_epoch.dart), or list it here with its reason',
    );
    expect(
      [
        for (final name in _eternal.keys)
          if (!found.containsKey(name)) name,
      ],
      isEmpty,
      reason: 'Remove the entries of the providers that are gone',
    );
  });

  test('only keepForSession keeps an auto-disposed provider alive', () {
    final found = [
      for (final (path, source) in libSources())
        if (path != 'lib/core/session_epoch.dart')
          for (final m in _keepAlive.allMatches(
            blankCommentsAndStrings(source),
          ))
            '$path:${lineOf(source, m.start)}',
    ];
    expect(
      found,
      isEmpty,
      reason:
          'A keepAlive link outlives the session: keepForSession(ref) lets '
          'it go with the next one (lib/core/session_epoch.dart)',
    );
  });

  group('the scanner', () {
    Iterable<String> names(String src) => [
      for (final m in _declaration.allMatches(src)) m.group(1)!,
    ];

    test('finds the providers that are never disposed', () {
      expect(
        names('''
final a = FutureProvider<int>((ref) => 1);
final b =
    FutureProvider.family<int, String>((ref, k) => 1);
final c = AsyncNotifierProvider<N, int>(N.new);
'''),
        ['a', 'b', 'c'],
      );
    });

    test('passes the auto-disposed ones', () {
      expect(
        names('''
final a = FutureProvider.autoDispose<int>((ref) => 1);
final b = FutureProvider.autoDispose
    .family<int, String>((ref, k) => 1);
final c = FutureProvider
    .autoDispose<int>((ref) => 1);
'''),
        isEmpty,
      );
    });
  });
}
