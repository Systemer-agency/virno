import '../storage/artifact_store.dart';
import '../storage/key_value_store.dart';
import 'portable.dart';

/// A browser page has no folder, so it is never portable.
PortableLookup findPortable() => const NotPortable();

/// Never called in a browser: [findPortable] is never [Portable] there.
Future<(KeyValueStore, ArtifactStore)> openPortableStores(Portable portable) =>
    throw UnsupportedError('Портативного режиму в браузері немає');
