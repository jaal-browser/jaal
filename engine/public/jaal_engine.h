// jaal_engine.h: the only thing that crosses between the jaal engine and the
// app's UI library. Plain C, so the Rust side can use bindgen output and no
// C++, Objective-C or Rust types cross. Rules are in docs/engine.md â€º The C API.
//
// Who exports what:
// - The UI library (jaal_ui.dll, libjaal_ui.dylib) exports
//   `jaal_ui_abi_major` and `jaal_ui_main`.
// - The engine passes `jaal_engine_get_api` to `jaal_ui_main`, so the UI
//   library never links against the engine.
//
// Every call happens on the engine's UI thread, which is the main thread.
// Events are never delivered from inside a call: they are posted and arrive at
// the top of the loop.

#ifndef JAAL_ENGINE_H_
#define JAAL_ENGINE_H_

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Bump the major version for any change an older UI library can't handle.
// The engine refuses a UI library with a different major before any profile
// opens. Minor versions only add calls at the end of the table.
#define JAAL_ENGINE_ABI_MAJOR 1
#define JAAL_ENGINE_ABI_MINOR 22
