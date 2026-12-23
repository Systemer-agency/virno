import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'page_exit.dart';

import '../wire_enum.dart';

/// Web: `pagehide` means the page goes away (closed, reloaded, left, or put
/// into the back-forward cache); `pageshow` with `persisted` means it came back
/// from that cache (`page_exit.dart`).
class BrowserPageExit implements PageExitSource {
  const BrowserPageExit();

  @override
  void Function() watch({
    required void Function() onExit,
    required void Function() onReturn,
  }) {
    final hide = ((web.Event _) => onExit()).toJS;
    final show = ((web.Event event) {
      if (event.isA<web.PageTransitionEvent>() &&
          (event as web.PageTransitionEvent).persisted) {
        onReturn();
      }
    }).toJS;
    web.window
      ..addEventListener('pagehide', hide)
      ..addEventListener('pageshow', show);
    return () {
      web.window
        ..removeEventListener('pagehide', hide)
        ..removeEventListener('pageshow', show);
    };
  }
}

/// `POST`s [body] to [endpoint] with `keepalive`, so the browser finishes the
/// request after the page is gone (`page_exit.dart`). Nobody sees a failure:
/// the server forgets the window after its TTL anyway.
void postOnExit(Uri endpoint, Map<String, String> headers, String body) {
  final init = web.RequestInit(
    method: HttpMethod.post.wire,
    body: body.toJS,
    keepalive: true,
    headers: headers.jsify()! as web.HeadersInit,
  );
  web.window
      .fetch(endpoint.toString().toJS, init)
      .toDart
      .then<void>((_) {}, onError: (Object _) {});
}

/// The HTTP methods the client itself sends (RFC 9110 §9), not a list from the
/// server; each is sent as its Dart name in upper case.
enum HttpMethod {
  post;

  String get wire => upperSnake(name);
}
