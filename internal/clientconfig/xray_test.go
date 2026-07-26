package clientconfig

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

func TestBuildXrayVLESSSplitIncludeAndExclude(t *testing.T) {
	profile := firstProfile(t, "vless-reality")
	include, err := BuildXrayVLESS(profile, Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "windows",
		BypassHosts: []string{
			"132.243.207.174",
			"87.58.213.64:4833",
		},
		SplitTunnel: SplitTunnel{
			Mode:         "include",
			ProcessNames: []string{"Firefox.exe"},
			ProcessPaths: []string{`C:\Program Files\Telegram Desktop\Telegram.exe`},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	var includeConfig map[string]any
	if err := json.Unmarshal(include, &includeConfig); err != nil {
		t.Fatal(err)
	}
	outbounds := includeConfig["outbounds"].([]any)
	if outbounds[0].(map[string]any)["tag"] != "direct" {
		t.Fatalf("include mode must default to direct:\n%s", include)
	}
	text := string(include)
	for _, want := range []string{`"process"`, `"firefox"`, `C:/Program Files/Telegram Desktop/Telegram.exe`, `"outboundTag": "selected"`} {
		if !strings.Contains(text, want) {
			t.Fatalf("include config missing %q:\n%s", want, include)
		}
	}
	for _, want := range []string{`"ruleTag": "av33-control-plane-bypass"`, `"132.243.207.174"`, `"87.58.213.64"`} {
		if !strings.Contains(text, want) {
			t.Fatalf("Xray bypass config missing %q:\n%s", want, include)
		}
	}

	exclude, err := BuildXrayVLESS(profile, Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "windows",
		SplitTunnel: SplitTunnel{
			Mode:         "exclude",
			ProcessNames: []string{"curl.exe"},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	var excludeConfig map[string]any
	if err := json.Unmarshal(exclude, &excludeConfig); err != nil {
		t.Fatal(err)
	}
	outbounds = excludeConfig["outbounds"].([]any)
	if outbounds[0].(map[string]any)["tag"] != "selected" || !strings.Contains(string(exclude), `"outboundTag": "direct"`) {
		t.Fatalf("exclude mode must default to VLESS and route selected apps direct:\n%s", exclude)
	}
}

func TestBuildXrayVLESSRejectsEmptySplitSelection(t *testing.T) {
	_, err := BuildXrayVLESS(firstProfile(t, "vless-reality"), Options{
		TUN:      true,
		Platform: "windows",
		SplitTunnel: SplitTunnel{
			Mode: "include",
		},
	})
	if err == nil || !strings.Contains(err.Error(), "at least one process") {
		t.Fatalf("expected empty selection error, got %v", err)
	}
}

func TestBuildXrayVLESSTUNHijacksDNSAndForcesTCPHTTPS(t *testing.T) {
	config, err := BuildXrayVLESS(firstProfile(t, "vless-reality"), Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "windows",
	})
	if err != nil {
		t.Fatal(err)
	}

	text := string(config)
	for _, want := range []string{
		`"tcp://1.1.1.1:53"`,
		`"tcp://1.0.0.1:53"`,
		`"protocol": "dns"`,
		`"ruleTag": "av33-dns-hijack"`,
		`"outboundTag": "dns-out"`,
		`"ruleTag": "av33-force-https"`,
		`"outboundTag": "block-quic"`,
	} {
		if !strings.Contains(text, want) {
			t.Fatalf("Xray TUN config missing %q:\n%s", want, config)
		}
	}
}

func TestBuildXrayVLESSTUNConfigIsAcceptedByBundledCore(t *testing.T) {
	xray := strings.TrimSpace(os.Getenv("AV33_XRAY_TEST_BINARY"))
	if xray == "" {
		t.Skip("AV33_XRAY_TEST_BINARY is not set")
	}
	config, err := BuildXrayVLESS(firstProfile(t, "vless-reality"), Options{
		MixedPort: 2080,
		TUN:       true,
		Platform:  "windows",
	})
	if err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(t.TempDir(), "xray-vless.json")
	if err := os.WriteFile(path, config, 0o600); err != nil {
		t.Fatal(err)
	}
	output, err := exec.Command(xray, "run", "-test", "-c", path).CombinedOutput()
	if err != nil {
		t.Fatalf("bundled Xray rejected generated config: %v\n%s", err, output)
	}
}
