package clientconfig

import (
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"net/url"
	"runtime"
	"strings"

	"av33/internal/profiles"
)

// BuildXrayVLESS builds a native Xray TUN client. VLESS REALITY is kept on
// Xray end-to-end while the other AV33 protocols continue to use sing-box.
func BuildXrayVLESS(profile profiles.ClientProfile, opts Options) ([]byte, error) {
	if profile.ID != "vless-reality" {
		return nil, fmt.Errorf("profile %q cannot be converted to Xray VLESS", profile.ID)
	}
	if opts.MixedPort == 0 {
		opts.MixedPort = 2080
	}
	if opts.Platform == "" {
		opts.Platform = runtime.GOOS
	}
	if split := normalizeSplit(opts.SplitTunnel); split.Mode != "" && split.Mode != "all" && !opts.TUN {
		return nil, errors.New("split tunnel requires tun mode")
	}
	parsed, err := url.Parse(profile.URI)
	if err != nil {
		return nil, err
	}
	host, port, err := splitHostPortDefault(parsed.Host, 2053)
	if err != nil {
		return nil, err
	}
	query := parsed.Query()
	selected := map[string]any{
		"tag":      "selected",
		"protocol": "vless",
		"settings": map[string]any{
			"address":    host,
			"port":       port,
			"id":         parsed.User.Username(),
			"encryption": "none",
			"flow":       valueOrDefault(query.Get("flow"), "xtls-rprx-vision"),
		},
		"streamSettings": map[string]any{
			"network":  "tcp",
			"security": "reality",
			"realitySettings": map[string]any{
				"serverName":  query.Get("sni"),
				"fingerprint": valueOrDefault(query.Get("fp"), "chrome"),
				"password":    query.Get("pbk"),
				"shortId":     query.Get("sid"),
				"spiderX":     valueOrDefault(query.Get("spx"), "/"),
			},
		},
	}
	direct := map[string]any{"tag": "direct", "protocol": "freedom"}
	outbounds := []any{selected, direct}
	routingRules := []any{}
	if bypass := xrayBypassIPs(profile, opts.BypassHosts); len(bypass) > 0 {
		routingRules = append(routingRules, map[string]any{
			"type":        "field",
			"ip":          bypass,
			"outboundTag": "direct",
			"ruleTag":     "av33-control-plane-bypass",
		})
	}
	split := normalizeSplit(opts.SplitTunnel)
	if split.Mode == "include" {
		outbounds = []any{direct, selected}
	}
	if opts.TUN {
		// Windows sends DNS assigned to the TUN adapter as ordinary UDP/53.
		// Hijack it into Xray's resolver so VLESS never depends on UDP relay.
		outbounds = append(outbounds,
			map[string]any{
				"tag":      "dns-out",
				"protocol": "dns",
				"settings": map[string]any{},
			},
			map[string]any{
				"tag":      "block-quic",
				"protocol": "blackhole",
				"settings": map[string]any{},
			},
		)
		routingRules = append(routingRules,
			map[string]any{
				"type":        "field",
				"inboundTag":  []string{"tun-in"},
				"network":     "tcp,udp",
				"port":        "53",
				"outboundTag": "dns-out",
				"ruleTag":     "av33-dns-hijack",
			},
			map[string]any{
				"type":        "field",
				"inboundTag":  []string{"tun-in"},
				"network":     "udp",
				"port":        "443",
				"outboundTag": "block-quic",
				"ruleTag":     "av33-force-https",
			},
		)
	}
	if split.Mode != "" && split.Mode != "all" {
		processes := xrayProcesses(split)
		if len(processes) == 0 {
			return nil, errors.New("split tunnel requires at least one process name or process path")
		}
		if normalizePlatform(opts.Platform) != "windows" && normalizePlatform(opts.Platform) != "linux" {
			return nil, fmt.Errorf("split tunnel by application is not supported by Xray on %s", opts.Platform)
		}
		outbound := "selected"
		if split.Mode == "exclude" {
			outbound = "direct"
		}
		routingRules = append(routingRules, map[string]any{
			"type":        "field",
			"process":     processes,
			"outboundTag": outbound,
			"ruleTag":     "av33-split-" + split.Mode,
		})
	}

	inbounds := []any{map[string]any{
		"tag":      "mixed-in",
		"listen":   "127.0.0.1",
		"port":     opts.MixedPort,
		"protocol": "socks",
		"settings": map[string]any{"auth": "noauth", "udp": true},
	}}
	if opts.TUN {
		inbounds = append(inbounds, map[string]any{
			"tag":      "tun-in",
			"protocol": "tun",
			"settings": map[string]any{
				"name":                   "av33xray",
				"desc":                   "AV33",
				"mtu":                    1280,
				"gateway":                []string{"172.20.0.1/30"},
				"dns":                    []string{"1.1.1.1", "8.8.8.8"},
				"autoSystemRoutingTable": []string{"0.0.0.0/0"},
				"autoOutboundsInterface": "auto",
			},
			"sniffing": map[string]any{
				"enabled":      true,
				"destOverride": []string{"http", "tls", "quic"},
				"routeOnly":    true,
			},
		})
	}
	log := map[string]any{"loglevel": valueOrDefault(opts.LogLevel, "info")}
	if strings.TrimSpace(opts.LogOutput) != "" {
		log["access"] = opts.LogOutput
		log["error"] = opts.LogOutput
	}
	config := map[string]any{
		"log":       log,
		"dns":       map[string]any{"servers": []string{"tcp://1.1.1.1:53", "tcp://1.0.0.1:53"}, "queryStrategy": "UseIPv4"},
		"inbounds":  inbounds,
		"outbounds": outbounds,
		"routing":   map[string]any{"domainStrategy": "AsIs", "rules": routingRules},
	}
	return json.MarshalIndent(config, "", "  ")
}

func xrayBypassIPs(profile profiles.ClientProfile, hosts []string) []string {
	values := make([]string, 0, len(hosts)+1)
	if host, _ := endpointHostPort(profile); host != "" {
		values = append(values, host)
	}
	values = append(values, hosts...)
	var ips []string
	for _, host := range cleanList(values) {
		if ip := net.ParseIP(stripHostOnly(host)); ip != nil {
			ips = append(ips, ip.String())
		}
	}
	return cleanList(ips)
}

func xrayProcesses(split SplitTunnel) []string {
	values := make([]string, 0, len(split.ProcessNames)+len(split.ProcessPaths))
	for _, name := range split.ProcessNames {
		name = strings.TrimSpace(name)
		name = strings.TrimSuffix(strings.ToLower(name), ".exe")
		if name != "" {
			values = append(values, name)
		}
	}
	for _, path := range split.ProcessPaths {
		path = strings.ReplaceAll(strings.TrimSpace(path), `\`, "/")
		if path != "" {
			values = append(values, path)
		}
	}
	return cleanList(values)
}
