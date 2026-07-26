package tui

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"sync"
	"time"

	"av33/internal/clientconfig"
	"av33/internal/clientrunner"
	"av33/internal/profiles"
)

type DirectClient struct {
	runner *clientrunner.Runner
	client *http.Client

	accessMu     sync.Mutex
	accessCancel context.CancelFunc
	accessURL    string
	deviceID     string
	accessToken  string
}

func NewDirectClient() *DirectClient {
	return &DirectClient{
		runner: clientrunner.New(),
		client: &http.Client{Timeout: 65 * time.Second},
	}
}

func (c *DirectClient) Join(ctx context.Context, server Server, key, deviceID string) (JoinData, error) {
	endpoint := strings.TrimRight(server.AgentURL, "/") + "/join"
	return requestJSON[JoinData](ctx, c.client, http.MethodPost, endpoint, map[string]any{
		"key":              strings.TrimSpace(key),
		"host":             server.Host,
		"device_name":      "linux-tui",
		"client_device_id": deviceID,
	})
}

func (c *DirectClient) Start(
	ctx context.Context,
	server Server,
	profile Profile,
	deviceID,
	accessToken string,
) (ClientStatus, error) {
	c.stopAccessHeartbeat(true)
	if err := c.runner.Stop(ctx); err != nil {
		return statusFromRunner(c.runner.Status()), err
	}

	accessURL := strings.TrimRight(server.AgentURL, "/") + "/access"
	if strings.TrimSpace(deviceID) != "" {
		active, reason, err := c.checkAccess(ctx, accessURL, deviceID, accessToken, false)
		if err != nil {
			return ClientStatus{}, fmt.Errorf("access check failed: %w", err)
		}
		if !active {
			if strings.TrimSpace(reason) == "" {
				reason = "device access is unavailable"
			}
			return ClientStatus{}, fmt.Errorf("%s", reason)
		}
	}

	var clientProfile profiles.ClientProfile
	if len(profile.Raw) == 0 {
		return ClientStatus{}, fmt.Errorf("profile payload is empty")
	}
	if err := json.Unmarshal(profile.Raw, &clientProfile); err != nil {
		return ClientStatus{}, fmt.Errorf("decode profile: %w", err)
	}
	status, err := c.runner.Start(ctx, clientrunner.StartOptions{
		Profile:     clientProfile,
		SingBoxPath: "auto",
		MixedPort:   0,
		TUN:         true,
		Platform:    "linux",
		SplitTunnel: clientconfig.SplitTunnel{Mode: "all"},
		BypassHosts: []string{server.Host},
	})
	if err != nil {
		c.releaseAccess(accessURL, deviceID, accessToken)
		return statusFromRunner(status), err
	}
	if status.Running {
		c.startAccessHeartbeat(accessURL, deviceID, accessToken)
	}
	return statusFromRunner(status), nil
}

func (c *DirectClient) Stop(ctx context.Context) (ClientStatus, error) {
	err := c.runner.Stop(ctx)
	c.stopAccessHeartbeat(true)
	return statusFromRunner(c.runner.Status()), err
}

func (c *DirectClient) Status(context.Context) (ClientStatus, error) {
	return statusFromRunner(c.runner.Status()), nil
}

func (c *DirectClient) Logs(context.Context) (ClientLogs, error) {
	logs, err := c.runner.Logs(40)
	return ClientLogs{Lines: logs.Lines}, err
}

func (c *DirectClient) Metrics(ctx context.Context, server Server) (ServerMetrics, error) {
	endpoint := strings.TrimRight(server.AgentURL, "/") + "/health"
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
	if err != nil {
		return ServerMetrics{}, err
	}
	start := time.Now()
	response, err := c.client.Do(request)
	if err != nil {
		return ServerMetrics{}, err
	}
	_, _ = io.Copy(io.Discard, response.Body)
	_ = response.Body.Close()
	if response.StatusCode < 200 || response.StatusCode >= 300 {
		return ServerMetrics{}, fmt.Errorf("health returned %s", response.Status)
	}
	return ServerMetrics{Up: true, PingMS: maxInt64(1, time.Since(start).Milliseconds())}, nil
}

func (c *DirectClient) Shutdown(ctx context.Context) error {
	_, err := c.Stop(ctx)
	return err
}

func statusFromRunner(status clientrunner.Status) ClientStatus {
	return ClientStatus{
		Running:    status.Running,
		ProtocolID: status.ProtocolID,
		LastError:  status.LastError,
		EventLog:   status.EventLog,
	}
}

func (c *DirectClient) startAccessHeartbeat(checkURL, deviceID, accessToken string) {
	checkURL = strings.TrimSpace(checkURL)
	deviceID = strings.TrimSpace(deviceID)
	if checkURL == "" || deviceID == "" {
		return
	}
	c.stopAccessHeartbeat(false)
	ctx, cancel := context.WithCancel(context.Background())
	c.accessMu.Lock()
	c.accessCancel = cancel
	c.accessURL = checkURL
	c.deviceID = deviceID
	c.accessToken = strings.TrimSpace(accessToken)
	c.accessMu.Unlock()

	go func() {
		ticker := time.NewTicker(15 * time.Second)
		defer ticker.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				active, reason, err := c.checkAccess(ctx, checkURL, deviceID, accessToken, false)
				if err != nil {
					c.runner.Record("access heartbeat failed: %v", err)
					continue
				}
				if active {
					continue
				}
				c.runner.Record("access lease rejected: %s", reason)
				stopCtx, stopCancel := context.WithTimeout(context.Background(), 5*time.Second)
				_ = c.runner.Stop(stopCtx)
				stopCancel()
				c.stopAccessHeartbeat(false)
				return
			}
		}
	}()
}

func (c *DirectClient) stopAccessHeartbeat(release bool) {
	c.accessMu.Lock()
	cancel := c.accessCancel
	checkURL := c.accessURL
	deviceID := c.deviceID
	accessToken := c.accessToken
	c.accessCancel = nil
	c.accessURL = ""
	c.deviceID = ""
	c.accessToken = ""
	c.accessMu.Unlock()
	if cancel != nil {
		cancel()
	}
	if release {
		c.releaseAccess(checkURL, deviceID, accessToken)
	}
}

func (c *DirectClient) releaseAccess(checkURL, deviceID, accessToken string) {
	if strings.TrimSpace(checkURL) == "" || strings.TrimSpace(deviceID) == "" {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	_, _, _ = c.checkAccess(ctx, checkURL, deviceID, accessToken, true)
}

func (c *DirectClient) checkAccess(
	ctx context.Context,
	checkURL,
	deviceID,
	accessToken string,
	release bool,
) (bool, string, error) {
	payload, err := json.Marshal(map[string]any{
		"device_id":    deviceID,
		"access_token": accessToken,
		"release":      release,
	})
	if err != nil {
		return false, "", err
	}
	request, err := http.NewRequestWithContext(ctx, http.MethodPost, checkURL, bytes.NewReader(payload))
	if err != nil {
		return false, "", err
	}
	request.Header.Set("Content-Type", "application/json")
	response, err := c.client.Do(request)
	if err != nil {
		return false, "", err
	}
	defer response.Body.Close()
	var status struct {
		Active bool   `json:"active"`
		Reason string `json:"reason"`
	}
	if err := json.NewDecoder(response.Body).Decode(&status); err != nil {
		return false, "", fmt.Errorf("decode access response: %w", err)
	}
	if response.StatusCode < 200 || response.StatusCode >= 300 {
		return false, status.Reason, fmt.Errorf("access returned HTTP %d", response.StatusCode)
	}
	return status.Active, status.Reason, nil
}

func maxInt64(left, right int64) int64 {
	if left > right {
		return left
	}
	return right
}
