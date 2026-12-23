// The test library of the `oblik` client for this package's tests. The
// harnesses and test app of `oblik` live in engine/app/test/, not in its lib/,
// so no `package:oblik/…` import reaches them; this one file imports them by a
// relative path. Their own `package:oblik/…` imports resolve through this
// package's config to the same libraries the module uses, so the shell they
// pump is the shell of this build.
export '../../../../engine/app/test/harness_core/harness.dart';
export '../../../../engine/app/test/support/fake_rpc.dart';
export '../../../../engine/app/test/support/fixtures.dart';
export '../../../../engine/app/test/support/test_app.dart';
