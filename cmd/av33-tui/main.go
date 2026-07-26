package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"runtime"
	"runtime/debug"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"

	"av33/internal/corebundle"
	"av33/internal/portableexec"
	"av33/internal/tui"
)

var buildID = "development"

func main() {
	if err := portableexec.Prepare(true); err != nil {
		slog.Error("AV33 portable runtime failed", "error", err)
		os.Exit(1)
	}
	debug.SetMemoryLimit(48 << 20)
	debug.SetGCPercent(75)
	if err := run(); err != nil {
		slog.Error("AV33 TUI stopped", "error", err)
		os.Exit(1)
	}
}

func run() error {
	showVersion := flag.Bool("version", false, "print build information and exit")
	check := flag.Bool("check", false, "verify the bundled VPN core and exit")
	snapshot := flag.Bool("snapshot", false, "render a non-interactive UI preview")
	snapshotState := flag.String("snapshot-state", "unlocked", "snapshot state: locked or unlocked")
	width := flag.Int("width", 118, "snapshot width")
	height := flag.Int("height", 36, "snapshot height")
	flag.Parse()
	cleanupPortable := configurePortableRuntime()
	defer cleanupPortable()

	if *showVersion {
		fmt.Printf("AV33 TUI %s (%s/%s)\n", buildID, runtime.GOOS, runtime.GOARCH)
		return nil
	}
	configureStorage()
	if *check {
		return checkRuntime()
	}
	if *snapshot {
		model := tui.PreviewModel(*width, *height)
		if strings.EqualFold(strings.TrimSpace(*snapshotState), "locked") {
			model = tui.PreviewLockedModel(*width, *height)
		}
		view := model.View()
		fmt.Print(view.Content)
		return nil
	}

	client := tui.NewDirectClient()
	program := tea.NewProgram(tui.NewModel(client, ""))
	_, runErr := program.Run()

	shutdownCtx, cancel := context.WithTimeout(context.Background(), 12*time.Second)
	defer cancel()
	return errors.Join(runErr, client.Shutdown(shutdownCtx))
}

func configurePortableRuntime() func() {
	root := strings.TrimSpace(os.Getenv("AV33_PORTABLE_ROOT"))
	if selfDelete := strings.TrimSpace(os.Getenv("AV33_PORTABLE_SELF_DELETE")); selfDelete != "" {
		_ = os.Remove(selfDelete)
		_ = os.Unsetenv("AV33_PORTABLE_SELF_DELETE")
	}
	if root == "" {
		return func() {}
	}

	stateDir := filepath.Join(root, "state")
	tempDir := filepath.Join(root, "tmp")
	runtimeDir := filepath.Join(root, "runtime")
	logDir := filepath.Join(root, "logs")
	for _, dir := range []string{stateDir, tempDir, runtimeDir, logDir} {
		_ = os.MkdirAll(dir, 0o700)
	}
	_ = os.Setenv("AV33_TUI_STATE", filepath.Join(stateDir, "tui.json"))
	_ = os.Setenv("AV33_LOCAL_STATE", filepath.Join(stateDir, "servers.json"))
	_ = os.Setenv("AV33_RUNTIME_DIR", runtimeDir)
	_ = os.Setenv("AV33_LOG_DIR", logDir)
	_ = os.Setenv("TMPDIR", tempDir)

	return func() {
		_ = os.RemoveAll(root)
	}
}

func configureStorage() {
	if strings.TrimSpace(os.Getenv("AV33_ZERO_FILE_RUNTIME")) == "1" {
		return
	}
	statePath := tui.DefaultStatePath()
	if strings.HasPrefix(filepath.ToSlash(statePath), "/var/lib/av33/") {
		_ = os.Setenv("AV33_LOCAL_STATE", "/var/lib/av33/servers.json")
		_ = os.Setenv("AV33_LOG_DIR", "/var/log/av33/client")
		_ = os.Setenv("AV33_RUNTIME_DIR", "/var/cache")
		_ = os.MkdirAll("/var/lib/av33", 0o700)
		_ = os.MkdirAll("/var/log/av33/client", 0o700)
	}
}

func checkRuntime() error {
	resolved, err := corebundle.ResolveSingBox(corebundle.Auto)
	if err != nil {
		return fmt.Errorf("resolve sing-box: %w", err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()
	command, cleanup, err := corebundle.CommandContext(ctx, resolved, "version")
	if err != nil {
		return fmt.Errorf("prepare sing-box: %w", err)
	}
	defer cleanup()
	out, err := command.CombinedOutput()
	if err != nil {
		return fmt.Errorf("run sing-box: %w", err)
	}
	line := strings.TrimSpace(strings.SplitN(string(out), "\n", 2)[0])
	fmt.Printf("AV33 TUI runtime ok: %s (%s)\n", line, resolved.Source)
	return nil
}
