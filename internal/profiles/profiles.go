package profiles

import (
	"bufio"
	"encoding/base64"
	"errors"
	"fmt"
	"net"
	"net/url"
	"os"
	"strconv"
	"strings"

	"av33/internal/awg"
)

const DefaultSecretsPath = "/etc/av33/secrets.env"

type Secrets struct {
	UUID             string
	RealityPrivate   string
	RealityPublic    string
	RealityShortID   string
	ShadowsocksPass  string
	TrojanPass       string
	HysteriaPass     string
	VLESSPort        string
	HysteriaPort     string
	TrojanPort       string
	ShadowsocksPort  string
	AmneziaWGPort    string
	AmneziaWGPublic  string
	AmneziaWGSubnet  string
	AmneziaWGEnabled bool
}

type BuildOptions struct {
	AWGPeer   *awg.Peer
	Transport *TransportOptions
}

type TransportOptions struct {
	VLESSPort           int
	VLESSUUID           string
	HysteriaPort        int
	HysteriaPassword    string
	TrojanPort          int
	TrojanPassword      string
	ShadowsocksPort     int
	ShadowsocksPassword string
}

type ClientProfile struct {
	ID      string            `json:"id"`
	Name    string            `json:"name"`
	Kind    string            `json:"kind"`
	URI     string            `json:"uri,omitempty"`
	Config  map[string]string `json:"config,omitempty"`
	Port    int               `json:"port"`
	Enabled bool              `json:"enabled"`
}

func LoadSecrets(path string) (Secrets, error) {
	file, err := os.Open(path)
	if err != nil {
		return Secrets{}, err
	}
	defer file.Close()

	values := map[string]string{}
	scanner := bufio.NewScanner(file)
	for scanner.Scan() {
		line := strings.TrimSpace(scanner.Text())
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		key, value, ok := strings.Cut(line, "=")
		if !ok {
			continue
		}
		values[key] = value
	}
	if err := scanner.Err(); err != nil {
		return Secrets{}, err
	}

	secrets := Secrets{
		UUID:             values["AV33_UUID"],
		RealityPrivate:   values["AV33_REALITY_PRIVATE"],
		RealityPublic:    values["AV33_REALITY_PUBLIC"],
		RealityShortID:   values["AV33_REALITY_SHORT_ID"],
		ShadowsocksPass:  values["AV33_SS_PASSWORD"],
		TrojanPass:       values["AV33_TROJAN_PASSWORD"],
		HysteriaPass:     values["AV33_HYSTERIA_PASSWORD"],
		VLESSPort:        valueOrDefault(values["AV33_VLESS_PORT"], "2053"),
		HysteriaPort:     valueOrDefault(values["AV33_HYSTERIA_PORT"], "8443"),
		TrojanPort:       valueOrDefault(values["AV33_TROJAN_PORT"], "9443"),
		ShadowsocksPort:  valueOrDefault(values["AV33_SS_PORT"], "8388"),
		AmneziaWGPort:    valueOrDefault(values["AV33_AWG_PORT"], "51820"),
		AmneziaWGPublic:  values["AV33_AWG_PUBLIC"],
		AmneziaWGSubnet:  valueOrDefault(values["AV33_AWG_SUBNET"], awg.DefaultSubnet),
		AmneziaWGEnabled: true,
	}
	if err := secrets.Validate(); err != nil {
		return Secrets{}, err
	}
	return secrets, nil
}

func DevelopmentSecrets() Secrets {
	return Secrets{
		UUID:             "00000000-0000-4000-8000-000000000033",
		RealityPublic:    "kiPA3D1qOQ3-W0bO0KbfKfNyjeOOQZAyPeHC-RnDQxc",
		RealityShortID:   "0000000000000033",
		ShadowsocksPass:  "4yiXR/Y7po0baqXQuUd8VnPAClTVPcrHC68H/z+j4yY=",
		TrojanPass:       "development-trojan-password",
		HysteriaPass:     "development-hysteria-password",
		VLESSPort:        "2053",
		HysteriaPort:     "8443",
		TrojanPort:       "9443",
		ShadowsocksPort:  "8388",
		AmneziaWGPort:    "51820",
		AmneziaWGPublic:  "BgrP4403lv1mamRvU5xros0dljgJVXGSQwxi6cKOH0A=",
		AmneziaWGSubnet:  awg.DefaultSubnet,
		AmneziaWGEnabled: true,
	}
}

func (s Secrets) Validate() error {
	missing := make([]string, 0, 6)
	if s.UUID == "" {
		missing = append(missing, "AV33_UUID")
	}
	if s.RealityPublic == "" {
		missing = append(missing, "AV33_REALITY_PUBLIC")
	}
	if s.RealityShortID == "" {
		missing = append(missing, "AV33_REALITY_SHORT_ID")
	}
	if s.ShadowsocksPass == "" {
		missing = append(missing, "AV33_SS_PASSWORD")
	}
	if s.TrojanPass == "" {
		missing = append(missing, "AV33_TROJAN_PASSWORD")
	}
	if s.HysteriaPass == "" {
		missing = append(missing, "AV33_HYSTERIA_PASSWORD")
	}
	if s.AmneziaWGPublic == "" {
		missing = append(missing, "AV33_AWG_PUBLIC")
	}
	if len(missing) > 0 {
		return fmt.Errorf("missing profile secrets: %s", strings.Join(missing, ", "))
	}
	return nil
}

func BuildAll(host string, secrets Secrets) ([]ClientProfile, error) {
	return BuildAllForDevice(host, secrets, BuildOptions{})
}

func BuildAllForDevice(host string, secrets Secrets, opts BuildOptions) ([]ClientProfile, error) {
	if host == "" {
		return nil, errors.New("host is required")
	}
	if err := secrets.Validate(); err != nil {
		return nil, err
	}
	if opts.Transport != nil {
		secrets = secrets.withTransport(*opts.Transport)
	}
	cleanHost := stripPort(host)
	awgProfile, err := amneziaWGProfile(cleanHost, secrets, opts.AWGPeer)
	if err != nil {
		return nil, err
	}
	return []ClientProfile{
		{
			ID:      "vless-reality",
			Name:    "VLESS REALITY",
			Kind:    "uri",
			URI:     vlessRealityURI(cleanHost, secrets),
			Port:    parsePort(secrets.VLESSPort, 2053),
			Enabled: true,
		},
		{
			ID:      "hysteria2",
			Name:    "Hysteria2",
			Kind:    "uri",
			URI:     hysteriaURI(cleanHost, secrets),
			Port:    parsePort(secrets.HysteriaPort, 8443),
			Enabled: true,
		},
		{
			ID:      "trojan-anytls-shadowtls",
			Name:    "Trojan",
			Kind:    "uri",
			URI:     trojanURI(cleanHost, secrets),
			Port:    parsePort(secrets.TrojanPort, 9443),
			Enabled: true,
		},
		{
			ID:      "shadowsocks-2022",
			Name:    "Shadowsocks 2022",
			Kind:    "uri",
			URI:     shadowsocksURI(cleanHost, secrets),
			Port:    parsePort(secrets.ShadowsocksPort, 8388),
			Enabled: true,
		},
		awgProfile,
	}, nil
}

func (s Secrets) withTransport(transport TransportOptions) Secrets {
	if transport.VLESSPort > 0 {
		s.VLESSPort = strconv.Itoa(transport.VLESSPort)
	}
	if transport.VLESSUUID != "" {
		s.UUID = transport.VLESSUUID
	}
	if transport.HysteriaPort > 0 {
		s.HysteriaPort = strconv.Itoa(transport.HysteriaPort)
	}
	if transport.HysteriaPassword != "" {
		s.HysteriaPass = transport.HysteriaPassword
	}
	if transport.TrojanPort > 0 {
		s.TrojanPort = strconv.Itoa(transport.TrojanPort)
	}
	if transport.TrojanPassword != "" {
		s.TrojanPass = transport.TrojanPassword
	}
	if transport.ShadowsocksPort > 0 {
		s.ShadowsocksPort = strconv.Itoa(transport.ShadowsocksPort)
	}
	if transport.ShadowsocksPassword != "" {
		s.ShadowsocksPass = transport.ShadowsocksPassword
	}
	return s
}

func amneziaWGProfile(host string, secrets Secrets, peer *awg.Peer) (ClientProfile, error) {
	if peer == nil {
		generated, err := awg.NewPeer(1, secrets.AmneziaWGSubnet)
		if err != nil {
			return ClientProfile{}, err
		}
		peer = &generated
	}
	endpoint := host + ":" + valueOrDefault(secrets.AmneziaWGPort, "51820")
	config := awg.RenderClientConfig(*peer, awg.Server{
		PublicKey: secrets.AmneziaWGPublic,
		Endpoint:  endpoint,
		Port:      valueOrDefault(secrets.AmneziaWGPort, "51820"),
		Subnet:    secrets.AmneziaWGSubnet,
	})
	return ClientProfile{
		ID:   "amneziawg2",
		Name: "AmneziaWG 2",
		Kind: "config",
		Config: map[string]string{
			"endpoint":   endpoint,
			"address":    peer.Address,
			"public_key": peer.PublicKey,
			"config":     config,
		},
		Port:    51820,
		Enabled: secrets.AmneziaWGEnabled,
	}, nil
}

func vlessRealityURI(host string, secrets Secrets) string {
	q := url.Values{}
	q.Set("type", "tcp")
	q.Set("security", "reality")
	q.Set("encryption", "none")
	q.Set("flow", "xtls-rprx-vision")
	q.Set("sni", "www.cloudflare.com")
	q.Set("fp", "chrome")
	q.Set("pbk", secrets.RealityPublic)
	q.Set("sid", secrets.RealityShortID)
	return fmt.Sprintf("vless://%s@%s:%s?%s#AV33-VLESS-REALITY", secrets.UUID, host, valueOrDefault(secrets.VLESSPort, "2053"), q.Encode())
}

func hysteriaURI(host string, secrets Secrets) string {
	q := url.Values{}
	q.Set("obfs", "salamander")
	q.Set("obfs-password", secrets.HysteriaPass)
	q.Set("insecure", "1")
	return fmt.Sprintf("hysteria2://%s@%s:%s?%s#AV33-Hysteria2", url.QueryEscape(secrets.HysteriaPass), host, valueOrDefault(secrets.HysteriaPort, "8443"), q.Encode())
}

func trojanURI(host string, secrets Secrets) string {
	q := url.Values{}
	q.Set("security", "tls")
	q.Set("allowInsecure", "1")
	return fmt.Sprintf("trojan://%s@%s:%s?%s#AV33-Trojan", url.QueryEscape(secrets.TrojanPass), host, valueOrDefault(secrets.TrojanPort, "9443"), q.Encode())
}

func shadowsocksURI(host string, secrets Secrets) string {
	userInfo := base64.RawURLEncoding.EncodeToString([]byte("2022-blake3-aes-256-gcm:" + secrets.ShadowsocksPass))
	return fmt.Sprintf("ss://%s@%s:%s#AV33-Shadowsocks-2022", userInfo, host, valueOrDefault(secrets.ShadowsocksPort, "8388"))
}

func stripPort(host string) string {
	if h, _, err := net.SplitHostPort(host); err == nil {
		return h
	}
	return strings.Trim(host, "[]")
}

func valueOrDefault(value, fallback string) string {
	if value == "" {
		return fallback
	}
	return value
}

func parsePort(value string, fallback int) int {
	var port int
	if _, err := fmt.Sscanf(value, "%d", &port); err != nil || port <= 0 || port > 65535 {
		return fallback
	}
	return port
}
