package clientrunner

import (
	"bufio"
	"bytes"
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"time"

	"av33/internal/clientconfig"
	"av33/internal/corebundle"
	"av33/internal/processutil"
	"av33/internal/profiles"
)

type Artifact struct {
	ProtocolID string `json:"protocol_id"`
	Mode       string `json:"mode"`
	FileName   string `json:"file_name"`
	Config     string `json:"config"`
}

type StartOptions struct {
	Profile     profiles.ClientProfile
	SingBoxPath string
	XrayPath    string
	MixedPort   int
	TUN         bool
	Platform    string
	SplitTunnel clientconfig.SplitTunnel
	BypassHosts []string
	Env         []string
}

type Status struct {
	Running    bool      `json:"running"`
	ProtocolID string    `json:"protocol_id,omitempty"`
	Mode       string    `json:"mode,omitempty"`
	MixedPort  int       `json:"mixed_port,omitempty"`
	PID        int       `json:"pid,omitempty"`
	BinaryPath string    `json:"binary_path,omitempty"`
	BinarySrc  string    `json:"binary_source,omitempty"`
	ConfigPath string    `json:"config_path,omitempty"`
	LogPath    string    `json:"log_path,omitempty"`
	EventLog   string    `json:"event_log,omitempty"`
	Probe      any       `json:"probe,omitempty"`
	StartedAt  time.Time `json:"started_at,omitempty"`
	StoppedAt  time.Time `json:"stopped_at,omitempty"`
	LastError  string    `json:"last_error,omitempty"`
}

type Logs struct {
	LogPath  string   `json:"log_path,omitempty"`
	EventLog string   `json:"event_log,omitempty"`
	Lines    []string `json:"lines"`
}

type Validation struct {
	OK         bool   `json:"ok"`
	ProtocolID string `json:"protocol_id,omitempty"`
	Mode       string `json:"mode,omitempty"`
	ConfigPath string `json:"config_path,omitempty"`
	BinaryPath string `json:"binary_path,omitempty"`
	BinarySrc  string `json:"binary_source,omitempty"`
	Stdout     string `json:"stdout,omitempty"`
	Stderr     string `json:"stderr,omitempty"`
	Error      string `json:"error,omitempty"`
	resolved   corebundle.ResolveResult
}

type Runner struct {
	mu       sync.Mutex
	cmd      *exec.Cmd
	managed  *processutil.ManagedProcess
	cancel   context.CancelFunc
	done     chan struct{}
	status   Status
	eventLog string
	eventMem *memoryLog
	coreMem  *memoryLog
}

func New() *Runner {
	return &Runner{}
}

func BuildArtifact(profile profiles.ClientProfile, opts clientconfig.Options) (Artifact, error) {
	switch profile.ID {
	case "amneziawg2":
		data, err := clientconfig.ExportAWG(profile)
		if err != nil {
			return Artifact{}, err
		}
		return Artifact{
			ProtocolID: profile.ID,
			Mode:       "amneziawg2",
			FileName:   "av33-amneziawg2.conf",
			Config:     string(data),
		}, nil
	case "vless-reality":
		platform := strings.ToLower(strings.TrimSpace(opts.Platform))
		if platform == "" {
			platform = runtime.GOOS
		}
		if platform == "windows" {
			data, err := clientconfig.BuildXrayVLESS(profile, opts)
			if err != nil {
				return Artifact{}, err
			}
			return Artifact{
				ProtocolID: profile.ID,
				Mode:       "xray",
				FileName:   "av33-vless-reality-xray.json",
				Config:     string(data),
			}, nil
		}
		fallthrough
	default:
		data, err := clientconfig.BuildSingBox(profile, opts)
		if err != nil {
			return Artifact{}, err
		}
		return Artifact{
			ProtocolID: profile.ID,
			Mode:       "sing-box",
			FileName:   "av33-" + safeName(profile.ID) + ".json",
			Config:     string(data),
		}, nil
	}
}

func Validate(ctx context.Context, opts StartOptions) (Validation, error) {
	prepared, err := prepareConfig(opts.Profile, clientconfig.Options{
		MixedPort:   opts.MixedPort,
		TUN:         opts.TUN,
		Platform:    opts.Platform,
		SplitTunnel: opts.SplitTunnel,
		BypassHosts: opts.BypassHosts,
	})
	if err != nil {
		return Validation{OK: false, Error: err.Error()}, err
	}
	return validatePrepared(ctx, prepared, opts.SingBoxPath, opts.XrayPath)
}

func (r *Runner) Start(ctx context.Context, opts StartOptions) (Status, error) {
	r.beginEventLog(opts.Profile.ID)
	opts.MixedPort = availableMixedPort(opts.MixedPort)
	r.eventf("start requested protocol=%s name=%q kind=%s tun=%v mixed_port=%d platform=%s split_mode=%s",
		opts.Profile.ID, opts.Profile.Name, opts.Profile.Kind, opts.TUN, opts.MixedPort, opts.Platform, opts.SplitTunnel.Mode)
	if err := r.Stop(ctx); err != nil {
		r.eventf("stop previous client failed: %v", err)
		return r.Status(), err
	}

	prepared, err := prepareConfig(opts.Profile, clientconfig.Options{
		MixedPort:   opts.MixedPort,
		TUN:         opts.TUN,
		LogOutput:   r.coreLogPath(),
		Platform:    opts.Platform,
		SplitTunnel: opts.SplitTunnel,
		BypassHosts: opts.BypassHosts,
	})
	if err != nil {
		r.eventf("prepare config failed: %v", err)
		r.setError(err)
		return r.Status(), err
	}
	artifact := prepared.Artifact
	r.eventf("prepared mode=%s config=%s core_log=%s", artifact.Mode, prepared.ConfigPath, prepared.LogPath)

	if artifact.Mode == "amneziawg2" {
		err := errors.New("AmneziaWG 2 cannot be started out of the box on this desktop build yet: a native AmneziaWG adapter/client integration is required")
		r.eventf("start refused: %v", err)
		r.setErrorStatus(Status{
			ProtocolID: artifact.ProtocolID,
			Mode:       artifact.Mode,
			ConfigPath: prepared.ConfigPath,
			EventLog:   r.eventLog,
		}, err)
		return r.Status(), err
	}

	validation, err := validatePrepared(ctx, prepared, opts.SingBoxPath, opts.XrayPath)
	if err != nil {
		r.eventf("%s check failed binary=%s source=%s error=%v stdout=%q stderr=%q", artifact.Mode, validation.BinaryPath, validation.BinarySrc, err, validation.Stdout, validation.Stderr)
		r.setErrorStatus(Status{
			ProtocolID: artifact.ProtocolID,
			Mode:       artifact.Mode,
			ConfigPath: validation.ConfigPath,
			BinaryPath: validation.BinaryPath,
			BinarySrc:  validation.BinarySrc,
			EventLog:   r.eventLog,
		}, err)
		return r.Status(), err
	}
	r.eventf("%s check ok binary=%s source=%s", artifact.Mode, validation.BinaryPath, validation.BinarySrc)
	logPath := prepared.LogPath
	var logWriter io.Writer
	closeLog := func() {}
	if zeroFileRuntimeEnabled() {
		coreMemory := &memoryLog{}
		r.mu.Lock()
		r.coreMem = coreMemory
		r.mu.Unlock()
		logWriter = coreMemory
	} else {
		logFile, openErr := os.OpenFile(logPath, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)
		if openErr != nil {
			r.eventf("open %s log failed: %v", artifact.Mode, openErr)
			r.setError(openErr)
			return r.Status(), openErr
		}
		logWriter = logFile
		closeLog = func() {
			_ = logFile.Close()
		}
	}

	procCtx, cancel := context.WithCancel(context.Background())
	args := []string{"run", "-c", prepared.ConfigPath}
	if artifact.Mode == "xray" {
		args = []string{"run", "-config", prepared.ConfigPath}
	}
	cmd, coreCleanup, err := corebundle.CommandContext(procCtx, validation.resolved, args...)
	if err != nil {
		cancel()
		closeLog()
		r.eventf("%s command preparation failed: %v", artifact.Mode, err)
		r.setError(err)
		return r.Status(), err
	}
	if prepared.ConfigPath == "stdin" {
		cmd.Stdin = strings.NewReader(artifact.Config)
	}
	cmd.Stdout = logWriter
	cmd.Stderr = logWriter
	processutil.ConfigureManaged(cmd)
	if len(opts.Env) > 0 {
		cmd.Env = append(os.Environ(), opts.Env...)
	}
	if err := cmd.Start(); err != nil {
		coreCleanup()
		cancel()
		closeLog()
		r.eventf("%s start failed: %v", artifact.Mode, err)
		r.setError(err)
		return r.Status(), err
	}
	coreCleanup()
	managed, err := processutil.ManageStarted(cmd)
	if err != nil {
		cancel()
		_ = processutil.Terminate(cmd)
		closeLog()
		r.eventf("process supervision setup failed pid=%d: %v", cmd.Process.Pid, err)
		r.setError(err)
		return r.Status(), err
	}
	r.eventf("%s process started pid=%d", artifact.Mode, cmd.Process.Pid)

	done := make(chan struct{})
	status := Status{
		Running:    true,
		ProtocolID: artifact.ProtocolID,
		Mode:       artifact.Mode,
		MixedPort:  opts.MixedPort,
		PID:        cmd.Process.Pid,
		BinaryPath: validation.BinaryPath,
		BinarySrc:  validation.BinarySrc,
		ConfigPath: prepared.ConfigPath,
		LogPath:    logPath,
		EventLog:   r.eventLog,
		StartedAt:  time.Now().UTC(),
	}

	r.mu.Lock()
	r.cmd = cmd
	r.managed = managed
	r.cancel = cancel
	r.done = done
	r.status = status
	r.mu.Unlock()

	go r.watch(cmd, closeLog, done)
	select {
	case <-done:
		status := r.Status()
		recent, _ := r.Logs(20)
		logs := recent.Lines
		errText := strings.TrimSpace(status.LastError)
		if errText == "" {
			errText = "client process exited immediately"
		}
		if len(logs) > 0 {
			errText += ": " + strings.Join(logs, "\n")
		}
		r.eventf("%s exited immediately: %s", artifact.Mode, errText)
		return status, errors.New(errText)
	case <-time.After(1500 * time.Millisecond):
	}
	r.eventf("start accepted; process still running after readiness wait")
	return status, nil
}

func availableMixedPort(preferred int) int {
	if preferred <= 0 {
		preferred = 2080
	}
	if canListenLocalhost(preferred) {
		return preferred
	}
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return preferred
	}
	defer listener.Close()
	_, portText, err := net.SplitHostPort(listener.Addr().String())
	if err != nil {
		return preferred
	}
	port, err := strconv.Atoi(portText)
	if err != nil || port <= 0 {
		return preferred
	}
	return port
}

func canListenLocalhost(port int) bool {
	if port <= 0 {
		return false
	}
	listener, err := net.Listen("tcp", net.JoinHostPort("127.0.0.1", strconv.Itoa(port)))
	if err != nil {
		return false
	}
	_ = listener.Close()
	return true
}

func (r *Runner) Stop(ctx context.Context) error {
	r.mu.Lock()
	cmd := r.cmd
	managed := r.managed
	cancel := r.cancel
	done := r.done
	r.mu.Unlock()

	if cmd == nil {
		return nil
	}
	r.eventf("stop requested pid=%d", cmd.Process.Pid)
	if cancel != nil {
		cancel()
	}

	select {
	case <-done:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	case <-time.After(2 * time.Second):
		if cmd.Process != nil {
			_ = processutil.Terminate(cmd)
			r.eventf("process kill sent pid=%d", cmd.Process.Pid)
		}
	}

	select {
	case <-done:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	case <-time.After(5 * time.Second):
		_ = managed.Release()
		return errors.New("client process did not stop")
	}
}

func (r *Runner) Status() Status {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.status
}

func (r *Runner) SetProbeForPID(pid int, probe any) bool {
	r.mu.Lock()
	defer r.mu.Unlock()
	if !r.status.Running || r.status.PID != pid {
		return false
	}
	r.status.Probe = probe
	return true
}

func (r *Runner) Record(format string, args ...any) {
	r.eventf(format, args...)
}

func (r *Runner) Logs(maxLines int) (Logs, error) {
	if maxLines <= 0 {
		maxLines = 100
	}
	if maxLines > 1000 {
		maxLines = 1000
	}
	r.mu.Lock()
	logPath := r.status.LogPath
	eventLog := r.status.EventLog
	eventMemory := r.eventMem
	coreMemory := r.coreMem
	r.mu.Unlock()
	if zeroFileRuntimeEnabled() {
		lines := append(eventMemory.Lines(maxLines), coreMemory.Lines(maxLines)...)
		if len(lines) > maxLines {
			lines = lines[len(lines)-maxLines:]
		}
		return Logs{LogPath: logPath, EventLog: eventLog, Lines: lines}, nil
	}
	if strings.TrimSpace(eventLog) == "" {
		eventLog = lastEventLogPath(defaultEventLogDir())
	}
	lines := make([]string, 0, maxLines)
	if strings.TrimSpace(eventLog) != "" {
		eventLines, _ := tailLogFile(eventLog, maxLines)
		lines = append(lines, eventLines...)
		if len(lines) > maxLines {
			lines = lines[len(lines)-maxLines:]
		}
	}
	if strings.TrimSpace(logPath) == "" {
		return Logs{LogPath: logPath, EventLog: eventLog, Lines: lines}, nil
	}
	singLines, err := tailLogFile(logPath, maxLines)
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return Logs{LogPath: logPath, EventLog: eventLog}, err
	}
	lines = append(lines, singLines...)
	if len(lines) > maxLines {
		lines = lines[len(lines)-maxLines:]
	}
	return Logs{LogPath: logPath, EventLog: eventLog, Lines: lines}, nil
}

func tailLogFile(logPath string, maxLines int) ([]string, error) {
	if maxLines <= 0 {
		maxLines = 100
	}
	file, err := os.Open(logPath)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	lines := make([]string, 0, maxLines)
	for scanner.Scan() {
		lines = append(lines, scanner.Text())
		if len(lines) > maxLines {
			copy(lines, lines[len(lines)-maxLines:])
			lines = lines[:maxLines]
		}
	}
	if err := scanner.Err(); err != nil {
		return nil, err
	}
	return lines, nil
}

func (r *Runner) watch(cmd *exec.Cmd, closeLog func(), done chan struct{}) {
	err := cmd.Wait()
	closeLog()

	r.mu.Lock()
	if r.cmd != cmd {
		r.mu.Unlock()
		close(done)
		return
	}
	r.cmd = nil
	managed := r.managed
	r.managed = nil
	r.cancel = nil
	r.done = nil
	r.status.Running = false
	r.status.PID = 0
	r.status.StoppedAt = time.Now().UTC()
	mode := r.status.Mode
	if err != nil {
		r.status.LastError = err.Error()
	} else {
		r.status.LastError = ""
	}
	r.mu.Unlock()
	_ = managed.Release()
	if err != nil {
		r.eventf("%s process exited with error: %v", mode, err)
	} else {
		r.eventf("%s process exited cleanly", mode)
	}
	close(done)
}

func (r *Runner) setError(err error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.status.Running = false
	r.status.PID = 0
	r.status.LastError = err.Error()
	r.status.EventLog = r.eventLog
	r.status.StoppedAt = time.Now().UTC()
}

func (r *Runner) setErrorStatus(status Status, err error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	status.Running = false
	status.PID = 0
	status.LastError = err.Error()
	status.EventLog = r.eventLog
	status.StoppedAt = time.Now().UTC()
	r.status = status
}

func (r *Runner) eventf(format string, args ...any) {
	line := fmt.Sprintf("%s %s\n", time.Now().Format(time.RFC3339Nano), fmt.Sprintf(format, args...))
	if zeroFileRuntimeEnabled() {
		r.mu.Lock()
		eventMemory := r.eventMem
		r.mu.Unlock()
		if eventMemory != nil {
			_, _ = eventMemory.Write([]byte(line))
		}
		return
	}
	if strings.TrimSpace(r.eventLog) == "" {
		return
	}
	_ = os.MkdirAll(filepath.Dir(r.eventLog), 0o700)
	file, err := os.OpenFile(r.eventLog, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)
	if err != nil {
		return
	}
	defer file.Close()
	_, _ = file.WriteString(line)
}

func (r *Runner) beginEventLog(protocolID string) {
	if zeroFileRuntimeEnabled() {
		eventMemory := &memoryLog{}
		header := fmt.Sprintf("AV33 client session started %s\n", time.Now().Format(time.RFC3339Nano))
		_, _ = eventMemory.Write([]byte(header))
		r.mu.Lock()
		r.eventLog = "memory:event"
		r.eventMem = eventMemory
		r.coreMem = nil
		r.status.EventLog = r.eventLog
		r.mu.Unlock()
		return
	}
	dir := defaultEventLogDir()
	name := fmt.Sprintf("client-%s-%s.log", time.Now().Format("20060102-150405.000000000"), safeName(protocolID))
	path := filepath.Join(dir, name)
	r.mu.Lock()
	r.eventLog = path
	r.status.EventLog = path
	r.mu.Unlock()

	_ = os.MkdirAll(dir, 0o700)
	header := fmt.Sprintf("AV33 client session started %s\n", time.Now().Format(time.RFC3339Nano))
	_ = os.WriteFile(path, []byte(header), 0o600)
}

func (r *Runner) coreLogPath() string {
	if zeroFileRuntimeEnabled() {
		return ""
	}
	if strings.TrimSpace(r.eventLog) == "" {
		return ""
	}
	ext := filepath.Ext(r.eventLog)
	if ext == "" {
		return r.eventLog + ".core.log"
	}
	return strings.TrimSuffix(r.eventLog, ext) + ".core.log"
}

func lastEventLogPath(dir string) string {
	entries, err := os.ReadDir(dir)
	if err != nil {
		return ""
	}
	var newestPath string
	var newestTime time.Time
	for _, entry := range entries {
		if entry.IsDir() || !strings.HasPrefix(entry.Name(), "client-") || !strings.HasSuffix(entry.Name(), ".log") {
			continue
		}
		info, err := entry.Info()
		if err != nil {
			continue
		}
		if newestPath == "" || info.ModTime().After(newestTime) {
			newestPath = filepath.Join(dir, entry.Name())
			newestTime = info.ModTime()
		}
	}
	return newestPath
}

func defaultEventLogDir() string {
	if override := strings.TrimSpace(os.Getenv("AV33_LOG_DIR")); override != "" {
		return override
	}
	var base string
	if local := os.Getenv("LOCALAPPDATA"); strings.TrimSpace(local) != "" {
		base = local
	} else if cache, err := os.UserCacheDir(); err == nil {
		base = cache
	} else if config, err := os.UserConfigDir(); err == nil {
		base = config
	} else {
		base = os.TempDir()
	}
	return filepath.Join(base, "AV33", "logs", "sessions")
}

type preparedConfig struct {
	Artifact   Artifact
	Dir        string
	ConfigPath string
	LogPath    string
}

func prepareConfig(profile profiles.ClientProfile, opts clientconfig.Options) (preparedConfig, error) {
	if zeroFileRuntimeEnabled() {
		opts.LogOutput = ""
		artifact, err := BuildArtifact(profile, opts)
		if err != nil {
			return preparedConfig{}, err
		}
		logPath := "memory:core"
		if artifact.Mode == "amneziawg2" {
			logPath = ""
		}
		return preparedConfig{
			Artifact:   artifact,
			ConfigPath: "stdin",
			LogPath:    logPath,
		}, nil
	}
	dir, err := os.MkdirTemp("", "av33-client-*")
	if err != nil {
		return preparedConfig{}, err
	}
	logPath := filepath.Join(dir, "sing-box.log")
	if profile.ID != "amneziawg2" && strings.TrimSpace(opts.LogOutput) == "" {
		opts.LogOutput = logPath
	} else if strings.TrimSpace(opts.LogOutput) != "" {
		logPath = opts.LogOutput
	}
	artifact, err := BuildArtifact(profile, opts)
	if err != nil {
		return preparedConfig{}, err
	}
	configPath := filepath.Join(dir, artifact.FileName)
	if err := os.WriteFile(configPath, []byte(artifact.Config), 0o600); err != nil {
		return preparedConfig{}, err
	}
	if artifact.Mode == "amneziawg2" {
		logPath = ""
	}
	return preparedConfig{Artifact: artifact, Dir: dir, ConfigPath: configPath, LogPath: logPath}, nil
}

func validatePrepared(ctx context.Context, prepared preparedConfig, singBoxPath, xrayPath string) (Validation, error) {
	if ctx == nil {
		ctx = context.Background()
	}
	artifact := prepared.Artifact
	validation := Validation{
		OK:         false,
		ProtocolID: artifact.ProtocolID,
		Mode:       artifact.Mode,
		ConfigPath: prepared.ConfigPath,
	}
	if artifact.Mode == "amneziawg2" {
		err := validateAWGConfig(artifact.Config)
		if err != nil {
			validation.Error = err.Error()
			return validation, err
		}
		validation.OK = true
		return validation, nil
	}

	var resolved corebundle.ResolveResult
	var err error
	if artifact.Mode == "xray" {
		resolved, err = corebundle.ResolveXray(xrayPath)
	} else {
		resolved, err = corebundle.ResolveSingBox(singBoxPath)
	}
	if err != nil {
		validation.Error = err.Error()
		return validation, err
	}
	validation.BinaryPath = resolved.Path
	validation.BinarySrc = resolved.Source
	validation.resolved = resolved

	checkCtx, cancel := context.WithTimeout(ctx, 15*time.Second)
	defer cancel()
	var stdout bytes.Buffer
	var stderr bytes.Buffer
	args := []string{"check", "-c", prepared.ConfigPath}
	if artifact.Mode == "xray" {
		args = []string{"run", "-test", "-config", prepared.ConfigPath}
	}
	cmd, cleanup, commandErr := corebundle.CommandContext(checkCtx, resolved, args...)
	if commandErr != nil {
		validation.Error = commandErr.Error()
		return validation, commandErr
	}
	defer cleanup()
	if prepared.ConfigPath == "stdin" {
		cmd.Stdin = strings.NewReader(artifact.Config)
	}
	cmd.Stdout = &stdout
	cmd.Stderr = &stderr
	processutil.ConfigureHidden(cmd)
	err = cmd.Run()
	validation.Stdout = stdout.String()
	validation.Stderr = stderr.String()
	if checkCtx.Err() != nil {
		err = checkCtx.Err()
	}
	if err != nil {
		validation.Error = err.Error()
		return validation, err
	}
	validation.OK = true
	return validation, nil
}

func validateAWGConfig(config string) error {
	required := []string{"[Interface]", "PrivateKey", "Address", "[Peer]", "PublicKey", "Endpoint"}
	for _, needle := range required {
		if !strings.Contains(config, needle) {
			return fmt.Errorf("AmneziaWG 2 config missing %s", needle)
		}
	}
	return nil
}

func safeName(value string) string {
	var b strings.Builder
	for _, ch := range value {
		if ch >= 'a' && ch <= 'z' || ch >= 'A' && ch <= 'Z' || ch >= '0' && ch <= '9' || ch == '-' || ch == '_' {
			b.WriteRune(ch)
			continue
		}
		b.WriteByte('-')
	}
	out := strings.Trim(b.String(), "-")
	if out == "" {
		return fmt.Sprintf("profile-%d", time.Now().UnixNano())
	}
	return out
}
