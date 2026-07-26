package clientrunner

import (
	"context"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"testing"
	"time"

	"av33/internal/clientconfig"
	"av33/internal/corebundle"
	"av33/internal/profiles"
)

func TestBuildArtifact(t *testing.T) {
	all, err := profiles.BuildAll("203.0.113.10", profiles.DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	for _, profile := range all {
		t.Run(profile.ID, func(t *testing.T) {
			artifact, err := BuildArtifact(profile, clientconfig.Options{
				MixedPort: 2080,
				TUN:       true,
				Platform:  "windows",
			})
			if err != nil {
				t.Fatal(err)
			}
			if artifact.ProtocolID != profile.ID {
				t.Fatalf("protocol id mismatch: %s", artifact.ProtocolID)
			}
			if strings.TrimSpace(artifact.Config) == "" {
				t.Fatal("config is empty")
			}
			if profile.ID == "amneziawg2" && artifact.Mode != "amneziawg2" {
				t.Fatalf("expected amneziawg2 mode, got %s", artifact.Mode)
			}
			if profile.ID == "vless-reality" && artifact.Mode != "xray" {
				t.Fatalf("expected xray mode, got %s", artifact.Mode)
			}
			if profile.ID != "amneziawg2" && profile.ID != "vless-reality" && artifact.Mode != "sing-box" {
				t.Fatalf("expected sing-box mode, got %s", artifact.Mode)
			}
		})
	}
}

func TestRunnerStartStopSingBoxProfile(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	fakeBinary := buildFakeBinary(t)
	profile := firstProfile(t, "hysteria2")
	runner := New()

	status, err := runner.Start(context.Background(), StartOptions{
		Profile:     profile,
		SingBoxPath: fakeBinary,
		MixedPort:   2080,
	})
	if err != nil {
		t.Fatal(err)
	}
	if !status.Running || status.PID == 0 {
		t.Fatalf("expected running status, got %+v", status)
	}
	if _, err := os.Stat(status.ConfigPath); err != nil {
		t.Fatalf("config path missing: %v", err)
	}

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := runner.Stop(ctx); err != nil {
		t.Fatal(err)
	}
	if runner.Status().Running {
		t.Fatalf("expected stopped status, got %+v", runner.Status())
	}
}

func TestRunnerFallsBackWhenMixedPortIsBusy(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	occupied, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer occupied.Close()
	_, portText, err := net.SplitHostPort(occupied.Addr().String())
	if err != nil {
		t.Fatal(err)
	}
	port, err := strconv.Atoi(portText)
	if err != nil {
		t.Fatal(err)
	}

	fakeBinary := buildFakeBinary(t)
	profile := firstProfile(t, "hysteria2")
	runner := New()
	status, err := runner.Start(context.Background(), StartOptions{
		Profile:     profile,
		SingBoxPath: fakeBinary,
		MixedPort:   port,
	})
	if err != nil {
		t.Fatal(err)
	}
	defer runner.Stop(context.Background())
	if status.MixedPort == port || status.MixedPort <= 0 {
		t.Fatalf("expected fallback mixed port, got %+v with occupied %d", status, port)
	}
	data, err := os.ReadFile(status.ConfigPath)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(data), `"listen_port": `+strconv.Itoa(status.MixedPort)) {
		t.Fatalf("config did not use fallback port %d:\n%s", status.MixedPort, string(data))
	}
}

func TestValidateXrayProfile(t *testing.T) {
	fakeBinary := buildFakeBinary(t)
	profile := firstProfile(t, "vless-reality")
	validation, err := Validate(context.Background(), StartOptions{
		Profile:   profile,
		XrayPath:  fakeBinary,
		MixedPort: 2080,
		TUN:       true,
		Platform:  "windows",
	})
	if err != nil {
		t.Fatal(err)
	}
	if !validation.OK || validation.Mode != "xray" || validation.BinaryPath == "" {
		t.Fatalf("unexpected validation: %+v", validation)
	}
}

func TestPreparedSingBoxConfigUsesRunnerLogPath(t *testing.T) {
	prepared, err := prepareConfig(firstProfile(t, "hysteria2"), clientconfig.Options{MixedPort: 2080})
	if err != nil {
		t.Fatal(err)
	}
	if prepared.LogPath == "" {
		t.Fatal("expected prepared sing-box log path")
	}
	data, err := os.ReadFile(prepared.ConfigPath)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(data), `"output": "`+strings.ReplaceAll(prepared.LogPath, `\`, `\\`)+`"`) {
		t.Fatalf("prepared config does not point sing-box logs at runner log path %q:\n%s", prepared.LogPath, string(data))
	}
}

func TestValidateAWGProfile(t *testing.T) {
	profile := firstProfile(t, "amneziawg2")
	validation, err := Validate(context.Background(), StartOptions{Profile: profile})
	if err != nil {
		t.Fatal(err)
	}
	if !validation.OK || validation.Mode != "amneziawg2" || validation.ConfigPath == "" {
		t.Fatalf("unexpected validation: %+v", validation)
	}
}

func TestValidateDevelopmentProfilesWithBundledCore(t *testing.T) {
	resolved, err := corebundle.ResolveSingBox(corebundle.Auto)
	if err != nil {
		t.Skipf("bundled sing-box not available: %v", err)
	}
	all, err := profiles.BuildAll("203.0.113.10", profiles.DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	join := clientconfig.JoinFile{Profiles: all}
	for _, id := range []string{"vless-reality", "hysteria2", "trojan-anytls-shadowtls", "shadowsocks-2022"} {
		t.Run(id, func(t *testing.T) {
			profile, err := clientconfig.SelectProfile(join, id)
			if err != nil {
				t.Fatal(err)
			}
			opts := StartOptions{
				Profile:     profile,
				SingBoxPath: resolved.Path,
				MixedPort:   2080,
			}
			if id == "vless-reality" {
				xray, resolveErr := corebundle.ResolveXray(corebundle.Auto)
				if resolveErr != nil {
					t.Skipf("bundled Xray not available: %v", resolveErr)
				}
				opts.XrayPath = xray.Path
			}
			validation, err := Validate(context.Background(), opts)
			if err != nil {
				t.Fatalf("validation failed: %v\nstderr: %s", err, validation.Stderr)
			}
			if !validation.OK {
				t.Fatalf("unexpected validation: %+v", validation)
			}
		})
	}
}

func TestValidateXrayWindowsIncludeSplitWithBundledCore(t *testing.T) {
	xray, err := corebundle.ResolveXray(corebundle.Auto)
	if err != nil {
		t.Skipf("bundled Xray not available: %v", err)
	}
	validation, err := Validate(context.Background(), StartOptions{
		Profile:   firstProfile(t, "vless-reality"),
		XrayPath:  xray.Path,
		MixedPort: 2080,
		TUN:       true,
		Platform:  "windows",
		SplitTunnel: clientconfig.SplitTunnel{
			Mode:         "include",
			ProcessNames: []string{"av33-split-probe.exe"},
		},
	})
	if err != nil {
		t.Fatalf("Xray split config validation failed: %v\nstderr: %s", err, validation.Stderr)
	}
	if !validation.OK || validation.Mode != "xray" {
		t.Fatalf("unexpected validation: %+v", validation)
	}
}

func TestRunnerRefusesAWGStartWithoutNativeAdapter(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	profile := firstProfile(t, "amneziawg2")
	runner := New()

	status, err := runner.Start(context.Background(), StartOptions{Profile: profile})
	if err == nil {
		t.Fatal("expected AWG start to fail without native adapter integration")
	}
	if status.Running {
		t.Fatalf("AWG should not start a process: %+v", status)
	}
	if !strings.Contains(err.Error(), "native AmneziaWG adapter") {
		t.Fatalf("unexpected error: %v", err)
	}
	data, err := os.ReadFile(status.ConfigPath)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(data), "[Interface]") {
		t.Fatalf("bad AWG config:\n%s", string(data))
	}
}

func TestRunnerLogsTail(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	path := filepath.Join(t.TempDir(), "sing-box.log")
	if err := os.WriteFile(path, []byte("one\ntwo\nthree\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	runner := New()
	runner.status.LogPath = path
	logs, err := runner.Logs(2)
	if err != nil {
		t.Fatal(err)
	}
	if logs.LogPath != path {
		t.Fatalf("log path mismatch: %+v", logs)
	}
	if len(logs.Lines) != 2 || logs.Lines[0] != "two" || logs.Lines[1] != "three" {
		t.Fatalf("unexpected tail: %+v", logs.Lines)
	}
}

func TestRunnerLogsWithoutPath(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	logs, err := New().Logs(100)
	if err != nil {
		t.Fatal(err)
	}
	if len(logs.Lines) != 0 {
		t.Fatalf("expected empty logs, got %+v", logs)
	}
}

func TestRunnerProbeUpdateIsScopedToCurrentPID(t *testing.T) {
	runner := New()
	runner.status = Status{Running: true, PID: 42}
	if runner.SetProbeForPID(41, map[string]bool{"ok": false}) {
		t.Fatal("stale probe updated a different client process")
	}
	probe := map[string]bool{"ok": true}
	if !runner.SetProbeForPID(42, probe) {
		t.Fatal("current client probe was rejected")
	}
	if runner.Status().Probe == nil {
		t.Fatal("probe was not stored")
	}
}

func TestDefaultEventLogDirOverride(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("AV33_LOG_DIR", dir)
	if got := defaultEventLogDir(); got != dir {
		t.Fatalf("defaultEventLogDir() = %q, want %q", got, dir)
	}
}

func TestZeroFileRunnerCreatesNoRuntimeArtifacts(t *testing.T) {
	binary := buildFakeBinary(t)
	runtimeDir := t.TempDir()
	t.Setenv("TMPDIR", runtimeDir)
	t.Setenv("AV33_ZERO_FILE_RUNTIME", "1")

	runner := New()
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	status, err := runner.Start(ctx, StartOptions{
		Profile:     firstProfile(t, "trojan-anytls-shadowtls"),
		SingBoxPath: binary,
		MixedPort:   0,
		TUN:         false,
		Platform:    "linux",
		SplitTunnel: clientconfig.SplitTunnel{Mode: "all"},
	})
	if err != nil {
		t.Fatal(err)
	}
	if !status.Running || status.ConfigPath != "stdin" || status.LogPath != "memory:core" {
		t.Fatalf("unexpected zero-file status: %+v", status)
	}
	entries, err := os.ReadDir(runtimeDir)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatalf("zero-file runner created runtime artifacts: %#v", entries)
	}
	logs, err := runner.Logs(40)
	if err != nil {
		t.Fatal(err)
	}
	if logs.EventLog != "memory:event" || len(logs.Lines) == 0 {
		t.Fatalf("zero-file logs were not retained in memory: %+v", logs)
	}
	stopCtx, stopCancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer stopCancel()
	if err := runner.Stop(stopCtx); err != nil {
		t.Fatal(err)
	}
}

func firstProfile(t *testing.T, id string) profiles.ClientProfile {
	t.Helper()
	all, err := profiles.BuildAll("203.0.113.10", profiles.DevelopmentSecrets())
	if err != nil {
		t.Fatal(err)
	}
	profile, err := clientconfig.SelectProfile(clientconfig.JoinFile{Profiles: all}, id)
	if err != nil {
		t.Fatal(err)
	}
	return profile
}

func buildFakeBinary(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	source := filepath.Join(dir, "main.go")
	binary := filepath.Join(dir, "fake-sing-box")
	if runtime.GOOS == "windows" {
		binary += ".exe"
	}
	src := `package main

import "time"
import "os"

func main() {
	if len(os.Args) > 1 && os.Args[1] == "check" {
		return
	}
	for _, arg := range os.Args {
		if arg == "-test" {
			return
		}
	}
	time.Sleep(30 * time.Second)
}
`
	if err := os.WriteFile(source, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command("go", "build", "-o", binary, source)
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("build fake binary: %v\n%s", err, string(out))
	}
	return binary
}
