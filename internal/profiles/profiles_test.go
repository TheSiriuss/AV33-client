package profiles

import (
	"strconv"
	"strings"
	"testing"
)

func TestBuildAllReturnsEveryProtocol(t *testing.T) {
	got, err := BuildAll("203.0.113.10:4833", DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 5 {
		t.Fatalf("expected five client profiles, got %d", len(got))
	}
	seen := map[string]bool{}
	for _, profile := range got {
		seen[profile.ID] = true
		if profile.ID == "amneziawg2" {
			if profile.Config["config"] == "" || profile.Config["address"] == "" || profile.Config["public_key"] == "" {
				t.Fatalf("AWG profile must include full per-device config: %+v", profile.Config)
			}
		}
	}
	for _, id := range []string{"vless-reality", "hysteria2", "trojan-anytls-shadowtls", "shadowsocks-2022", "amneziawg2"} {
		if !seen[id] {
			t.Fatalf("missing profile %s", id)
		}
	}
}

func TestBuildAllUsesExpectedURISchemes(t *testing.T) {
	got, err := BuildAll("vpn.example", DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	wantPrefix := map[string]string{
		"vless-reality":           "vless://",
		"hysteria2":               "hysteria2://",
		"trojan-anytls-shadowtls": "trojan://",
		"shadowsocks-2022":        "ss://",
	}
	for _, profile := range got {
		prefix, ok := wantPrefix[profile.ID]
		if !ok {
			continue
		}
		if !strings.HasPrefix(profile.URI, prefix) {
			t.Fatalf("%s URI %q does not start with %q", profile.ID, profile.URI, prefix)
		}
	}
}

func TestBuildAllUsesResilientDefaults(t *testing.T) {
	got, err := BuildAll("vpn.example", DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	for _, profile := range got {
		switch profile.ID {
		case "vless-reality":
			if !strings.Contains(profile.URI, "sni=www.cloudflare.com") {
				t.Fatalf("VLESS REALITY should use the current resilient SNI: %s", profile.URI)
			}
			if profile.Port != 2053 || !strings.Contains(profile.URI, ":2053?") {
				t.Fatalf("VLESS REALITY should default to TCP 2053: %+v", profile)
			}
		case "hysteria2":
			if profile.Port != 8443 || !strings.Contains(profile.URI, ":8443?") {
				t.Fatalf("Hysteria2 should default to UDP 8443: %+v", profile)
			}
		}
	}
}

func TestBuildAllUsesConfiguredPorts(t *testing.T) {
	secrets := DevelopmentSecrets()
	secrets.VLESSPort = "34542"
	secrets.HysteriaPort = "34543"
	secrets.TrojanPort = "34544"
	secrets.ShadowsocksPort = "34545"
	got, err := BuildAll("vpn.example", secrets)
	if err != nil {
		t.Fatal(err)
	}
	wantPorts := map[string]int{
		"vless-reality":           34542,
		"hysteria2":               34543,
		"trojan-anytls-shadowtls": 34544,
		"shadowsocks-2022":        34545,
	}
	for _, profile := range got {
		want, ok := wantPorts[profile.ID]
		if !ok {
			continue
		}
		if profile.Port != want || !strings.Contains(profile.URI, ":"+strconv.Itoa(want)) {
			t.Fatalf("%s did not use configured port %d: %+v", profile.ID, want, profile)
		}
	}
}

func TestBuildAllUsesPerInviteTransport(t *testing.T) {
	got, err := BuildAllForDevice("vpn.example", DevelopmentSecrets(), BuildOptions{Transport: &TransportOptions{
		VLESSPort:           21000,
		VLESSUUID:           "11111111-2222-4333-8444-555555555555",
		HysteriaPort:        21001,
		HysteriaPassword:    "hy-invite",
		TrojanPort:          21002,
		TrojanPassword:      "trojan-invite",
		ShadowsocksPort:     21003,
		ShadowsocksPassword: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
	}})
	if err != nil {
		t.Fatal(err)
	}
	wantPorts := map[string]int{
		"vless-reality":           21000,
		"hysteria2":               21001,
		"trojan-anytls-shadowtls": 21002,
		"shadowsocks-2022":        21003,
	}
	for _, profile := range got {
		if want, ok := wantPorts[profile.ID]; ok && profile.Port != want {
			t.Fatalf("profile %s uses port %d, want %d", profile.ID, profile.Port, want)
		}
	}
}
