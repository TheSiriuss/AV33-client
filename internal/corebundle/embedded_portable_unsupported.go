//go:build portable && !((linux || freebsd || netbsd) && amd64)

package corebundle

func resolveEmbeddedSingBox() (string, bool, error) {
	return "", false, nil
}
