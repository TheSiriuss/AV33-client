package tui

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"
)

type Server struct {
	ID       string
	Name     string
	Host     string
	AgentURL string
	City     string
	Country  string
}

type Profile struct {
	ID      string `json:"id"`
	Name    string `json:"name"`
	Kind    string `json:"kind"`
	Enabled *bool  `json:"enabled,omitempty"`
	Raw     json.RawMessage
}

func (p *Profile) UnmarshalJSON(data []byte) error {
	type wire Profile
	var decoded wire
	if err := json.Unmarshal(data, &decoded); err != nil {
		return err
	}
	*p = Profile(decoded)
	p.Raw = append(p.Raw[:0], data...)
	return nil
}

func (p Profile) IsEnabled() bool {
	return p.Enabled == nil || *p.Enabled
}

type JoinData struct {
	Device struct {
		ID          string `json:"id"`
		AccessToken string `json:"access_token,omitempty"`
	} `json:"device"`
	Invite struct {
		FirstUsedAt    string `json:"first_used_at,omitempty"`
		ExpiresAt      string `json:"expires_at,omitempty"`
		ValidDaysAfter int    `json:"valid_days_after,omitempty"`
		MaxDevices     int    `json:"max_devices,omitempty"`
		DeviceCount    int    `json:"device_count,omitempty"`
	} `json:"invite"`
	Profiles []Profile `json:"profiles"`
}

type ClientStatus struct {
	Running    bool   `json:"running"`
	ProtocolID string `json:"protocol_id,omitempty"`
	LastError  string `json:"last_error,omitempty"`
	EventLog   string `json:"event_log,omitempty"`
}

type ClientLogs struct {
	Lines []string `json:"lines"`
}

type ServerMetrics struct {
	Up     bool   `json:"up"`
	PingMS int64  `json:"ping_ms,omitempty"`
	Error  string `json:"error,omitempty"`
}

type API interface {
	Join(context.Context, Server, string, string) (JoinData, error)
	Start(context.Context, Server, Profile, string, string) (ClientStatus, error)
	Stop(context.Context) (ClientStatus, error)
	Status(context.Context) (ClientStatus, error)
	Logs(context.Context) (ClientLogs, error)
	Metrics(context.Context, Server) (ServerMetrics, error)
}

type HTTPClient struct {
	base   string
	client *http.Client
}

func NewHTTPClient(base string) *HTTPClient {
	return &HTTPClient{
		base: strings.TrimRight(base, "/"),
		client: &http.Client{
			Timeout: 65 * time.Second,
		},
	}
}

func (c *HTTPClient) Join(ctx context.Context, server Server, key, deviceID string) (JoinData, error) {
	endpoint := c.base + "/api/agent/join?agent_url=" + url.QueryEscape(server.AgentURL)
	return requestJSON[JoinData](ctx, c.client, http.MethodPost, endpoint, map[string]any{
		"key":              strings.TrimSpace(key),
		"host":             server.Host,
		"device_name":      "linux-tui",
		"client_device_id": deviceID,
	})
}

func (c *HTTPClient) Start(ctx context.Context, server Server, profile Profile, deviceID, accessToken string) (ClientStatus, error) {
	var raw any
	if err := json.Unmarshal(profile.Raw, &raw); err != nil {
		return ClientStatus{}, fmt.Errorf("decode profile: %w", err)
	}
	return requestJSON[ClientStatus](ctx, c.client, http.MethodPost, c.base+"/api/client/start", map[string]any{
		"profile":          raw,
		"sing_box_path":    "auto",
		"mixed_port":       0,
		"tun":              true,
		"platform":         "linux",
		"split_tunnel":     map[string]any{"mode": "all"},
		"access_check_url": strings.TrimRight(server.AgentURL, "/") + "/access",
		"device_id":        deviceID,
		"access_token":     accessToken,
	})
}

func (c *HTTPClient) Stop(ctx context.Context) (ClientStatus, error) {
	return requestJSON[ClientStatus](ctx, c.client, http.MethodPost, c.base+"/api/client/stop", map[string]any{})
}

func (c *HTTPClient) Status(ctx context.Context) (ClientStatus, error) {
	return requestJSON[ClientStatus](ctx, c.client, http.MethodGet, c.base+"/api/client/status", nil)
}

func (c *HTTPClient) Logs(ctx context.Context) (ClientLogs, error) {
	return requestJSON[ClientLogs](ctx, c.client, http.MethodGet, c.base+"/api/client/logs?lines=40", nil)
}

func (c *HTTPClient) Metrics(ctx context.Context, server Server) (ServerMetrics, error) {
	endpoint := c.base + "/api/server/metrics?host=" + url.QueryEscape(server.Host) + "&agent_url=" + url.QueryEscape(server.AgentURL)
	return requestJSON[ServerMetrics](ctx, c.client, http.MethodGet, endpoint, nil)
}

func requestJSON[T any](ctx context.Context, client *http.Client, method, endpoint string, body any) (T, error) {
	var zero T
	var reader io.Reader
	if body != nil {
		data, err := json.Marshal(body)
		if err != nil {
			return zero, err
		}
		reader = bytes.NewReader(data)
	}
	req, err := http.NewRequestWithContext(ctx, method, endpoint, reader)
	if err != nil {
		return zero, err
	}
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := client.Do(req)
	if err != nil {
		return zero, err
	}
	defer resp.Body.Close()
	data, err := io.ReadAll(io.LimitReader(resp.Body, 4<<20))
	if err != nil {
		return zero, err
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		var payload struct {
			Error string `json:"error"`
		}
		_ = json.Unmarshal(data, &payload)
		if payload.Error == "" {
			payload.Error = strings.TrimSpace(string(data))
		}
		return zero, fmt.Errorf("HTTP %d: %s", resp.StatusCode, payload.Error)
	}
	if err := json.Unmarshal(data, &zero); err != nil {
		return zero, fmt.Errorf("decode response: %w", err)
	}
	return zero, nil
}
