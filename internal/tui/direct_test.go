package tui

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestDirectClientUsesOnlyPublicClientEndpoints(t *testing.T) {
	var joinSeen, accessSeen bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/join":
			joinSeen = true
			_ = json.NewEncoder(w).Encode(JoinData{})
		case "/access":
			accessSeen = true
			_ = json.NewEncoder(w).Encode(map[string]any{"active": true})
		case "/health":
			_ = json.NewEncoder(w).Encode(map[string]any{"ok": true})
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()

	client := NewDirectClient()
	location := Server{Host: "127.0.0.1", AgentURL: server.URL}
	if _, err := client.Join(context.Background(), location, "AV33-TEST", "device-1"); err != nil {
		t.Fatal(err)
	}
	active, _, err := client.checkAccess(context.Background(), server.URL+"/access", "device-1", "token-1", false)
	if err != nil || !active {
		t.Fatalf("access active=%v err=%v", active, err)
	}
	metrics, err := client.Metrics(context.Background(), location)
	if err != nil || !metrics.Up || metrics.PingMS < 1 {
		t.Fatalf("metrics=%+v err=%v", metrics, err)
	}
	if !joinSeen || !accessSeen {
		t.Fatalf("join=%v access=%v", joinSeen, accessSeen)
	}
}
