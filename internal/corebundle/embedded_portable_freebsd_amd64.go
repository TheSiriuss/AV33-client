//go:build portable && freebsd && amd64

package corebundle

import _ "embed"

// The BSD portable build script places the pinned sing-box ELF here
// temporarily. It is compiled into the AV33 executable and removed after the
// build.
//
//go:embed assets/sing-box-freebsd-amd64
var embeddedSingBox []byte

func resolveEmbeddedSingBox() (string, bool, error) {
	return installEmbeddedSingBox(embeddedSingBox)
}
