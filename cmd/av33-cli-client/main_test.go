package main

import (
	"testing"

	"av33/internal/tui"
)

func TestSelectServerAcceptsIDNameAndCity(t *testing.T) {
	server := tui.DefaultServers()[0]
	for _, value := range []string{server.ID, server.Name, server.City} {
		selected, err := selectServer(value)
		if err != nil {
			t.Fatalf("selectServer(%q): %v", value, err)
		}
		if selected.ID != server.ID {
			t.Fatalf("selectServer(%q)=%q, want %q", value, selected.ID, server.ID)
		}
	}
}

func TestResolveKeyPriority(t *testing.T) {
	t.Setenv("AV33_KEY", "AV33-ENV")
	if got, err := resolveKey("AV33-FLAG"); err != nil || got != "AV33-FLAG" {
		t.Fatalf("resolveKey flag=%q err=%v", got, err)
	}
	if got, err := resolveKey(""); err != nil || got != "AV33-ENV" {
		t.Fatalf("resolveKey env=%q err=%v", got, err)
	}
}

func TestResolveKeyRequiresConfiguration(t *testing.T) {
	t.Setenv("AV33_KEY", "")
	t.Setenv("AV33_PORTABLE_HOST", "")
	if _, err := resolveKey(""); err == nil {
		t.Fatal("expected missing key error")
	}
}

func TestVersionCommand(t *testing.T) {
	if err := run([]string{"version"}); err != nil {
		t.Fatal(err)
	}
}
