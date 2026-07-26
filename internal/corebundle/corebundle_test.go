package corebundle

import (
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestSingBoxCandidatesIncludeCurrentTarget(t *testing.T) {
	target := "sing-box-" + runtime.GOOS + "-" + runtime.GOARCH
	candidates := SingBoxCandidates()
	if len(candidates) == 0 {
		t.Fatal("expected candidates")
	}
	var found bool
	for _, candidate := range candidates {
		if strings.Contains(candidate, target) {
			found = true
			break
		}
	}
	if !found {
		t.Fatalf("expected candidate for %s, got %#v", target, candidates)
	}
}

func TestSingBoxCandidatesIncludePackageCoreLayout(t *testing.T) {
	name := BinaryName("sing-box")
	candidates := SingBoxCandidates()
	wantSuffix := filepath.Join("cores", name)
	for _, candidate := range candidates {
		if strings.HasSuffix(candidate, wantSuffix) {
			return
		}
	}
	t.Fatalf("expected package core layout candidate ending with %q, got %#v", wantSuffix, candidates)
}

func TestExpandSearchRootsIncludesParentDistLayout(t *testing.T) {
	root := filepath.Join("dist", "bin")
	expanded := expandSearchRoots([]string{root})
	want := filepath.Clean("dist")
	for _, candidate := range expanded {
		if candidate == want {
			return
		}
	}
	t.Fatalf("expected parent %q for %q, got %#v", want, root, expanded)
}

func TestResolveSingBoxExplicitPath(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, BinaryName("sing-box"))
	if err := os.WriteFile(path, []byte("test"), 0o700); err != nil {
		t.Fatal(err)
	}
	got, err := ResolveSingBox(path)
	if err != nil {
		t.Fatal(err)
	}
	if got.Path != path || got.Source != "explicit" {
		t.Fatalf("unexpected result: %+v", got)
	}
}

func TestResolveXrayExplicitPath(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, BinaryName("xray"))
	if err := os.WriteFile(path, []byte("test"), 0o700); err != nil {
		t.Fatal(err)
	}
	got, err := ResolveXray(path)
	if err != nil {
		t.Fatal(err)
	}
	if got.Path != path || got.Source != "explicit" {
		t.Fatalf("unexpected result: %+v", got)
	}
}
