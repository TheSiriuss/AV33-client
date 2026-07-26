package main

import (
	"os"
	"path/filepath"
	"testing"
)

func TestConfigurePortableRuntimeUsesOnlyEphemeralTree(t *testing.T) {
	root := filepath.Join(t.TempDir(), "portable")
	selfDelete := filepath.Join(root, "av33-tui")
	if err := os.MkdirAll(root, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(selfDelete, []byte("test"), 0o700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("AV33_PORTABLE_ROOT", root)
	t.Setenv("AV33_PORTABLE_SELF_DELETE", selfDelete)

	cleanup := configurePortableRuntime()
	if _, err := os.Stat(selfDelete); !os.IsNotExist(err) {
		t.Fatalf("extracted launcher was not unlinked: %v", err)
	}
	for _, variable := range []string{"AV33_TUI_STATE", "AV33_LOCAL_STATE", "AV33_RUNTIME_DIR", "AV33_LOG_DIR", "TMPDIR"} {
		value := os.Getenv(variable)
		if value == "" || !filepath.IsAbs(value) || filepath.Clean(value) == filepath.Clean(root) {
			t.Fatalf("%s was not configured below portable root: %q", variable, value)
		}
		if rel, err := filepath.Rel(root, value); err != nil || rel == ".." || filepath.IsAbs(rel) {
			t.Fatalf("%s escaped portable root: %q", variable, value)
		}
	}

	cleanup()
	if _, err := os.Stat(root); !os.IsNotExist(err) {
		t.Fatalf("portable runtime tree survived cleanup: %v", err)
	}
}
