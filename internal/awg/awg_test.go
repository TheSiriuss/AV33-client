package awg

import (
	"strings"
	"testing"
)

func TestGenerateKeyPair(t *testing.T) {
	keys, err := GenerateKeyPair()
	if err != nil {
		t.Fatal(err)
	}
	if keys.PrivateKey == "" || keys.PublicKey == "" || keys.PrivateKey == keys.PublicKey {
		t.Fatalf("bad key pair: %+v", keys)
	}
}

func TestNewPeerAndRenderConfig(t *testing.T) {
	peer, err := NewPeer(1, DefaultSubnet)
	if err != nil {
		t.Fatal(err)
	}
	if peer.Address != "10.66.33.2/24" {
		t.Fatalf("unexpected address: %s", peer.Address)
	}
	config := RenderClientConfig(peer, Server{
		PublicKey: "server-public",
		Endpoint:  "203.0.113.10:51820",
	})
	for _, needle := range []string{"[Interface]", "PrivateKey =", "Address = 10.66.33.2/24", "Jc =", "[Peer]", "Endpoint = 203.0.113.10:51820"} {
		if !strings.Contains(config, needle) {
			t.Fatalf("config missing %q:\n%s", needle, config)
		}
	}
}
