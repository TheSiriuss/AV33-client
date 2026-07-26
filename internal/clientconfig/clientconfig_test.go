package clientconfig

import (
	"encoding/json"
	"strings"
	"testing"

	"av33/internal/profiles"
)

func TestBuildSingBoxForAllURIProfiles(t *testing.T) {
	all, err := profiles.BuildAll("203.0.113.10", profiles.DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	for _, profile := range all {
		if profile.ID == "amneziawg2" {
			continue
		}
		t.Run(profile.ID, func(t *testing.T) {
			data, err := BuildSingBox(profile, Options{MixedPort: 2080, TUN: true})
			if err != nil {
				t.Fatal(err)
			}
			var parsed map[string]any
			if err := json.Unmarshal(data, &parsed); err != nil {
				t.Fatal(err)
			}
			if !strings.Contains(string(data), `"tag": "selected"`) {
				t.Fatalf("selected outbound missing:\n%s", string(data))
			}
		})
	}
}

func TestBuildSingBoxCanWriteRuntimeLogOutput(t *testing.T) {
	all, err := profiles.BuildAll("203.0.113.10", profiles.DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	profile, err := SelectProfile(JoinFile{Profiles: all}, "vless-reality")
	if err != nil {
		t.Fatal(err)
	}
	data, err := BuildSingBox(profile, Options{MixedPort: 2080, LogOutput: "/tmp/av33-sing-box.log", LogLevel: "debug"})
	if err != nil {
		t.Fatal(err)
	}
	var parsed struct {
		Log map[string]any `json:"log"`
	}
	if err := json.Unmarshal(data, &parsed); err != nil {
		t.Fatal(err)
	}
	if parsed.Log["output"] != "/tmp/av33-sing-box.log" || parsed.Log["level"] != "debug" {
		t.Fatalf("runtime log settings missing: %s", string(data))
	}
}

func TestBuildSingBoxTunExcludesEndpointRoute(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	data, err := BuildSingBox(profile, Options{MixedPort: 2080, TUN: true, Platform: "windows"})
	if err != nil {
		t.Fatal(err)
	}
	var parsed struct {
		Inbounds []map[string]any `json:"inbounds"`
		Route    map[string]any   `json:"route"`
	}
	if err := json.Unmarshal(data, &parsed); err != nil {
		t.Fatal(err)
	}
	var tun map[string]any
	for _, inbound := range parsed.Inbounds {
		if inbound["type"] == "tun" {
			tun = inbound
			break
		}
	}
	if tun == nil {
		t.Fatalf("tun inbound missing:\n%s", data)
	}
	excludes, ok := tun["route_exclude_address"].([]any)
	if !ok || len(excludes) != 1 || excludes[0] != "203.0.113.10/32" {
		t.Fatalf("endpoint route exclude missing: %#v\n%s", tun["route_exclude_address"], data)
	}
	if tun["mtu"] != float64(1280) {
		t.Fatalf("windows TUN should use conservative MTU 1280 to avoid stalled large transfers: %#v\n%s", tun["mtu"], data)
	}
	if _, ok := parsed.Route["auto_detect_interface"]; ok {
		t.Fatalf("windows config should not use auto_detect_interface after WSAEACCES regressions:\n%s", data)
	}
	if !strings.Contains(string(data), `"ip_cidr"`) || !strings.Contains(string(data), `"outbound": "direct"`) {
		t.Fatalf("endpoint direct route rule missing:\n%s", data)
	}
	if !strings.Contains(string(data), `"action": "hijack-dns"`) || !strings.Contains(string(data), `"dns-proxy"`) || strings.Contains(string(data), `"dns-local"`) {
		t.Fatalf("tun dns hijack config should use VPN DNS, not local DNS:\n%s", data)
	}
	if !strings.Contains(string(data), `"action": "reject"`) || !strings.Contains(string(data), `"udp"`) {
		t.Fatalf("windows TUN should reject UDP/443 so browsers fall back from QUIC to TCP:\n%s", data)
	}
	if !strings.Contains(string(data), `"port": [`+"\n"+`          53`) {
		t.Fatalf("tun dns port-53 hijack rule missing:\n%s", data)
	}
}

func TestBuildSingBoxWindowsTunDNSUsesSelectedResolver(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	data, err := BuildSingBox(profile, Options{MixedPort: 2080, TUN: true, Platform: "windows"})
	if err != nil {
		t.Fatal(err)
	}
	var parsed struct {
		DNS map[string]any `json:"dns"`
	}
	if err := json.Unmarshal(data, &parsed); err != nil {
		t.Fatal(err)
	}
	servers, ok := parsed.DNS["servers"].([]any)
	if !ok || len(servers) < 2 {
		t.Fatalf("dns servers missing:\n%s", data)
	}
	first, ok := servers[0].(map[string]any)
	if !ok {
		t.Fatalf("bad dns server shape: %#v", servers[0])
	}
	if first["tag"] != "dns-proxy" || first["type"] != "https" || first["detour"] != "selected" {
		t.Fatalf("windows TUN should resolve through the VPN to avoid local DNS poisoning: %#v", first)
	}
	if parsed.DNS["final"] != "dns-proxy" {
		t.Fatalf("bad dns final: %#v", parsed.DNS["final"])
	}
}

func TestBuildSingBoxNonWindowsTunDNSUsesSelectedDoHResolvers(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	data, err := BuildSingBox(profile, Options{MixedPort: 2080, TUN: true, Platform: "linux"})
	if err != nil {
		t.Fatal(err)
	}
	var parsed struct {
		DNS map[string]any `json:"dns"`
	}
	if err := json.Unmarshal(data, &parsed); err != nil {
		t.Fatal(err)
	}
	servers, ok := parsed.DNS["servers"].([]any)
	if !ok || len(servers) < 2 {
		t.Fatalf("dns servers missing:\n%s", data)
	}
	first, ok := servers[0].(map[string]any)
	if !ok {
		t.Fatalf("bad dns server shape: %#v", servers[0])
	}
	if first["tag"] != "dns-proxy" || first["type"] != "https" || first["detour"] != "selected" {
		t.Fatalf("non-windows TUN should keep selected DoH: %#v", first)
	}
	if first["path"] != "/dns-query" {
		t.Fatalf("dns-proxy should use DoH path: %#v", first)
	}
	if parsed.DNS["final"] != "dns-proxy" {
		t.Fatalf("bad dns final: %#v", parsed.DNS["final"])
	}
}

func TestBuildSingBoxLinuxTunEnablesAutoRedirect(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	data, err := BuildSingBox(profile, Options{MixedPort: 2080, TUN: true, Platform: "linux"})
	if err != nil {
		t.Fatal(err)
	}
	var parsed struct {
		Inbounds []map[string]any `json:"inbounds"`
	}
	if err := json.Unmarshal(data, &parsed); err != nil {
		t.Fatal(err)
	}
	for _, inbound := range parsed.Inbounds {
		if inbound["type"] == "tun" {
			if inbound["auto_redirect"] != true {
				t.Fatalf("linux TUN must enable auto_redirect: %s", data)
			}
			return
		}
	}
	t.Fatalf("tun inbound missing: %s", data)
}

func TestExportAWG(t *testing.T) {
	all, err := profiles.BuildAll("203.0.113.10", profiles.DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	profile, err := SelectProfile(JoinFile{Profiles: all}, "amneziawg2")
	if err != nil {
		t.Fatal(err)
	}
	data, err := ExportAWG(profile)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(data), "[Interface]") {
		t.Fatalf("bad AWG export:\n%s", string(data))
	}
}

func TestBuildSingBoxSplitTunnelIncludeAndExclude(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	includeData, err := BuildSingBox(profile, Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "windows",
		BypassHosts: []string{
			"132.243.207.174",
			"87.58.213.64:4833",
		},
		SplitTunnel: SplitTunnel{
			Mode:         "include",
			ProcessNames: []string{"chrome.exe", "Telegram.exe"},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	var includeConfig map[string]any
	if err := json.Unmarshal(includeData, &includeConfig); err != nil {
		t.Fatal(err)
	}
	includeRoute := includeConfig["route"].(map[string]any)
	if includeRoute["final"] != "direct" || includeRoute["find_process"] != true || !strings.Contains(string(includeData), `"outbound": "selected"`) || !strings.Contains(string(includeData), `"process_name"`) {
		t.Fatalf("bad include split config:\n%s", includeData)
	}
	if !strings.Contains(string(includeData), `132.243.207.174/32`) || !strings.Contains(string(includeData), `87.58.213.64/32`) {
		t.Fatalf("fleet control-plane IPs must bypass the TUN:\n%s", includeData)
	}

	excludeData, err := BuildSingBox(profile, Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "darwin",
		SplitTunnel: SplitTunnel{
			Mode:         "exclude",
			ProcessPaths: []string{"/Applications/Steam.app/Contents/MacOS/steam_osx"},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	var excludeConfig map[string]any
	if err := json.Unmarshal(excludeData, &excludeConfig); err != nil {
		t.Fatal(err)
	}
	excludeRoute := excludeConfig["route"].(map[string]any)
	if excludeRoute["final"] != "selected" || !strings.Contains(string(excludeData), `"outbound": "direct"`) || !strings.Contains(string(excludeData), `"process_path"`) {
		t.Fatalf("bad exclude split config:\n%s", excludeData)
	}
}

func TestBuildSingBoxAndroidSplitUsesTunPackages(t *testing.T) {
	profile := firstProfile(t, "hysteria2")
	data, err := BuildSingBox(profile, Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "android",
		SplitTunnel: SplitTunnel{
			Mode:         "include",
			PackageNames: []string{"org.telegram.messenger"},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(data), `"include_package"`) || strings.Contains(string(data), `"final": "direct"`) {
		t.Fatalf("bad android split config:\n%s", data)
	}
}

func TestBuildSingBoxRejectsUnsupportedSplitPlatform(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	_, err := BuildSingBox(profile, Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "openbsd",
		SplitTunnel: SplitTunnel{
			Mode:         "include",
			ProcessNames: []string{"firefox"},
		},
	})
	if err == nil || !strings.Contains(err.Error(), "not supported") {
		t.Fatalf("expected unsupported split error, got %v", err)
	}
}

func TestBuildSingBoxRejectsSplitWithoutTun(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	_, err := BuildSingBox(profile, Options{
		MixedPort: 2080,
		Platform:  "linux",
		SplitTunnel: SplitTunnel{
			Mode:         "exclude",
			ProcessNames: []string{"steam"},
		},
	})
	if err == nil || !strings.Contains(err.Error(), "requires tun") {
		t.Fatalf("expected tun required error, got %v", err)
	}
}

func firstProfile(t *testing.T, id string) profiles.ClientProfile {
	t.Helper()
	all, err := profiles.BuildAll("203.0.113.10", profiles.DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	profile, err := SelectProfile(JoinFile{Profiles: all}, id)
	if err != nil {
		t.Fatal(err)
	}
	return profile
}
