// A browser tab keeps running the web client it loaded: after `ledgerd` is
// replaced with a new version and restarted, the tab goes on polling it with
// the old interface («старий клієнт у вкладці»). Every poll response carries
// the build of the server (`changes.since {build}`). Another build, or the
// first response after the server could not be reached, makes the client
// compare the build with the one it was loaded from and offer to load the new
// client; the same happens when the app comes back to the front (a suspended
// installed web app on iOS). The web client, both a tab and an installed web
// app, reloads itself with «Оновити програму»; the desktop build says to update
// the program.
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/client_update.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// The server does not answer for a while and then answers again.
Future<void> _restart(WidgetTester tester, TestApp app) async {
  app.feed
    ..failure = const RpcException(
      code: RpcErrorCode.network,
      message: 'Немає з\'єднання з сервером',
    )
    ..poll();
  await tester.pump();
  app.feed.failure = null;
  // The pause after the first error is the interval of the poll.
  await tester.pump(const Duration(seconds: 3));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a server of another build after a restart offers a reload', (
    tester,
  ) async {
    final builds = ['0.2.0 abc', '0.2.0 abc', '0.3.0 def'];
    var reloads = 0;
    final rpc = standardRpc();
    final app = await pumpApp(
      tester,
      rpc,
      overrides: [
        serverBuildFetcherProvider.overrideWithValue(
          () async => builds.removeAt(0),
        ),
        pageReloaderProvider.overrideWithValue(() => reloads++),
      ],
    );
    final ClientUpdateBannerHarness update = app.screen.clientUpdate;
    final banner = update.notice;
    expect(banner, isNotShown);

    // The same server restarted: there is nothing to report.
    await _restart(tester, app);
    expect(builds, hasLength(1));
    expect(banner, isNotShown);

    // A new version answers now.
    await _restart(tester, app);
    expect(builds, isEmpty);
    expect(banner, isShown);
    expect(banner, showsTextContaining('нову версію програми'));
    expect(banner, showsTextContaining('натисніть «Оновити програму»'));
    await app.screen.clientUpdate.reload();
    expect(reloads, 1);
  });

  testWidgets('back in front the client asks the build again: a new one '
      'offers a reload', (tester) async {
    final builds = ['0.2.0 abc', '0.2.0 abc', '0.3.0 def'];
    final rpc = standardRpc();
    final app = await pumpApp(
      tester,
      rpc,
      overrides: [
        serverBuildFetcherProvider.overrideWithValue(
          () async => builds.removeAt(0),
        ),
      ],
    );
    final banner = app.screen.clientUpdate.notice;
    expect(builds, hasLength(2));

    // Another window was in front: the same build.
    await app.lifecycle(AppLifecycleState.inactive);
    expect(builds, hasLength(2));
    await app.lifecycle(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(builds, hasLength(1));
    expect(banner, isNotShown);

    // Suspended in the background meanwhile the server was updated.
    await app.lifecycle(AppLifecycleState.inactive);
    await app.lifecycle(AppLifecycleState.hidden);
    await app.lifecycle(AppLifecycleState.paused);
    await app.lifecycle(AppLifecycleState.hidden);
    await app.lifecycle(AppLifecycleState.inactive);
    await app.lifecycle(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(builds, isEmpty);
    expect(banner, isShown);
  });

  testWidgets('the desktop build says to update the program and has no '
      'reload', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(
      tester,
      rpc,
      overrides: [
        clientUpdateKindProvider.overrideWithValue(ClientUpdateKind.install),
        serverBuildFetcherProvider.overrideWithValue(
          () async => '0.13.0 test-build',
        ),
      ],
    );
    final update = app.screen.clientUpdate;
    app.feed.newBuild('0.14.0 newer-build');
    await tester.pumpAndSettle();
    expect(update.notice, isShown);
    expect(update.notice, showsTextContaining('нову версію програми'));
    expect(update.notice, showsTextContaining('закрийте програму'));
    expect(update.notice, isNot(showsTextContaining('Оновити програму')));
    expect(update.reloadButton, isNotShown);
  });

  testWidgets('another build in the poll drops the metadata and offers a '
      'reload of the embedded client', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      overrides: [
        // The server that served the page answers /health with the same build.
        serverBuildFetcherProvider.overrideWithValue(
          () async => '0.13.0 test-build',
        ),
      ],
    );
    final banner = app.screen.clientUpdate.notice;
    expect(banner, isNotShown);
    app.feed.metaHash = 'mh-0.13';
    app.feed.poll();
    await tester.pumpAndSettle();
    final model = rpc.count('meta.model');
    int orgReads() => rpc
        .paramsOf('catalog.list')
        .where((p) => p['type'] == 'organization')
        .length;
    final orgs = orgReads();

    // another build: another metaHash
    app.feed.metaHash = 'mh-0.14';
    app.feed.newBuild('0.14.0 newer-build');
    await tester.pumpAndSettle();
    expect(banner, isShown);
    expect(banner, showsTextContaining('нову версію програми'));
    // The new server's metadata is read again (with ifNoneMatch).
    expect(rpc.count('meta.model'), greaterThan(model));
    expect(orgReads(), greaterThan(orgs));
  });

  testWidgets('without the embedded client nothing is offered', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    app.feed.newBuild('0.14.0 newer-build');
    await tester.pumpAndSettle();
    await _restart(tester, app);
    expect(app.screen.clientUpdate.notice, isNotShown);
  });
}
