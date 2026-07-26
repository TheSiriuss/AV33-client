package tui

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
)

type stubAPI struct{}

func (stubAPI) Join(context.Context, Server, string, string) (JoinData, error) {
	return JoinData{}, nil
}
func (stubAPI) Start(context.Context, Server, Profile, string, string) (ClientStatus, error) {
	return ClientStatus{Running: true}, nil
}
func (stubAPI) Stop(context.Context) (ClientStatus, error) { return ClientStatus{}, nil }
func (stubAPI) Status(context.Context) (ClientStatus, error) {
	return ClientStatus{}, nil
}
func (stubAPI) Logs(context.Context) (ClientLogs, error) { return ClientLogs{}, nil }
func (stubAPI) Metrics(context.Context, Server) (ServerMetrics, error) {
	return ServerMetrics{}, nil
}

func TestPreviewFitsWideTerminal(t *testing.T) {
	view := PreviewModel(118, 36).View().Content
	if height := lipgloss.Height(view); height > 36 {
		t.Fatalf("preview height=%d exceeds terminal", height)
	}
	for index, line := range strings.Split(view, "\n") {
		if width := lipgloss.Width(line); width > 118 {
			t.Fatalf("line %d width=%d exceeds terminal:\n%s", index+1, width, line)
		}
	}
	for _, expected := range []string{"AV33", "LOCATIONS", "PROTOCOLS", "CONNECTION", "VLESS REALITY", "Disconnected", "42 ms"} {
		if !strings.Contains(view, expected) {
			t.Fatalf("preview missing %q", expected)
		}
	}
	if !strings.Contains(view, "AV33-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX") {
		t.Fatal("wide preview does not show the complete invite key")
	}
}

func TestPreviewFitsCompactTerminal(t *testing.T) {
	model := PreviewModel(82, 32)
	model.Update(tea.WindowSizeMsg{Width: 82, Height: 32})
	view := model.View().Content
	if height := lipgloss.Height(view); height > 32 {
		t.Fatalf("compact preview height=%d exceeds terminal", height)
	}
	for index, line := range strings.Split(view, "\n") {
		if width := lipgloss.Width(line); width > 82 {
			t.Fatalf("line %d width=%d exceeds compact terminal", index+1, width)
		}
	}
	if !strings.Contains(view, "AV33-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX") {
		t.Fatal("compact preview does not show the complete invite key")
	}
}

func TestInviteKeyIsNeverTruncatedAtIntermediateTerminalWidths(t *testing.T) {
	const key = "AV33-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
	for width := 88; width <= 102; width++ {
		model := PreviewModel(width, 34)
		updated, _ := model.Update(tea.WindowSizeMsg{Width: width, Height: 34})
		view := updated.(Model).View().Content

		if !strings.Contains(view, key) {
			t.Fatalf("width %d does not show the complete invite key", width)
		}
		for index, line := range strings.Split(view, "\n") {
			if lineWidth := lipgloss.Width(line); lineWidth > width {
				t.Fatalf("width %d line %d rendered at %d columns", width, index+1, lineWidth)
			}
		}
	}
}

func TestLockedInviteFieldNeverUsesEllipsis(t *testing.T) {
	const raw = "AAAABBBBCCCCDDDDEEEEFFFF"
	for bodyLength := 1; bodyLength <= len(raw); bodyLength++ {
		model := NewModel(stubAPI{}, filepath.Join(t.TempDir(), "state.json"))
		model.width = 58
		model.height = 24
		model.setInviteKey(raw[:bodyLength])
		model.focus = focusServers

		view := model.View().Content
		formatted := formatInviteKey(raw[:bodyLength])
		if !strings.Contains(view, formatted) {
			t.Fatalf("body length %d does not show complete key %q:\n%s", bodyLength, formatted, view)
		}
		if strings.Contains(view, formatted[:minInt(len(formatted), 5)]+"...") {
			t.Fatalf("body length %d rendered an ellipsis:\n%s", bodyLength, view)
		}
	}
}

func TestPanelAndInputFramesAreExactWidth(t *testing.T) {
	model := PreviewModel(118, 36)
	panel := model.panel("TEST", "one\ntwo", 34, 10, true)
	for index, line := range strings.Split(panel, "\n") {
		if width := lipgloss.Width(line); width != 34 {
			t.Fatalf("panel line %d width=%d, want 34", index+1, width)
		}
	}
	if strings.Contains(panel, "┼┼") {
		t.Fatal("panel separator repeats intersection characters")
	}

	field := framedField("AV33-AAAA", 38, true)
	for index, line := range strings.Split(field, "\n") {
		if width := lipgloss.Width(line); width != 38 {
			t.Fatalf("field line %d width=%d, want 38", index+1, width)
		}
	}

	centered := centerBlock("short\nlonger line", 20)
	for index, line := range strings.Split(centered, "\n") {
		if width := lipgloss.Width(line); width != 20 {
			t.Fatalf("centered line %d width=%d, want 20", index+1, width)
		}
	}
}

func TestLockedScreenOnlyShowsUnlockFlow(t *testing.T) {
	model := NewModel(stubAPI{}, filepath.Join(t.TempDir(), "state.json"))
	model.width = 118
	model.height = 36
	view := model.View().Content
	for _, expected := range []string{"Enter invite key", "Press Enter to unlock", "ACCESS"} {
		if !strings.Contains(view, expected) {
			t.Fatalf("locked view missing %q", expected)
		}
	}
	for _, unexpected := range []string{"LOCATIONS", "PROTOCOLS", "CONNECTION"} {
		if strings.Contains(view, unexpected) {
			t.Fatalf("locked view unexpectedly contains %q", unexpected)
		}
	}
}

func TestWorkspaceFocusSkipsHiddenKeyField(t *testing.T) {
	if got := nextWorkspaceFocus(focusServers, 1); got != focusProtocols {
		t.Fatalf("servers -> %v, want protocols", got)
	}
	if got := nextWorkspaceFocus(focusProtocols, 1); got != focusActions {
		t.Fatalf("protocols -> %v, want actions", got)
	}
	if got := nextWorkspaceFocus(focusActions, 1); got != focusServers {
		t.Fatalf("actions -> %v, want servers", got)
	}
}

func TestPortableDeviceIdentityIsStableWithoutPersistentState(t *testing.T) {
	t.Setenv("AV33_PORTABLE_ROOT", t.TempDir())
	first := newDeviceID()
	second := newDeviceID()
	if first != second {
		t.Fatalf("portable device identity changed: %q != %q", first, second)
	}
	if !strings.HasPrefix(first, "linux_tui_") {
		t.Fatalf("unexpected portable device identity: %q", first)
	}
}

func TestJoinLoadsEnabledProfilesAndPersists(t *testing.T) {
	statePath := filepath.Join(t.TempDir(), "tui.json")
	model := NewModel(stubAPI{}, statePath)
	model.keyInput.SetValue("AV33-TEST")
	enabled := true
	disabled := false
	data := JoinData{Profiles: []Profile{
		{ID: "vless-reality", Name: "VLESS REALITY", Enabled: &enabled},
		{ID: "amneziawg2", Name: "AmneziaWG 2", Enabled: &disabled},
	}}
	updated, _ := model.Update(joinResult{results: map[string]JoinData{"av33-primary": data}})
	got := updated.(Model)
	if len(got.profiles) != 1 || got.profiles[0].ID != "vless-reality" {
		t.Fatalf("unexpected profiles: %+v", got.profiles)
	}
	stored := loadSession(statePath)
	if stored.Key != "AV33-TEST" || stored.ServerID != "av33-primary" {
		t.Fatalf("unexpected saved session: %+v", stored)
	}
}

func TestInviteKeyFormattingAddsHyphens(t *testing.T) {
	got := formatInviteKey("av33aaaaaaaaaaaaaaaaaaaaaaaa")
	want := "AV33-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA"
	if got != want {
		t.Fatalf("formatInviteKey()=%q want %q", got, want)
	}
	if !isCompleteInviteKey("aaaaaaaaaaaaaaaaaaaaaaaa") {
		t.Fatal("plain 24-symbol key body should be complete")
	}
}

func TestInviteKeyInputRejectsManualHyphen(t *testing.T) {
	model := NewModel(stubAPI{}, filepath.Join(t.TempDir(), "tui.json"))
	model.keyInput.SetValue("AV33-AAAA")

	updated, _ := model.Update(tea.KeyPressMsg(tea.Key{Text: "-", Code: '-'}))
	got := updated.(Model)

	if got.keyInput.Value() != "AV33-AAAA" {
		t.Fatalf("manual hyphen changed input to %q", got.keyInput.Value())
	}
}

func TestInviteKeyPasteStripsManualHyphens(t *testing.T) {
	model := NewModel(stubAPI{}, filepath.Join(t.TempDir(), "tui.json"))

	updated, _ := model.Update(tea.PasteMsg{Content: "av33-aaaa-aaaa-aaaa-aaaa-aaaa-aaaa"})
	got := updated.(Model)

	want := "AV33-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA"
	if got.keyInput.Value() != want {
		t.Fatalf("pasted key=%q want %q", got.keyInput.Value(), want)
	}
}

func TestInviteKeyBackspaceDeletesCharactersAcrossAutomaticHyphens(t *testing.T) {
	model := NewModel(stubAPI{}, filepath.Join(t.TempDir(), "tui.json"))
	model.setInviteKey("AV33-AAAA-AAAA")

	for range 8 {
		updated, _ := model.Update(tea.KeyPressMsg{Code: tea.KeyBackspace})
		model = updated.(Model)
	}
	if got := model.keyInput.Value(); got != "" {
		t.Fatalf("repeated backspace left %q, want empty input", got)
	}
}

func TestInviteKeyBackspaceAtAutomaticHyphenDeletesPreviousSymbol(t *testing.T) {
	model := NewModel(stubAPI{}, filepath.Join(t.TempDir(), "tui.json"))
	model.setInviteKey("AV33-ABCDE")
	model.keyInput.SetCursor(len("AV33-ABCD-"))

	updated, _ := model.Update(tea.KeyPressMsg{Code: tea.KeyBackspace})
	got := updated.(Model)

	if value := got.keyInput.Value(); value != "AV33-ABCE" {
		t.Fatalf("backspace at separator produced %q, want AV33-ABCE", value)
	}
}

func TestInviteKeyCtrlVPastesClipboardContents(t *testing.T) {
	original := readClipboard
	readClipboard = func() (string, error) {
		return "\r\nav33-aaaa-aaaa-aaaa-aaaa-aaaa-aaaa\n", nil
	}
	t.Cleanup(func() { readClipboard = original })

	model := NewModel(stubAPI{}, filepath.Join(t.TempDir(), "tui.json"))
	updated, command := model.Update(tea.KeyPressMsg{Code: 'v', Mod: tea.ModCtrl})
	if command == nil {
		t.Fatal("ctrl+v did not request clipboard contents")
	}
	updated, _ = updated.(Model).Update(command())
	got := updated.(Model)

	want := "AV33-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA"
	if got.keyInput.Value() != want {
		t.Fatalf("ctrl+v pasted %q, want %q", got.keyInput.Value(), want)
	}
}

func TestHTTPClientJoinAndStartPayloads(t *testing.T) {
	var joinSeen, startSeen bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/agent/join":
			joinSeen = r.URL.Query().Get("agent_url") == "http://vpn.example:4833"
			_ = json.NewEncoder(w).Encode(JoinData{})
		case "/api/client/start":
			var body map[string]any
			_ = json.NewDecoder(r.Body).Decode(&body)
			startSeen = body["tun"] == true && body["platform"] == "linux" && body["device_id"] == "dev-1"
			_ = json.NewEncoder(w).Encode(ClientStatus{Running: true})
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()

	client := NewHTTPClient(server.URL)
	location := Server{Host: "vpn.example", AgentURL: "http://vpn.example:4833"}
	if _, err := client.Join(context.Background(), location, "AV33-TEST", "client-1"); err != nil {
		t.Fatal(err)
	}
	profile := Profile{ID: "vless-reality", Raw: json.RawMessage(`{"id":"vless-reality","enabled":true}`)}
	if _, err := client.Start(context.Background(), location, profile, "dev-1", "token-1"); err != nil {
		t.Fatal(err)
	}
	if !joinSeen || !startSeen {
		t.Fatalf("payloads not observed: join=%v start=%v", joinSeen, startSeen)
	}
}
