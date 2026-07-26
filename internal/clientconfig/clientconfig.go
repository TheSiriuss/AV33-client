package clientconfig

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"net/url"
	"runtime"
	"strconv"
	"strings"

	"av33/internal/profiles"
)

type JoinFile struct {
	Profiles []profiles.ClientProfile `json:"profiles"`
}

type Options struct {
	MixedPort   int         `json:"mixed_port"`
	TUN         bool        `json:"tun"`
	LogOutput   string      `json:"log_output,omitempty"`
	LogLevel    string      `json:"log_level,omitempty"`
	Platform    string      `json:"platform,omitempty"`
	SplitTunnel SplitTunnel `json:"split_tunnel,omitempty"`
	BypassHosts []string    `json:"bypass_hosts,omitempty"`
}

type SplitTunnel struct {
	Mode             string   `json:"mode,omitempty"`
	ProcessNames     []string `json:"process_names,omitempty"`
	ProcessPaths     []string `json:"process_paths,omitempty"`
	ProcessPathRegex []string `json:"process_path_regex,omitempty"`
	PackageNames     []string `json:"package_names,omitempty"`
	PackageNameRegex []string `json:"package_name_regex,omitempty"`
}

type SingBoxConfig struct {
	Log       map[string]any   `json:"log"`
	DNS       map[string]any   `json:"dns,omitempty"`
	Inbounds  []map[string]any `json:"inbounds"`
	Outbounds []map[string]any `json:"outbounds"`
	Route     map[string]any   `json:"route,omitempty"`
}

func SelectProfile(join JoinFile, id string) (profiles.ClientProfile, error) {
	if id == "" {
		return profiles.ClientProfile{}, errors.New("protocol id is required")
	}
	for _, profile := range join.Profiles {
		if profile.ID == id {
			return profile, nil
		}
	}
	return profiles.ClientProfile{}, fmt.Errorf("profile %q not found", id)
}

func BuildSingBox(profile profiles.ClientProfile, opts Options) ([]byte, error) {
	if opts.MixedPort == 0 {
		opts.MixedPort = 2080
	}
	if opts.Platform == "" {
		opts.Platform = runtime.GOOS
	}
	if split := normalizeSplit(opts.SplitTunnel); split.Mode != "" && split.Mode != "all" && !opts.TUN {
		return nil, errors.New("split tunnel requires tun mode")
	}
	outbound, err := outboundForProfile(profile)
	if err != nil {
		return nil, err
	}
	inbounds := []map[string]any{
		{
			"type":        "mixed",
			"tag":         "mixed-in",
			"listen":      "127.0.0.1",
			"listen_port": opts.MixedPort,
		},
	}
	if opts.TUN {
		tunInbound := map[string]any{
			"type":         "tun",
			"tag":          "tun-in",
			"address":      []string{"172.19.0.1/30"},
			"mtu":          1280,
			"auto_route":   true,
			"strict_route": true,
		}
		// Linux needs nftables/iproute2 auto-redirect for a real system TUN.
		// Without it, policy-routed traffic can bypass the TUN (the old
		// implementation generated process rules but never captured packets).
		if normalizePlatform(opts.Platform) == "linux" {
			tunInbound["auto_redirect"] = true
		}
		if exclude := routeExcludeAddresses(profile, opts.BypassHosts); len(exclude) > 0 {
			tunInbound["route_exclude_address"] = exclude
		}
		if err := applyAndroidTunSplit(tunInbound, opts); err != nil {
			return nil, err
		}
		inbounds = append(inbounds, tunInbound)
	}
	logConfig := map[string]any{
		"level":     valueOrDefault(opts.LogLevel, "info"),
		"timestamp": true,
	}
	if strings.TrimSpace(opts.LogOutput) != "" {
		logConfig["output"] = opts.LogOutput
	}
	route, err := buildRoute(profile, opts)
	if err != nil {
		return nil, err
	}
	config := SingBoxConfig{
		Log:      logConfig,
		DNS:      dnsConfig(opts),
		Inbounds: inbounds,
		Outbounds: []map[string]any{
			outbound,
			{"type": "direct", "tag": "direct"},
		},
		Route: route,
	}
	return json.MarshalIndent(config, "", "  ")
}

func buildRoute(profile profiles.ClientProfile, opts Options) (map[string]any, error) {
	route := map[string]any{
		"final": "selected",
	}
	if opts.TUN {
		route["default_domain_resolver"] = defaultDNSResolverTag(opts)
	}
	if normalizePlatform(opts.Platform) != "windows" {
		route["auto_detect_interface"] = true
	}
	rules := baseRouteRules(profile, opts)
	split := normalizeSplit(opts.SplitTunnel)
	if split.Mode != "" && split.Mode != "all" && supportsProcessSplit(opts.Platform) {
		// Process matching is the authoritative selector for include/exclude
		// mode. Keep process lookup enabled so the generated config remains
		// observable in sing-box logs and works with both names and paths.
		route["find_process"] = true
	}
	switch split.Mode {
	case "", "all":
		if len(rules) > 0 {
			route["rules"] = rules
		}
		return route, nil
	case "include":
		if isAndroidPlatform(opts.Platform) {
			if !hasAndroidSplitMatchers(split) {
				return nil, errors.New("android include split requires package names")
			}
			if len(rules) > 0 {
				route["rules"] = rules
			}
			return route, nil
		}
		rule, err := splitRouteRule(opts.Platform, split, "selected")
		if err != nil {
			return nil, err
		}
		route["rules"] = append(rules, rule)
		route["final"] = "direct"
		return route, nil
	case "exclude":
		if isAndroidPlatform(opts.Platform) {
			if !hasAndroidSplitMatchers(split) {
				return nil, errors.New("android exclude split requires package names")
			}
			if len(rules) > 0 {
				route["rules"] = rules
			}
			return route, nil
		}
		rule, err := splitRouteRule(opts.Platform, split, "direct")
		if err != nil {
			return nil, err
		}
		route["rules"] = append(rules, rule)
		return route, nil
	default:
		return nil, fmt.Errorf("unknown split tunnel mode %q", split.Mode)
	}
}

func dnsConfig(opts Options) map[string]any {
	if !opts.TUN {
		return nil
	}
	return map[string]any{
		"servers": []map[string]any{
			{
				"tag":    "dns-proxy",
				"type":   "https",
				"server": "1.1.1.1",
				"path":   "/dns-query",
				"detour": "selected",
			},
			{
				"tag":    "dns-proxy-google",
				"type":   "https",
				"server": "8.8.8.8",
				"path":   "/dns-query",
				"detour": "selected",
			},
		},
		"final":           "dns-proxy",
		"strategy":        "ipv4_only",
		"reverse_mapping": true,
	}
}

func defaultDNSResolverTag(opts Options) string {
	return "dns-proxy"
}

func baseRouteRules(profile profiles.ClientProfile, opts Options) []map[string]any {
	rules := make([]map[string]any, 0, 2)
	if opts.TUN {
		rules = append(rules, map[string]any{
			"inbound": []string{"tun-in"},
			"network": []string{"tcp", "udp"},
			"port":    []int{53},
			"action":  "hijack-dns",
		})
		rules = append(rules, map[string]any{
			"protocol": "dns",
			"action":   "hijack-dns",
		})
		rules = append(rules, map[string]any{
			"network": []string{"udp"},
			"port":    []int{443},
			"action":  "reject",
		})
	}
	rules = append(rules, endpointBypassRules(profile)...)
	rules = append(rules, hostBypassRules(opts.BypassHosts)...)
	return rules
}

func hostBypassRules(hosts []string) []map[string]any {
	var rules []map[string]any
	for _, host := range cleanList(hosts) {
		host = stripHostOnly(host)
		if host == "" {
			continue
		}
		rule := map[string]any{"action": "route", "outbound": "direct"}
		if ip := net.ParseIP(host); ip != nil {
			if ip.To4() != nil {
				rule["ip_cidr"] = []string{ip.String() + "/32"}
			} else {
				rule["ip_cidr"] = []string{ip.String() + "/128"}
			}
		} else {
			rule["domain"] = []string{host}
		}
		rules = append(rules, rule)
	}
	return rules
}

func endpointBypassRules(profile profiles.ClientProfile) []map[string]any {
	host, port := endpointHostPort(profile)
	if host == "" {
		return nil
	}
	rule := map[string]any{
		"action":   "route",
		"outbound": "direct",
	}
	if ip := net.ParseIP(host); ip != nil {
		if ip.To4() != nil {
			rule["ip_cidr"] = []string{ip.String() + "/32"}
		} else {
			rule["ip_cidr"] = []string{ip.String() + "/128"}
		}
	} else {
		rule["domain"] = []string{host}
	}
	if port > 0 {
		rule["port"] = []int{port}
	}
	return []map[string]any{rule}
}

func endpointRouteExcludeAddress(profile profiles.ClientProfile) []string {
	host, _ := endpointHostPort(profile)
	ip := net.ParseIP(host)
	if ip == nil {
		return nil
	}
	if ip.To4() != nil {
		return []string{ip.String() + "/32"}
	}
	return []string{ip.String() + "/128"}
}

func routeExcludeAddresses(profile profiles.ClientProfile, hosts []string) []string {
	values := append([]string{}, endpointRouteExcludeAddress(profile)...)
	for _, host := range cleanList(hosts) {
		if ip := net.ParseIP(stripHostOnly(host)); ip != nil {
			if ip.To4() != nil {
				values = append(values, ip.String()+"/32")
			} else {
				values = append(values, ip.String()+"/128")
			}
		}
	}
	return cleanList(values)
}

func stripHostOnly(value string) string {
	value = strings.TrimSpace(value)
	if parsed, err := url.Parse("//" + value); err == nil && parsed.Hostname() != "" {
		return parsed.Hostname()
	}
	return strings.Trim(value, "[]")
}

func endpointHostPort(profile profiles.ClientProfile) (string, int) {
	if strings.TrimSpace(profile.URI) == "" {
		return "", 0
	}
	parsed, err := url.Parse(profile.URI)
	if err != nil {
		return "", 0
	}
	host := parsed.Hostname()
	if host == "" {
		return "", 0
	}
	port := profile.Port
	if rawPort := parsed.Port(); rawPort != "" {
		if parsedPort, err := strconv.Atoi(rawPort); err == nil {
			port = parsedPort
		}
	}
	return host, port
}

func splitRouteRule(platform string, split SplitTunnel, outbound string) (map[string]any, error) {
	if !supportsProcessSplit(platform) {
		return nil, fmt.Errorf("split tunnel by application is not supported by sing-box on %s", valueOrDefault(platform, runtime.GOOS))
	}
	rule := map[string]any{
		"action":   "route",
		"outbound": outbound,
	}
	if len(split.ProcessNames) > 0 {
		rule["process_name"] = split.ProcessNames
	}
	if len(split.ProcessPaths) > 0 {
		rule["process_path"] = split.ProcessPaths
	}
	if len(split.ProcessPathRegex) > 0 {
		rule["process_path_regex"] = split.ProcessPathRegex
	}
	if len(rule) == 2 {
		return nil, errors.New("split tunnel requires at least one process name or process path")
	}
	return rule, nil
}

func applyAndroidTunSplit(tunInbound map[string]any, opts Options) error {
	if !isAndroidPlatform(opts.Platform) {
		return nil
	}
	split := normalizeSplit(opts.SplitTunnel)
	switch split.Mode {
	case "", "all":
		return nil
	case "include":
		if len(split.PackageNames) > 0 {
			tunInbound["include_package"] = split.PackageNames
		}
	case "exclude":
		if len(split.PackageNames) > 0 {
			tunInbound["exclude_package"] = split.PackageNames
		}
	}
	if split.Mode != "" && split.Mode != "all" && len(split.PackageNames) == 0 {
		return errors.New("android split tunnel requires package names")
	}
	return nil
}

func normalizeSplit(split SplitTunnel) SplitTunnel {
	split.Mode = strings.ToLower(strings.TrimSpace(split.Mode))
	split.ProcessNames = cleanList(split.ProcessNames)
	split.ProcessPaths = cleanList(split.ProcessPaths)
	split.ProcessPathRegex = cleanList(split.ProcessPathRegex)
	split.PackageNames = cleanList(split.PackageNames)
	split.PackageNameRegex = cleanList(split.PackageNameRegex)
	return split
}

func supportsProcessSplit(platform string) bool {
	switch normalizePlatform(platform) {
	case "linux", "windows", "darwin":
		return true
	default:
		return false
	}
}

func isAndroidPlatform(platform string) bool {
	return normalizePlatform(platform) == "android"
}

func normalizePlatform(platform string) string {
	platform = strings.ToLower(strings.TrimSpace(platform))
	if platform == "" {
		return runtime.GOOS
	}
	switch platform {
	case "macos", "mac":
		return "darwin"
	case "win":
		return "windows"
	default:
		return platform
	}
}

func hasAndroidSplitMatchers(split SplitTunnel) bool {
	return len(split.PackageNames) > 0
}

func cleanList(values []string) []string {
	out := make([]string, 0, len(values))
	seen := make(map[string]bool, len(values))
	for _, value := range values {
		value = strings.TrimSpace(value)
		if value == "" || seen[value] {
			continue
		}
		seen[value] = true
		out = append(out, value)
	}
	return out
}

func ExportAWG(profile profiles.ClientProfile) ([]byte, error) {
	if profile.ID != "amneziawg2" {
		return nil, fmt.Errorf("profile %q is not amneziawg2", profile.ID)
	}
	config := profile.Config["config"]
	if strings.TrimSpace(config) == "" {
		return nil, errors.New("amneziawg2 profile has no config")
	}
	return []byte(config), nil
}

func outboundForProfile(profile profiles.ClientProfile) (map[string]any, error) {
	switch profile.ID {
	case "vless-reality":
		return vlessOutbound(profile.URI)
	case "hysteria2":
		return hysteria2Outbound(profile.URI)
	case "trojan-anytls-shadowtls":
		return trojanOutbound(profile.URI)
	case "shadowsocks-2022":
		return shadowsocksOutbound(profile.URI)
	default:
		return nil, fmt.Errorf("profile %q cannot be converted to sing-box outbound", profile.ID)
	}
}

func vlessOutbound(raw string) (map[string]any, error) {
	u, err := url.Parse(raw)
	if err != nil {
		return nil, err
	}
	host, port, err := splitHostPortDefault(u.Host, 2053)
	if err != nil {
		return nil, err
	}
	q := u.Query()
	return map[string]any{
		"type":            "vless",
		"tag":             "selected",
		"server":          host,
		"server_port":     port,
		"uuid":            u.User.Username(),
		"flow":            q.Get("flow"),
		"packet_encoding": "xudp",
		"tls": map[string]any{
			"enabled":     true,
			"server_name": q.Get("sni"),
			"utls": map[string]any{
				"enabled":     true,
				"fingerprint": valueOrDefault(q.Get("fp"), "chrome"),
			},
			"reality": map[string]any{
				"enabled":    true,
				"public_key": q.Get("pbk"),
				"short_id":   q.Get("sid"),
			},
		},
	}, nil
}

func hysteria2Outbound(raw string) (map[string]any, error) {
	u, err := url.Parse(raw)
	if err != nil {
		return nil, err
	}
	host, port, err := splitHostPortDefault(u.Host, 8443)
	if err != nil {
		return nil, err
	}
	password, _ := url.PathUnescape(u.User.Username())
	q := u.Query()
	return map[string]any{
		"type":        "hysteria2",
		"tag":         "selected",
		"server":      host,
		"server_port": port,
		"password":    password,
		"obfs": map[string]any{
			"type":     valueOrDefault(q.Get("obfs"), "salamander"),
			"password": q.Get("obfs-password"),
		},
		"tls": map[string]any{
			"enabled":  true,
			"insecure": q.Get("insecure") == "1",
		},
	}, nil
}

func trojanOutbound(raw string) (map[string]any, error) {
	u, err := url.Parse(raw)
	if err != nil {
		return nil, err
	}
	host, port, err := splitHostPortDefault(u.Host, 9443)
	if err != nil {
		return nil, err
	}
	password, _ := url.PathUnescape(u.User.Username())
	return map[string]any{
		"type":        "trojan",
		"tag":         "selected",
		"server":      host,
		"server_port": port,
		"password":    password,
		"tls": map[string]any{
			"enabled":  true,
			"insecure": true,
		},
	}, nil
}

func shadowsocksOutbound(raw string) (map[string]any, error) {
	u, err := url.Parse(raw)
	if err != nil {
		return nil, err
	}
	host, port, err := splitHostPortDefault(u.Host, 8388)
	if err != nil {
		return nil, err
	}
	userInfo := u.User.Username()
	decoded, err := base64.RawURLEncoding.DecodeString(userInfo)
	if err != nil {
		return nil, err
	}
	method, password, ok := strings.Cut(string(decoded), ":")
	if !ok {
		return nil, errors.New("invalid shadowsocks user info")
	}
	return map[string]any{
		"type":        "shadowsocks",
		"tag":         "selected",
		"server":      host,
		"server_port": port,
		"method":      method,
		"password":    password,
	}, nil
}

func splitHostPortDefault(hostport string, defaultPort int) (string, int, error) {
	host, portRaw, err := net.SplitHostPort(hostport)
	if err == nil {
		port, err := strconv.Atoi(portRaw)
		return strings.Trim(host, "[]"), port, err
	}
	if strings.Contains(hostport, ":") && strings.Count(hostport, ":") > 1 {
		return strings.Trim(hostport, "[]"), defaultPort, nil
	}
	if hostport == "" {
		return "", 0, errors.New("host is empty")
	}
	return hostport, defaultPort, nil
}

func valueOrDefault(value, fallback string) string {
	if value == "" {
		return fallback
	}
	return value
}
