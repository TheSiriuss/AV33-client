package tui

import (
	"bytes"
	"os"
	"path/filepath"
	"runtime"
	"testing"
)

func TestPortableSessionRoundTripsInsideSingleHostFile(t *testing.T) {
	dir := t.TempDir()
	host := filepath.Join(dir, "av33")
	base := []byte("#!/bin/sh\nfake portable payload\n")
	if err := os.WriteFile(host, base, 0o755); err != nil {
		t.Fatal(err)
	}
	t.Setenv("AV33_PORTABLE_HOST", host)

	first := session{
		Key:        "AV33-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA",
		ServerID:   "av33-primary",
		ProtocolID: "vless-reality",
		DeviceID:   "linux_tui_test",
	}
	if err := savePortableSession(first); err != nil {
		t.Fatal(err)
	}
	if got, ok := loadPortableSession(); !ok || got != first {
		t.Fatalf("portable session=%+v ok=%v want %+v", got, ok, first)
	}

	second := first
	second.ServerID = "av33-helsinki"
	second.ProtocolID = "hysteria2"
	if err := savePortableSession(second); err != nil {
		t.Fatal(err)
	}
	if got, ok := loadPortableSession(); !ok || got != second {
		t.Fatalf("updated portable session=%+v ok=%v want %+v", got, ok, second)
	}

	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 1 || entries[0].Name() != "av33" {
		t.Fatalf("portable state left sidecar files: %+v", entries)
	}
	info, err := os.Stat(host)
	if err != nil {
		t.Fatal(err)
	}
	if runtime.GOOS != "windows" && info.Mode().Perm() != 0o755 {
		t.Fatalf("portable mode=%#o want 0755", info.Mode().Perm())
	}
}

func TestPortablePayloadRejectsMalformedLength(t *testing.T) {
	data := append([]byte("binary"), []byte{0xff, 0xff, 0xff, 0x7f}...)
	data = append(data, portableStateMagic...)
	if _, ok := portablePayload(data); ok {
		t.Fatal("malformed portable state footer was accepted")
	}
}

func TestZeroFilePortableStateUpdatesHostWithoutSidecar(t *testing.T) {
	dir := t.TempDir()
	host := filepath.Join(dir, "av33")
	base := []byte("native-elf-placeholder")
	if err := os.WriteFile(host, base, 0o755); err != nil {
		t.Fatal(err)
	}
	t.Setenv("AV33_PORTABLE_HOST", host)
	t.Setenv("AV33_ZERO_FILE_RUNTIME", "1")

	if err := SaveEmbeddedKey("AV33-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF"); err != nil {
		t.Fatal(err)
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 1 || entries[0].Name() != "av33" {
		t.Fatalf("zero-file state created sidecars: %#v", entries)
	}
	if got := EmbeddedKey(); got != "AV33-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF" {
		t.Fatalf("embedded key = %q", got)
	}
	data, err := os.ReadFile(host)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.HasPrefix(data, base) {
		t.Fatal("state update changed the executable body")
	}
}
