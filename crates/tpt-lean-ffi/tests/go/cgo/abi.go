// SPDX-License-Identifier: MIT OR Apache-2.0

//go:build windows && cgo

// Calls into the tpt-lean C ABI through cgo. The library is linked through the import library that
// Cargo writes next to the DLL (tpt_lean_ffi.dll.lib). Building this package needs a C compiler
// that can link that library, such as MinGW gcc; without cgo the package is excluded.
//
// Run with (the path to the import library is given to the linker; the directory has no spaces
// in CI, and locally the quoted form below works):
//
//	cargo build -p tpt-lean-ffi
//	cd crates/tpt-lean-ffi/tests/go
//	CGO_ENABLED=1 CGO_LDFLAGS="<abs path>/target/debug/tpt_lean_ffi.dll.lib" go test ./cgo/
package cgo

/*
#include <stdint.h>
#include <stdlib.h>
#include "../../../include/tpt_lean.h"
*/
import "C"

// AbiVersion returns tptl_abi_version() through cgo.
func AbiVersion() uint32 {
	return uint32(C.tptl_abi_version())
}

// FreeNull calls the three free functions with NULL, which the C header says must be accepted.
func FreeNull() {
	C.tptl_context_free(nil)
	C.tptl_index_free(nil)
	C.tptl_string_free(nil)
}
