package awg

import (
	"crypto/rand"
	"encoding/base64"
	"fmt"
	"net"
	"strings"

	"golang.org/x/crypto/curve25519"
)

const (
	DefaultSubnet = "10.66.33.0/24"
	DefaultDNS    = "1.1.1.1"
)

type KeyPair struct {
	PrivateKey string `json:"private_key"`
	PublicKey  string `json:"public_key"`
}

type Peer struct {
	PrivateKey string `json:"private_key"`
	PublicKey  string `json:"public_key"`
	Address    string `json:"address"`
	DNS        string `json:"dns"`
	Jc         string `json:"jc"`
	Jmin       string `json:"jmin"`
	Jmax       string `json:"jmax"`
	S1         string `json:"s1"`
	S2         string `json:"s2"`
	S3         string `json:"s3"`
	S4         string `json:"s4"`
	H1         string `json:"h1"`
	H2         string `json:"h2"`
	H3         string `json:"h3"`
	H4         string `json:"h4"`
	I1         string `json:"i1"`
	I2         string `json:"i2"`
	I3         string `json:"i3"`
	I4         string `json:"i4"`
	I5         string `json:"i5"`
}

type Server struct {
	PublicKey string `json:"public_key"`
	Endpoint  string `json:"endpoint"`
	Port      string `json:"port"`
	Subnet    string `json:"subnet"`
}

func GenerateKeyPair() (KeyPair, error) {
	private := make([]byte, 32)
	if _, err := rand.Read(private); err != nil {
		return KeyPair{}, err
	}
	private[0] &= 248
	private[31] &= 127
	private[31] |= 64
	public, err := curve25519.X25519(private, curve25519.Basepoint)
	if err != nil {
		return KeyPair{}, err
	}
	return KeyPair{
		PrivateKey: base64.StdEncoding.EncodeToString(private),
		PublicKey:  base64.StdEncoding.EncodeToString(public),
	}, nil
}

func NewPeer(deviceOrdinal int, subnet string) (Peer, error) {
	keys, err := GenerateKeyPair()
	if err != nil {
		return Peer{}, err
	}
	address, err := AddressForDevice(deviceOrdinal, subnet)
	if err != nil {
		return Peer{}, err
	}
	return Peer{
		PrivateKey: keys.PrivateKey,
		PublicKey:  keys.PublicKey,
		Address:    address,
		DNS:        DefaultDNS,
		Jc:         "6",
		Jmin:       "16",
		Jmax:       "96",
		S1:         "72",
		S2:         "56",
		S3:         "32",
		S4:         "16",
		H1:         "1073741824-1073742079",
		H2:         "1073742080-1073742335",
		H3:         "1073742336-1073742591",
		H4:         "1073742592-1073742847",
		I1:         "<b 0x4500003c><r 16><t><r 24>",
		I2:         "<b 0x000001000001><r 18>",
		I3:         "<r 12><t><r 12>",
		I4:         "<rd 10><r 10>",
		I5:         "<rc 12><r 12>",
	}, nil
}

func AddressForDevice(deviceOrdinal int, subnet string) (string, error) {
	if deviceOrdinal < 1 {
		deviceOrdinal = 1
	}
	if subnet == "" {
		subnet = DefaultSubnet
	}
	ip, network, err := net.ParseCIDR(subnet)
	if err != nil {
		return "", err
	}
	ip4 := ip.To4()
	if ip4 == nil {
		return "", fmt.Errorf("only IPv4 AWG subnets are supported for now: %s", subnet)
	}
	address := make(net.IP, len(ip4))
	copy(address, ip4)
	host := deviceOrdinal + 1
	address[3] += byte(host)
	if !network.Contains(address) || address[3] == 0 || address[3] == 255 {
		return "", fmt.Errorf("device ordinal %d is outside AWG subnet %s", deviceOrdinal, subnet)
	}
	ones, _ := network.Mask.Size()
	return fmt.Sprintf("%s/%d", address.String(), ones), nil
}

func RenderClientConfig(peer Peer, server Server) string {
	lines := []string{
		"[Interface]",
		"PrivateKey = " + peer.PrivateKey,
		"Address = " + peer.Address,
		"DNS = " + valueOrDefault(peer.DNS, DefaultDNS),
		"Jc = " + valueOrDefault(peer.Jc, "6"),
		"Jmin = " + valueOrDefault(peer.Jmin, "16"),
		"Jmax = " + valueOrDefault(peer.Jmax, "96"),
		"S1 = " + valueOrDefault(peer.S1, "72"),
		"S2 = " + valueOrDefault(peer.S2, "56"),
		"S3 = " + valueOrDefault(peer.S3, "32"),
		"S4 = " + valueOrDefault(peer.S4, "16"),
		"H1 = " + valueOrDefault(peer.H1, "1073741824-1073742079"),
		"H2 = " + valueOrDefault(peer.H2, "1073742080-1073742335"),
		"H3 = " + valueOrDefault(peer.H3, "1073742336-1073742591"),
		"H4 = " + valueOrDefault(peer.H4, "1073742592-1073742847"),
		"I1 = " + valueOrDefault(peer.I1, "<b 0x4500003c><r 16><t><r 24>"),
		"I2 = " + valueOrDefault(peer.I2, "<b 0x000001000001><r 18>"),
		"I3 = " + valueOrDefault(peer.I3, "<r 12><t><r 12>"),
		"I4 = " + valueOrDefault(peer.I4, "<rd 10><r 10>"),
		"I5 = " + valueOrDefault(peer.I5, "<rc 12><r 12>"),
		"",
		"[Peer]",
		"PublicKey = " + server.PublicKey,
		"Endpoint = " + server.Endpoint,
		"AllowedIPs = 0.0.0.0/0, ::/0",
		"PersistentKeepalive = 25",
	}
	return strings.Join(lines, "\n") + "\n"
}

func valueOrDefault(value, fallback string) string {
	if value == "" {
		return fallback
	}
	return value
}
