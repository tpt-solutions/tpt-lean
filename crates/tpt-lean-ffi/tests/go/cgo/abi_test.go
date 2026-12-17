// SPDX-License-Identifier: MIT OR Apache-2.0

//go:build windows && cgo

package cgo

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"
)

// skipWithoutLibrary skips when Cargo has not built the import library next to the DLL.
func skipWithoutLibrary(t *testing.T) {
	t.Helper()
	_, file, _, _ := runtime.Caller(0)
	lib := filepath.Join(filepath.Dir(file), "..", "..", "..", "..", "..", "target", "debug", "tpt_lean_ffi.dll.lib")
	if _, err := os.Stat(lib); err != nil {
		t.Skipf("skipped: %s not built (run cargo build -p tpt-lean-ffi)", lib)
	}
}

func TestCgoAbiVersion(t *testing.T) {
	skipWithoutLibrary(t)
	if v := AbiVersion(); v != 1 {
		t.Fatalf("abi version %d, want 1", v)
	}
}

func TestCgoFreeAcceptsNull(t *testing.T) {
	skipWithoutLibrary(t)
	FreeNull()
}
