/// Desktop: hands a file or an address to the system's program for it, never
/// through a shell. Windows uses `ShellExecuteW` of shell32, not
/// `cmd /c start`, because `cmd` parses `& | ^ %` in a file name as commands,
/// and `Process.run` quotes an argument only if it contains a space, a tab or
/// `"`. Linux and macOS use `xdg-open` / `open` with the target as a single
/// `execve` argument.
library;

import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

/// Runs [exe] with [args] without a shell; the exit code.
typedef RunProcess = Future<int> Function(String exe, List<String> args);

/// Opens [target] by the association of Windows; `true` on success.
typedef ShellOpen = bool Function(String target);

/// Opens [target] (an absolute path or an address) with the default program
/// of the system; `false` when it could not start.
Future<bool> openWithDefaultApp(String target) => launchTarget(
  target,
  os: Platform.operatingSystem,
  run: _run,
  shellOpen: shellExecuteOpen,
);

/// [openWithDefaultApp] with the system, the process runner and the Windows
/// call supplied (for tests).
Future<bool> launchTarget(
  String target, {
  required String os,
  required RunProcess run,
  required ShellOpen shellOpen,
}) async {
  if (os == 'windows') return shellOpen(target);
  final exe = os == 'macos' ? 'open' : 'xdg-open';
  try {
    return await run(exe, [target]) == 0;
  } on ProcessException {
    return false;
  }
}

Future<int> _run(String exe, List<String> args) async =>
    (await Process.run(exe, args)).exitCode;

typedef _ShellExecuteC = IntPtr Function(
  IntPtr hwnd,
  Pointer<Utf16> operation,
  Pointer<Utf16> file,
  Pointer<Utf16> parameters,
  Pointer<Utf16> directory,
  Int32 show,
);
typedef _ShellExecuteDart = int Function(
  int hwnd,
  Pointer<Utf16> operation,
  Pointer<Utf16> file,
  Pointer<Utf16> parameters,
  Pointer<Utf16> directory,
  int show,
);
typedef _CoInitializeExC = Int32 Function(Pointer<Void> reserved, Uint32 mode);
typedef _CoInitializeExDart = int Function(Pointer<Void> reserved, int mode);
typedef _CoUninitializeC = Void Function();
typedef _CoUninitializeDart = void Function();

const _swShowNormal = 1;
const _coinitApartmentThreaded = 0x2;
const _coinitDisableOle1Dde = 0x4;

/// `ShellExecuteW(NULL, "open", target, NULL, NULL, SW_SHOWNORMAL)` with COM
/// initialized on the calling thread, as the ShellExecute documentation
/// requires (learn.microsoft.com, «ShellExecuteW function», Remarks). A result
/// above 32 means success.
bool shellExecuteOpen(String target) {
  final ole32 = DynamicLibrary.open('ole32.dll');
  final shell32 = DynamicLibrary.open('shell32.dll');
  final coInit = ole32.lookupFunction<_CoInitializeExC, _CoInitializeExDart>(
    'CoInitializeEx',
  );
  final coUninit = ole32.lookupFunction<_CoUninitializeC, _CoUninitializeDart>(
    'CoUninitialize',
  );
  final shellExecute = shell32
      .lookupFunction<_ShellExecuteC, _ShellExecuteDart>('ShellExecuteW');
  // S_OK or S_FALSE (already initialized) must be balanced by
  // CoUninitialize; a thread of another apartment (RPC_E_CHANGED_MODE) is
  // used as it is
  final hr = coInit(nullptr, _coinitApartmentThreaded | _coinitDisableOle1Dde);
  try {
    return using((arena) {
      final result = shellExecute(
        0,
        'open'.toNativeUtf16(allocator: arena),
        target.toNativeUtf16(allocator: arena),
        nullptr,
        nullptr,
        _swShowNormal,
      );
      return result > 32;
    });
  } finally {
    if (hr >= 0) coUninit();
  }
}
