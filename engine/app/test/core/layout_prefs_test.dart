// LayoutPrefs: the browser cache `ui.pref.<key>` is shared by every database
// opened in this browser, so once the open database has answered
// `ui.prefs.get`, that answer is the only source (the layout preferences must
// not leak into a database opened outside the current tab).
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui_prefs.dart';

import '../support/fake_rpc.dart';

const _sortKey = 'sort.journal.all';
const _splitKey = 'split.docForm.bottom';

({ProviderContainer container, MemoryKeyValueStore store, FakeRpc rpc}) _setup(
  Map<String, String> cache,
) {
  final rpc = FakeRpc()..onValue('ui.prefs.set', {'ok': true});
  final store = MemoryKeyValueStore(cache);
  final container = ProviderContainer(
    overrides: [
      rpcProvider.overrideWithValue(rpc),
      keyValueStoreProvider.overrideWithValue(store),
    ],
  );
  addTearDown(container.dispose);
  return (container: container, store: store, rpc: rpc);
}

/// Values that another database left in this browser: the journal sorted by
/// «Сума» and the postings panel of documents collapsed.
Map<String, String> _otherBaseCache() => {
  '${LayoutPrefs.cachePrefix}$_sortKey': jsonEncode({
    'key': 'total',
    'asc': false,
  }),
  '${LayoutPrefs.cachePrefix}$_splitKey': jsonEncode({'f': 0.3, 'c': true}),
};

void main() {
  test('the cache prefix is ui.pref.', () {
    expect(LayoutPrefs.cachePrefix, 'ui.pref.');
  });

  test('before the base answered, the browser cache is used (F5)', () {
    final s = _setup(_otherBaseCache());
    final prefs = s.container.read(layoutPrefsProvider.notifier);
    expect(prefs.restoredFromBase, isFalse);
    expect(prefs.get(_sortKey), {'key': 'total', 'asc': false});
    expect(prefs.get(_splitKey), {'f': 0.3, 'c': true});
  });

  test('cache has a key, the base has none → default (null)', () {
    final s = _setup(_otherBaseCache());
    final prefs = s.container.read(layoutPrefsProvider.notifier)
      // All the values of the freshly opened database: no layout keys at all.
      ..restore({'workingPeriod': '2026-10', 'selectedOrg': 'org-1'});
    expect(prefs.restoredFromBase, isTrue);
    expect(prefs.get(_sortKey), isNull);
    expect(prefs.get(_splitKey), isNull);
  });

  test('values of the base win over the cache, the rest is default', () {
    final s = _setup(_otherBaseCache());
    final prefs = s.container.read(layoutPrefsProvider.notifier)
      ..restore({
        _sortKey: {'key': 'date', 'asc': true},
      });
    expect(prefs.get(_sortKey), {'key': 'date', 'asc': true});
    expect(prefs.get(_splitKey), isNull);
    // The cache follows the database.
    expect(
      s.store.getString('${LayoutPrefs.cachePrefix}$_sortKey'),
      jsonEncode({'key': 'date', 'asc': true}),
    );
    // Restored values are not written back.
    expect(s.rpc.count('ui.prefs.set'), 0);
  });

  test('stale cache entries read before the base answered are dropped', () {
    final s = _setup(_otherBaseCache());
    final prefs = s.container.read(layoutPrefsProvider.notifier);
    // A widget built before `ui.prefs.get` answered read the cache.
    expect(prefs.get(_splitKey), isNotNull);
    prefs.restore(const {});
    expect(prefs.get(_splitKey), isNull);
    // The next start (F5) does not pick up the other database's value again.
    expect(s.store.getString('${LayoutPrefs.cachePrefix}$_splitKey'), isNull);
  });

  test('values set after the restore are kept and cached', () {
    final s = _setup(const {});
    final prefs = s.container.read(layoutPrefsProvider.notifier)
      ..restore(const {})
      ..set(_splitKey, {'f': 0.4, 'c': false});
    expect(prefs.get(_splitKey), {'f': 0.4, 'c': false});
    expect(
      s.store.getString('${LayoutPrefs.cachePrefix}$_splitKey'),
      isNotNull,
    );
    expect(s.rpc.count('ui.prefs.set'), 1);
  });

  test('switching the base (invalidate) starts over with the cache', () {
    final s = _setup(_otherBaseCache());
    s.container.read(layoutPrefsProvider.notifier).restore(const {});
    s.container.invalidate(layoutPrefsProvider);
    final prefs = s.container.read(layoutPrefsProvider.notifier);
    expect(prefs.restoredFromBase, isFalse);
    // `_sortKey` was never read before the restore, so it is still cached.
    expect(prefs.get(_sortKey), {'key': 'total', 'asc': false});
  });
}
